use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::wire::{
    cursor_suffix, data_envelope, error_code, error_message, escape, text_of, valid_command_key,
};
use erpx_client::{Context, ContextIdentity, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Post {
    pub id: String,
    pub kind: String,
    pub author_name: String,
    pub body: String,
    pub audience: String,
    pub comment_count: i64,
    pub appreciation_count: i64,
    pub appreciated: bool,
    pub followed: bool,
    pub created_at: i64,
    pub version: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub id: String,
    pub title: String,
    pub body: String,
    pub accepted: i64,
    pub delivered: i64,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostPage {
    pub items: Vec<Post>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoticePage {
    pub items: Vec<Notice>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InboxPerson {
    pub id: String,
    pub name: String,
    pub email: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostComment {
    pub id: String,
    pub post_id: String,
    pub author_name: String,
    pub body: String,
    pub created_at: i64,
    pub parent_comment_id: Option<String>,
    pub parent_author_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommentPage {
    pub items: Vec<PostComment>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    pub id: String,
    pub event_id: String,
    pub category: String,
    pub message: String,
    pub href: Option<String>,
    pub created_at: i64,
    pub read_at: Option<i64>,
    pub archived_at: Option<i64>,
    pub source_type: String,
    pub source_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationPage {
    pub items: Vec<Notification>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InboxSummary {
    pub unread: i64,
    pub work: i64,
    pub calendar: i64,
    pub mention: i64,
    pub notice: i64,
    pub system: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotificationView {
    #[default]
    Unread,
    All,
}

impl NotificationView {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unread => "unread",
            Self::All => "all",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationCategory {
    Work,
    Calendar,
    Mention,
    Notice,
    System,
}

impl NotificationCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Work => "work",
            Self::Calendar => "calendar",
            Self::Mention => "mention",
            Self::Notice => "notice",
            Self::System => "system",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "work" => Some(Self::Work),
            "calendar" => Some(Self::Calendar),
            "mention" => Some(Self::Mention),
            "notice" => Some(Self::Notice),
            "system" => Some(Self::System),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationStateReceipt {
    pub id: String,
    pub read_at: Option<i64>,
    pub archived_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostedComment {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PostAudience {
    Holding,
    Branch,
}

impl PostAudience {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Holding => "holding",
            Self::Branch => "branch",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostedPost {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostDraftReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeAudience {
    Company,
    Branch,
    Department,
}

impl NoticeAudience {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Company => "company",
            Self::Branch => "branch",
            Self::Department => "department",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostStateReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
}

pub const FEED_MAX_VERSION: i64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Story {
    pub id: String,
    pub author_id: String,
    pub author_name: String,
    pub title: String,
    pub body: String,
    pub theme: String,
    pub audience: String,
    pub version: i64,
    pub created_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoryAudience {
    Holding,
    Branch,
}

impl StoryAudience {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Holding => "holding",
            Self::Branch => "branch",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoryTheme {
    Sage,
    Sunset,
    Sky,
    Plum,
}

impl StoryTheme {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sage => "sage",
            Self::Sunset => "sunset",
            Self::Sky => "sky",
            Self::Plum => "plum",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoryReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostRevision {
    pub prior_version: i64,
    pub action: String,
    pub body: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedActionReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostedNotice {
    pub id: String,
    pub recipient_count: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

    fn parse(value: &str) -> Option<Self> {
        match value {
            "text" => Some(Self::Text),
            "number" => Some(Self::Number),
            "money" => Some(Self::Money),
            "boolean" => Some(Self::Boolean),
            "date" => Some(Self::Date),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuFieldDef {
    pub name: String,
    pub label: String,
    pub kind: MenuFieldKind,
    pub required: bool,
    pub min_length: Option<i64>,
    pub max_length: Option<i64>,
    pub min_value: Option<i64>,
    pub max_value: Option<i64>,
    pub default: Option<Value>,
    pub audience: Vec<String>,
}

impl MenuFieldDef {
    pub fn visible(&self) -> bool {
        self.audience.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PublishedMenu {
    pub id: String,
    pub title: String,
    pub version: i64,
    pub collection: String,
    pub fields: Vec<MenuFieldDef>,
}

impl PublishedMenu {
    pub fn visible_fields(&self) -> Vec<&MenuFieldDef> {
        self.fields.iter().filter(|field| field.visible()).collect()
    }

    pub fn submit_blocked(&self) -> bool {
        self.fields.iter().any(|field| !field.visible())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubmittedMenu {
    pub menu_id: String,
    pub company_id: String,
    pub version: i64,
    pub collection: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishedMenuSummary {
    pub id: String,
    pub title: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishedMenuPage {
    pub items: Vec<PublishedMenuSummary>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishedWorkspacePage {
    pub menu_id: String,
    pub id: String,
    pub title: String,
    pub route: String,
    pub approved: bool,
}

pub const HANDBOOK_MAX_VERSION: i64 = 9_007_199_254_740_991;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandbookCategory {
    Policy,
    Procedure,
    Faq,
    ServiceGuide,
}

impl HandbookCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Policy => "policy",
            Self::Procedure => "procedure",
            Self::Faq => "faq",
            Self::ServiceGuide => "service_guide",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "policy" => Some(Self::Policy),
            "procedure" => Some(Self::Procedure),
            "faq" => Some(Self::Faq),
            "service_guide" => Some(Self::ServiceGuide),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandbookAction {
    Publish,
    Archive,
    Restore,
}

impl HandbookAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Publish => "publish",
            Self::Archive => "archive",
            Self::Restore => "restore",
        }
    }

    pub fn status(self) -> &'static str {
        match self {
            Self::Publish => "published",
            Self::Archive => "archived",
            Self::Restore => "restored",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandbookArticle {
    pub id: String,
    pub page_key: String,
    pub version: i64,
    pub archived: i64,
    pub revision: i64,
    pub title: String,
    pub category: HandbookCategory,
    pub excerpt: String,
    pub published_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandbookPage {
    pub items: Vec<HandbookArticle>,
    pub editor: bool,
    pub owner: bool,
    pub next_cursor: Option<String>,
    pub previous_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandbookRevision {
    pub revision: i64,
    pub title: String,
    pub category: HandbookCategory,
    pub body: String,
    pub created_by: String,
    pub created_at: i64,
    pub published_by: Option<String>,
    pub published_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandbookHistory {
    pub revision: i64,
    pub title: String,
    pub category: HandbookCategory,
    pub created_by: String,
    pub created_at: i64,
    pub published_by: Option<String>,
    pub published_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandbookDetail {
    pub id: String,
    pub version: i64,
    pub draft_revision: Option<i64>,
    pub published_revision: Option<i64>,
    pub archived: i64,
    pub editor: bool,
    pub owner: bool,
    pub revision: HandbookRevision,
    pub history: Vec<HandbookHistory>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandbookEditor {
    pub user_id: String,
    pub granted_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandbookEditors {
    pub version: i64,
    pub editors: Vec<HandbookEditor>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandbookReceipt {
    pub id: String,
    pub version: i64,
    pub revision: i64,
    pub status: String,
}

pub const EXECUTIVE_MAX_VERSION: i64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveSummary {
    pub id: String,
    pub title: String,
    pub description: String,
    pub theme: String,
    pub version: i64,
    pub updated_at: i64,
    pub owner: bool,
    pub shared: bool,
    pub widgets: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveAccessSetup {
    pub id: String,
    pub name: String,
    pub level: i64,
    pub ready: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExecutiveLibrary {
    pub can_create: bool,
    pub reports: Vec<ExecutiveSummary>,
    pub catalog: Vec<Value>,
    pub coverage: Value,
    pub eligible: bool,
    pub access_setup: Vec<ExecutiveAccessSetup>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveWidget {
    pub id: String,
    pub title: String,
    pub metric: String,
    pub kind: String,
    pub html: Option<String>,
    pub css: Option<String>,
    pub breakdown: Option<String>,
    pub compare_period: Option<String>,
    pub columns: Option<i64>,
    pub height: Option<i64>,
    pub width: String,
    pub section: String,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveAppearance {
    pub font: String,
    pub corners: String,
    pub surface: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveDefinition {
    pub title: String,
    pub description: String,
    pub theme: String,
    pub color_mode: Option<String>,
    pub accent: String,
    pub density: String,
    pub navigation: String,
    pub appearance: Option<ExecutiveAppearance>,
    pub widgets: Vec<ExecutiveWidget>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveFilters {
    pub from: String,
    pub to: String,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveShare {
    pub id: String,
    pub recipient_id: String,
    pub name: String,
    pub role: String,
    pub mode: String,
    pub widget_ids: Vec<String>,
    pub expires_at: Option<i64>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveRevision {
    pub version: i64,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveReport {
    pub id: String,
    pub definition_version: i64,
    pub owner: bool,
    pub can_edit: bool,
    pub can_share: bool,
    pub version: i64,
    pub definition: ExecutiveDefinition,
    pub filters: ExecutiveFilters,
    pub locked_filters: bool,
    pub updated_at: i64,
    pub shares: Vec<ExecutiveShare>,
    pub revisions: Vec<ExecutiveRevision>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExecutiveData {
    pub metrics: BTreeMap<String, Value>,
    pub comparisons: BTreeMap<String, Value>,
    pub documents: BTreeMap<String, Value>,
    pub updated_at: i64,
    pub version: i64,
    pub share_version: i64,
    pub mode: String,
}

pub const EXECUTIVE_DOWNTIME_METRIC: &str = "asset-downtime";
pub const EXECUTIVE_DOWNTIME_PROVIDER: &str = "maintenance-downtime-work-orders";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveDowntimeQuery {
    pub filters: ExecutiveFilters,
    pub query: String,
    pub cursor: Option<String>,
    pub limit: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveDowntimeItem {
    pub id: String,
    pub title: String,
    pub status: String,
    pub asset_code: String,
    pub asset_name: String,
    pub downtime_started_at: i64,
    pub downtime_ended_at: i64,
    pub version: i64,
    pub href: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveDowntimePage {
    pub items: Vec<ExecutiveDowntimeItem>,
    pub has_more: bool,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecutiveDowntimeRecord {
    pub id: String,
    pub title: String,
    pub status: String,
    pub asset_code: String,
    pub asset_name: String,
    pub downtime_started_at: i64,
    pub downtime_ended_at: i64,
    pub duration_ms: String,
    pub version: i64,
    pub href: String,
}

pub const PLAN_MAX_VERSION: i64 = 9_007_199_254_740_991;

pub const PLAN_MAX_ITEMS: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanVariant {
    Record,
    Override,
}

impl PlanVariant {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Record => "record",
            Self::Override => "override",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "record" => Some(Self::Record),
            "override" => Some(Self::Override),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanWork {
    pub item_type: String,
    pub id: String,
    pub variant: PlanVariant,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub queue: String,
    pub due_at: Option<i64>,
    pub updated_at: i64,
    pub next_action: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanItem {
    pub item_type: String,
    pub id: String,
    pub variant: PlanVariant,
    pub start_minute: Option<i64>,
    pub planned_minutes: Option<i64>,
    pub source_updated_at: i64,
    pub work: PlanWork,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DailyPlanView {
    pub date: String,
    pub owner_key: String,
    pub version: i64,
    pub items: Vec<PlanItem>,
    pub choices: Vec<PlanWork>,
    pub hidden_count: i64,
    pub sources_unavailable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanSaveItem {
    pub item_type: String,
    pub id: String,
    pub variant: PlanVariant,
    pub start_minute: Option<i64>,
    pub planned_minutes: Option<i64>,
    pub source_updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanReceipt {
    pub date: String,
    pub version: i64,
}

pub const STAFF_MAX_VERSION: i64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffTask {
    pub id: String,
    pub title: String,
    pub description: String,
    pub creator_user_id: String,
    pub assignee_user_id: String,
    pub state: String,
    pub project_id: Option<String>,
    pub due_at: Option<i64>,
    pub source_post_id: Option<String>,
    pub blocked_reason: Option<String>,
    pub revision: i64,
    pub version: i64,
    pub start_approvers: Vec<String>,
    pub completion_approvers: Vec<String>,
    pub completion_note: String,
    pub active_delegation_id: Option<String>,
    pub active_delegate_user_id: Option<String>,
    pub active_delegate_name: Option<String>,
    pub active_delegate_expires_at: Option<i64>,
    pub active_delegate_reason: Option<String>,
    pub active_delegate_version: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffApprovalStep {
    pub id: String,
    pub ordinal: i64,
    pub approver_user_id: String,
    pub approver_name: Option<String>,
    pub authority: String,
    pub state: String,
    pub required_role: Option<String>,
    pub stage: Option<String>,
    pub route_snapshot_json: Option<String>,
    pub decided_at: Option<i64>,
    pub decision_action: Option<String>,
    pub decision_actor_user_id: Option<String>,
    pub decision_actor_name: Option<String>,
    pub decision_reason: Option<String>,
    pub decision_created_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffTaskDetail {
    pub task: StaffTask,
    pub permitted_actions: Vec<String>,
    pub blocked_reason: Option<String>,
    pub can_decide: bool,
    pub delegation_id: Option<String>,
    pub delegate_user_id: Option<String>,
    pub delegate_name: Option<String>,
    pub delegate_expires_at: Option<i64>,
    pub delegate_reason: Option<String>,
    pub delegate_version: Option<i64>,
    pub delegation_history: Vec<StaffTaskDelegationHistory>,
    pub approval_state: String,
    pub approval_phase: Option<String>,
    pub approval_blocked_reason: Option<String>,
    pub approval_steps: Vec<StaffApprovalStep>,
    pub attachments: Vec<StaffTaskAttachment>,
    pub timeline: Vec<StaffTaskTimelineEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffTaskAttachment {
    pub id: String,
    pub original_name: String,
    pub bytes: i64,
    pub media_type: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffTaskTimelineEntry {
    pub action: String,
    pub actor_user_id: String,
    pub actor_name: String,
    pub state: String,
    pub version: i64,
    pub note: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffTaskDelegationHistory {
    pub id: String,
    pub delegate_name: Option<String>,
    pub delegator_name: Option<String>,
    pub starts_at: i64,
    pub expires_at: i64,
    pub reason: Option<String>,
    pub status: String,
    pub revoked_by_name: Option<String>,
    pub revoked_at: Option<i64>,
    pub revoke_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffTaskFlowStep {
    pub key: String,
    pub action: String,
    pub role: String,
    pub team_name: String,
    pub primary_user_id: Option<String>,
    pub primary_name: Option<String>,
    pub status: String,
    pub blocker: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffTaskFlowHistory {
    pub action: String,
    pub actor_name: Option<String>,
    pub at: Option<i64>,
    pub reason: Option<String>,
    pub step: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffTaskFlow {
    pub record_id: String,
    pub record_version: i64,
    pub state: String,
    pub can_act: bool,
    pub can_manage: bool,
    pub blocker: Option<String>,
    pub current: Option<StaffTaskFlowStep>,
    pub next: Option<StaffTaskFlowStep>,
    pub history: Vec<StaffTaskFlowHistory>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffSave {
    pub title: String,
    pub description: String,
    pub assignee_user_id: String,
    pub project_id: Option<String>,
    pub start_approvers: Vec<String>,
    pub completion_approvers: Vec<String>,
    pub due_at: Option<String>,
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffReceipt {
    pub id: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskEvidenceLink {
    pub id: String,
    pub source_id: Option<String>,
    pub filename: String,
    pub media_type: String,
    pub bytes: Option<i64>,
    pub source_state: Option<String>,
    pub link_state: String,
    pub caption: Option<String>,
    pub preview_available: bool,
    pub created_at: i64,
    pub expires_at: i64,
    pub bound_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskEvidenceSet {
    pub id: String,
    pub target_type: String,
    pub target_id: String,
    pub component_kind: String,
    pub component_ref: Option<String>,
    pub purpose_key: String,
    pub expected_target_version: i64,
    pub policy_version: i64,
    pub classification: String,
    pub required_count: i64,
    pub max_files: i64,
    pub state: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub links: Vec<TaskEvidenceLink>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskEvidenceReserve {
    pub upload_id: String,
    pub link_id: String,
    pub upload_url: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskEvidenceUpload {
    pub set_id: String,
    pub upload_id: String,
    pub link_id: String,
    pub media_type: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskEvidenceReceipt {
    pub upload_id: String,
    pub link_id: String,
    pub set_id: String,
    pub source_id: String,
    pub state: String,
    pub status: String,
}

pub const TASK_EVIDENCE_MAX_BYTES: i64 = 10 * 1024 * 1024;

pub const TASK_EVIDENCE_MEDIA_TYPES: [&str; 7] = [
    "image/jpeg",
    "image/png",
    "image/webp",
    "image/heic",
    "image/heif",
    "application/pdf",
    "text/csv",
];

pub trait BytesTransport: Send + Sync {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<TransportResponse, String>;
}

pub struct AuthorizedBytesTransport<F>
where
    F: Fn(&str, &[(String, String)], &[u8]) -> Result<TransportResponse, String> + Send + Sync,
{
    send: F,
}

impl<F> AuthorizedBytesTransport<F>
where
    F: Fn(&str, &[(String, String)], &[u8]) -> Result<TransportResponse, String> + Send + Sync,
{
    pub fn new(send: F) -> Self {
        Self { send }
    }
}

impl<F> BytesTransport for AuthorizedBytesTransport<F>
where
    F: Fn(&str, &[(String, String)], &[u8]) -> Result<TransportResponse, String> + Send + Sync,
{
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<TransportResponse, String> {
        (self.send)(url, headers, body)
    }
}

#[cfg(target_arch = "wasm32")]
impl BytesTransport for erpx_client::Browser {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<TransportResponse, String> {
        let xhr = web_sys::XmlHttpRequest::new().map_err(evidence_xhr_text)?;
        xhr.open_with_async("PUT", url, false).map_err(evidence_xhr_text)?;
        xhr.set_with_credentials(true);
        for (name, value) in headers {
            if !name.eq_ignore_ascii_case("cookie") {
                xhr.set_request_header(name, value).map_err(evidence_xhr_text)?;
            }
        }
        let array = web_sys::js_sys::Uint8Array::new_with_length(body.len() as u32);
        array.copy_from(body);
        xhr.send_with_opt_js_u8_array(Some(&array))
            .map_err(evidence_xhr_text)?;
        Ok(TransportResponse {
            status: xhr.status().map_err(evidence_xhr_text)?,
            body: xhr.response_text().map_err(evidence_xhr_text)?.unwrap_or_default(),
        })
    }
}

#[cfg(target_arch = "wasm32")]
fn evidence_xhr_text(error: web_sys::wasm_bindgen::JsValue) -> String {
    error
        .as_string()
        .unwrap_or_else(|| "browser request failed: network unavailable".to_owned())
}

pub const MSG_MAX_SEQ: i64 = 9_007_199_254_740_991;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MsgRoomKind {
    Direct,
    Group,
    Channel,
}

impl MsgRoomKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Group => "group",
            Self::Channel => "channel",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "direct" => Some(Self::Direct),
            "group" => Some(Self::Group),
            "channel" => Some(Self::Channel),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MsgRoom {
    pub id: String,
    pub kind: MsgRoomKind,
    pub name: String,
    pub owner_id: String,
    pub team_id: Option<String>,
    pub organization_node_id: Option<String>,
    pub private: bool,
    pub version: i64,
    pub last_seq: i64,
    pub unread: i64,
    pub preview: Option<String>,
    pub members: Vec<String>,
    pub last_message_at: Option<i64>,
    pub updated_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MsgTeam {
    pub id: String,
    pub organization_managed: bool,
    pub name: String,
    pub owner_id: String,
    pub version: i64,
    pub members: Vec<String>,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MsgChannel {
    pub id: String,
    pub team_id: String,
    pub name: String,
    pub owner_id: String,
    pub version: i64,
    pub last_seq: i64,
    pub private: bool,
    pub members: Vec<String>,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MsgPerson {
    pub id: String,
    pub name: String,
    pub email: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MsgMessage {
    pub id: String,
    pub room_id: String,
    pub seq: i64,
    pub sender_id: String,
    pub sender_name: String,
    pub body: String,
    pub created_at: i64,
    pub file_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConversationOverview {
    pub teams: Vec<MsgTeam>,
    pub rooms: Vec<MsgRoom>,
    pub history_access: Option<bool>,
    pub new_work: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConversationPage {
    pub room: MsgRoom,
    pub messages: Vec<MsgMessage>,
    pub has_more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MembersPage {
    pub id: String,
    pub is_team: bool,
    pub members: Vec<MsgPerson>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelsPage {
    pub team: MsgTeam,
    pub channels: Vec<MsgChannel>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MsgRoomReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
    pub seq: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MsgTeamReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
    pub room_id: Option<String>,
}

pub const CAL_MAX_VERSION: i64 = 9_007_199_254_740_991;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalView {
    Day,
    Week,
    Month,
    Agenda,
}

impl CalView {
    pub fn as_str(&self) -> &'static str {
        match self {
            CalView::Day => "day",
            CalView::Week => "week",
            CalView::Month => "month",
            CalView::Agenda => "agenda",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "day" => Some(CalView::Day),
            "week" => Some(CalView::Week),
            "month" => Some(CalView::Month),
            "agenda" => Some(CalView::Agenda),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalMode {
    Mine,
    Team,
}

impl CalMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            CalMode::Mine => "mine",
            CalMode::Team => "team",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "mine" => Some(CalMode::Mine),
            "team" => Some(CalMode::Team),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalPreset {
    Mine,
    Team,
    Coverage,
}

impl CalPreset {
    pub fn as_str(&self) -> &'static str {
        match self {
            CalPreset::Mine => "mine",
            CalPreset::Team => "team",
            CalPreset::Coverage => "coverage",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "mine" => Some(CalPreset::Mine),
            "team" => Some(CalPreset::Team),
            "coverage" => Some(CalPreset::Coverage),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalQuery {
    pub date: Option<String>,
    pub view: CalView,
    pub mode: Option<CalMode>,
    pub preset: Option<CalPreset>,
    pub person: Option<String>,
    pub node: Option<String>,
    pub search: String,
    pub timezone: String,
    pub cursor: i64,
    pub limit: i64,
}

impl Default for CalQuery {
    fn default() -> Self {
        Self {
            date: None,
            view: CalView::Week,
            mode: None,
            preset: None,
            person: None,
            node: None,
            search: String::new(),
            timezone: "Asia/Bangkok".to_owned(),
            cursor: 0,
            limit: 100,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalParticipant {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalHistory {
    pub action: String,
    pub actor: String,
    pub at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalGuest {
    pub name: String,
    pub email: String,
    pub phone: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalAttendee {
    pub user_id: String,
    pub name: String,
    pub attendance: String,
    pub response: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalRecurrence {
    pub frequency: String,
    pub interval_count: i64,
    pub weekdays: Vec<i64>,
    pub end_kind: String,
    pub occurrence_count: Option<i64>,
    pub until_date: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalDetails {
    pub location: Option<String>,
    pub meeting_url: Option<String>,
    pub guests: Vec<CalGuest>,
    pub private: Option<bool>,
    pub organizer_person_id: Option<String>,
    pub attendees: Vec<CalAttendee>,
    pub case_id: Option<String>,
    pub responsibility: Option<String>,
    pub assignee_id: Option<String>,
    pub privileged: Option<bool>,
    pub requires_reason: Option<bool>,
    pub published: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalEvent {
    pub id: String,
    pub source: String,
    pub source_id: String,
    pub kind: String,
    pub title: String,
    pub description: Option<String>,
    pub all_day: bool,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub starts_at: Option<i64>,
    pub ends_at: Option<i64>,
    pub timezone: String,
    pub department_id: Option<String>,
    pub branch_id: Option<String>,
    pub participants: Vec<CalParticipant>,
    pub owner: Option<String>,
    pub status: String,
    pub version: i64,
    pub permitted_actions: Vec<String>,
    pub href: Option<String>,
    pub warnings: Vec<String>,
    pub history: Vec<CalHistory>,
    pub redacted: bool,
    pub occurrence_id: Option<String>,
    pub series_id: Option<String>,
    pub my_response: Option<String>,
    pub recurrence: Option<CalRecurrence>,
    pub capacity: Option<i64>,
    pub assigned: Option<i64>,
    pub details: Option<CalDetails>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalSource {
    pub source: String,
    pub status: String,
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalPage {
    pub from: String,
    pub to: String,
    pub items: Vec<CalEvent>,
    pub next_cursor: Option<i64>,
    pub sources: Vec<CalSource>,
    pub partial: bool,
    pub can_schedule: bool,
    pub can_announce: bool,
    pub team_default: bool,
    pub self_person_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishedAnnouncements {
    pub items: Vec<CalEvent>,
    pub sources: Vec<CalSource>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalNode {
    pub id: String,
    pub parent_id: Option<String>,
    pub name: String,
    pub kind: String,
    pub branch_id: Option<String>,
    pub in_scope: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalPerson {
    pub id: String,
    pub name: String,
    pub user_id: Option<String>,
    pub department_id: Option<String>,
    pub branch_id: Option<String>,
    pub manager_id: Option<String>,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalHierarchy {
    pub nodes: Vec<CalNode>,
    pub people: Vec<CalPerson>,
    pub next_cursor: Option<i64>,
    pub self_person_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
    pub warnings: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalAnnouncementStatus {
    Draft,
    Published,
    Withdrawn,
}

impl CalAnnouncementStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            CalAnnouncementStatus::Draft => "draft",
            CalAnnouncementStatus::Published => "published",
            CalAnnouncementStatus::Withdrawn => "withdrawn",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "draft" => Some(CalAnnouncementStatus::Draft),
            "published" => Some(CalAnnouncementStatus::Published),
            "withdrawn" => Some(CalAnnouncementStatus::Withdrawn),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalAppointmentStatus {
    Cancelled,
    Completed,
    NoShow,
}

impl CalAppointmentStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            CalAppointmentStatus::Cancelled => "cancelled",
            CalAppointmentStatus::Completed => "completed",
            CalAppointmentStatus::NoShow => "no_show",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalResponse {
    Accepted,
    Tentative,
    Declined,
}

impl CalResponse {
    pub fn as_str(&self) -> &'static str {
        match self {
            CalResponse::Accepted => "accepted",
            CalResponse::Tentative => "tentative",
            CalResponse::Declined => "declined",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalScope {
    Single,
    Future,
    Series,
}

impl CalScope {
    pub fn as_str(&self) -> &'static str {
        match self {
            CalScope::Single => "single",
            CalScope::Future => "future",
            CalScope::Series => "series",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalAttendance {
    Required,
    Optional,
    Organizer,
}

impl CalAttendance {
    pub fn as_str(&self) -> &'static str {
        match self {
            CalAttendance::Required => "required",
            CalAttendance::Optional => "optional",
            CalAttendance::Organizer => "organizer",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "required" => Some(CalAttendance::Required),
            "optional" => Some(CalAttendance::Optional),
            "organizer" => Some(CalAttendance::Organizer),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalAttendeeInput {
    pub user_id: String,
    pub attendance: CalAttendance,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalAppointmentDraft {
    pub organizer_person_id: Option<String>,
    pub participant_ids: Vec<String>,
    pub attendees: Option<Vec<CalAttendeeInput>>,
    pub title: String,
    pub description: String,
    pub start_local: Option<String>,
    pub end_local: Option<String>,
    pub all_day: bool,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub recurrence: Option<CalRecurrence>,
    pub timezone: String,
    pub location: String,
    pub meeting_url: String,
    pub private: bool,
    pub guests: Vec<CalGuest>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppsError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
    Conflict(String),
    Forbidden(String),
    BroadcastScope(String),
}

impl AppsError {
    pub fn code(&self) -> Option<&'static str> {
        match self {
            AppsError::BroadcastScope(_) => Some("BROADCAST_SCOPE"),
            _ => None,
        }
    }

    pub fn is_forbidden(&self) -> bool {
        matches!(self, AppsError::Forbidden(_) | AppsError::BroadcastScope(_))
    }
}

impl fmt::Display for AppsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AppsError::Unauthorized => write!(f, "unauthorized"),
            AppsError::NotFound => write!(f, "not found"),
            AppsError::Unavailable(message) => write!(f, "unavailable: {message}"),
            AppsError::Invalid(message) => write!(f, "invalid request: {message}"),
            AppsError::Conflict(message) => write!(f, "conflict: {message}"),
            AppsError::Forbidden(message) => write!(f, "forbidden: {message}"),
            AppsError::BroadcastScope(message) => write!(f, "BROADCAST_SCOPE: {message}"),
        }
    }
}

impl std::error::Error for AppsError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, AppsError>> + Send + 'a>>;

pub trait AppsPort: Send + Sync {
    fn list_posts<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, PostPage>;
    fn get_post<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Post>>;
    fn list_notices<'a>(&'a self) -> Fut<'a, NoticePage>;
    fn get_notice<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Notice>>;

    fn get_published_menu<'a>(&'a self, menu_id: &'a str) -> Fut<'a, Option<PublishedMenu>>;

    fn list_published_menus<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, PublishedMenuPage>;

    fn published_workspace_pages<'a>(
        &'a self,
        _menu_id: &'a str,
    ) -> Fut<'a, Vec<PublishedWorkspacePage>> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "published workspace is unavailable".to_owned(),
            ))
        })
    }

    fn submit_menu<'a>(
        &'a self,
        menu_id: &'a str,
        expected_version: i64,
        values: &'a BTreeMap<String, Value>,
        idempotency_key: &'a str,
    ) -> Fut<'a, SubmittedMenu>;

    fn list_post_comments<'a>(
        &'a self,
        post_id: &'a str,
        cursor: Option<&'a str>,
    ) -> Fut<'a, CommentPage>;

    fn publish_comment<'a>(
        &'a self,
        post_id: &'a str,
        body: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostedComment>;

    fn publish_comment_reply<'a>(
        &'a self,
        post_id: &'a str,
        parent_comment_id: &'a str,
        body: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostedComment>;

    fn publish_post<'a>(
        &'a self,
        body: &'a str,
        audience: PostAudience,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostedPost>;

    fn save_post_draft<'a>(
        &'a self,
        body: &'a str,
        audience: PostAudience,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostDraftReceipt>;

    fn update_post_draft<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        body: &'a str,
        audience: PostAudience,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostDraftReceipt>;

    fn publish_post_draft<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostDraftReceipt>;

    fn set_post_reaction<'a>(
        &'a self,
        post_id: &'a str,
        active: bool,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostStateReceipt>;

    fn set_post_follow<'a>(
        &'a self,
        post_id: &'a str,
        active: bool,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostStateReceipt>;

    fn publish_notice<'a>(
        &'a self,
        title: &'a str,
        body: &'a str,
        audience: NoticeAudience,
        audience_id: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostedNotice>;

    fn list_inbox_people<'a>(&'a self, _search: Option<&'a str>) -> Fut<'a, Vec<InboxPerson>> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "inbox people are unavailable".to_owned(),
            ))
        })
    }

    fn publish_notice_to_recipients<'a>(
        &'a self,
        _title: &'a str,
        _body: &'a str,
        _recipients: &'a [String],
        _idempotency_key: &'a str,
    ) -> Fut<'a, PostedNotice> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "named notice recipients are unavailable".to_owned(),
            ))
        })
    }

    fn list_notifications<'a>(
        &'a self,
        view: NotificationView,
        category: Option<NotificationCategory>,
        search: Option<&'a str>,
        cursor: Option<&'a str>,
    ) -> Fut<'a, NotificationPage>;

    fn set_notification_state<'a>(
        &'a self,
        id: &'a str,
        read: Option<bool>,
        archived: Option<bool>,
        idempotency_key: &'a str,
    ) -> Fut<'a, NotificationStateReceipt>;

    fn get_inbox_summary<'a>(&'a self) -> Fut<'a, InboxSummary> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "inbox summary is unavailable".to_owned(),
            ))
        })
    }

    fn company_audience(&self) -> Option<String> {
        None
    }

    fn branch_audience(&self) -> Option<String> {
        None
    }

    fn department_audience(&self) -> Option<String> {
        None
    }

    fn list_milestones<'a>(
        &'a self,
        tag: Option<&'a str>,
    ) -> Fut<'a, crate::calendar::CalendarPage>;

    fn list_handbook<'a>(
        &'a self,
        query: Option<&'a str>,
        editing: bool,
        cursor: Option<&'a str>,
    ) -> Fut<'a, HandbookPage>;

    fn get_handbook_article<'a>(
        &'a self,
        id: &'a str,
        editing: bool,
        revision: Option<i64>,
    ) -> Fut<'a, Option<HandbookDetail>>;

    fn list_handbook_editors<'a>(&'a self) -> Fut<'a, HandbookEditors>;

    fn create_handbook_article<'a>(
        &'a self,
        title: &'a str,
        category: HandbookCategory,
        body: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, HandbookReceipt>;

    fn update_handbook_article<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        title: &'a str,
        category: HandbookCategory,
        body: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, HandbookReceipt>;

    fn set_handbook_action<'a>(
        &'a self,
        id: &'a str,
        action: HandbookAction,
        expected_version: i64,
        idempotency_key: &'a str,
    ) -> Fut<'a, HandbookReceipt>;

    fn set_handbook_editor<'a>(
        &'a self,
        user_id: &'a str,
        active: bool,
        expected_version: i64,
        idempotency_key: &'a str,
    ) -> Fut<'a, HandbookReceipt>;

    fn get_daily_plan<'a>(&'a self, _date: &'a str) -> Fut<'a, DailyPlanView> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "daily plan is unavailable".to_owned(),
            ))
        })
    }

    fn save_daily_plan<'a>(
        &'a self,
        _date: &'a str,
        _expected_version: i64,
        _items: &'a [PlanSaveItem],
        _idempotency_key: &'a str,
    ) -> Fut<'a, PlanReceipt> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "daily plan is unavailable".to_owned(),
            ))
        })
    }

    fn list_staff_tasks<'a>(
        &'a self,
        _project_id: Option<&'a str>,
    ) -> Fut<'a, Vec<StaffTask>> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "staff tasks are unavailable".to_owned(),
            ))
        })
    }

    fn assigned_staff_tasks<'a>(
        &'a self,
        _project_id: Option<&'a str>,
    ) -> Fut<'a, Vec<StaffTask>> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "staff tasks are unavailable".to_owned(),
            ))
        })
    }

    fn get_staff_task<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<StaffTaskDetail>> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "staff tasks are unavailable".to_owned(),
            ))
        })
    }

    fn get_staff_task_flow<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<StaffTaskFlow>> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "staff task flow is unavailable".to_owned(),
            ))
        })
    }

    fn save_staff_task<'a>(
        &'a self,
        _input: &'a StaffSave,
        _idempotency_key: &'a str,
    ) -> Fut<'a, StaffReceipt> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "staff tasks are unavailable".to_owned(),
            ))
        })
    }

    fn update_staff_task<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a StaffSave,
        _idempotency_key: &'a str,
    ) -> Fut<'a, StaffReceipt> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "staff tasks are unavailable".to_owned(),
            ))
        })
    }

    fn revise_staff_task<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a StaffSave,
        _idempotency_key: &'a str,
    ) -> Fut<'a, StaffReceipt> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "staff tasks are unavailable".to_owned(),
            ))
        })
    }

    fn transition_staff_task<'a>(
        &'a self,
        _id: &'a str,
        _action: &'a str,
        _expected_version: i64,
        _note: &'a str,
        _attachment_set_id: Option<&'a str>,
        _idempotency_key: &'a str,
    ) -> Fut<'a, StaffReceipt> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "staff tasks are unavailable".to_owned(),
            ))
        })
    }

    fn list_task_evidence_sets<'a>(
        &'a self,
        _task_id: &'a str,
        _expected_version: i64,
    ) -> Fut<'a, Vec<TaskEvidenceSet>> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "task evidence is unavailable".to_owned(),
            ))
        })
    }

    fn create_task_evidence_set<'a>(
        &'a self,
        _task_id: &'a str,
        _task_state: &'a str,
        _expected_version: i64,
        _idempotency_key: &'a str,
    ) -> Fut<'a, TaskEvidenceSet> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "task evidence is unavailable".to_owned(),
            ))
        })
    }

    fn reserve_task_evidence_file<'a>(
        &'a self,
        _set_id: &'a str,
        _filename: &'a str,
        _media_type: &'a str,
        _bytes: i64,
        _idempotency_key: &'a str,
    ) -> Fut<'a, TaskEvidenceReserve> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "task evidence is unavailable".to_owned(),
            ))
        })
    }

    fn complete_task_evidence_upload<'a>(
        &'a self,
        _input: &'a TaskEvidenceUpload,
    ) -> Fut<'a, TaskEvidenceReceipt> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "evidence upload is unavailable".to_owned(),
            ))
        })
    }

    fn delegate_staff_task<'a>(
        &'a self,
        _id: &'a str,
        _delegate_user_id: &'a str,
        _expires_at: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _idempotency_key: &'a str,
    ) -> Fut<'a, StaffReceipt> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "staff tasks are unavailable".to_owned(),
            ))
        })
    }

    fn reschedule_staff_task<'a>(
        &'a self,
        _id: &'a str,
        _due_at: Option<&'a str>,
        _expected_version: i64,
        _reason: &'a str,
        _idempotency_key: &'a str,
    ) -> Fut<'a, StaffReceipt> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "staff tasks are unavailable".to_owned(),
            ))
        })
    }

    fn revoke_staff_delegation<'a>(
        &'a self,
        _id: &'a str,
        _delegation_id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _idempotency_key: &'a str,
    ) -> Fut<'a, StaffReceipt> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "staff tasks are unavailable".to_owned(),
            ))
        })
    }

    fn reassign_staff_task<'a>(
        &'a self,
        _id: &'a str,
        _assignee_user_id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _idempotency_key: &'a str,
    ) -> Fut<'a, StaffReceipt> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "staff tasks are unavailable".to_owned(),
            ))
        })
    }

    fn reopen_staff_task<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _idempotency_key: &'a str,
    ) -> Fut<'a, StaffReceipt> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "staff tasks are unavailable".to_owned(),
            ))
        })
    }

    fn unblock_staff_task<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _reason: &'a str,
        _idempotency_key: &'a str,
    ) -> Fut<'a, StaffReceipt> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "staff tasks are unavailable".to_owned(),
            ))
        })
    }

    fn set_staff_task_project<'a>(
        &'a self,
        _id: &'a str,
        _project_id: Option<&'a str>,
        _expected_version: i64,
        _reason: &'a str,
        _idempotency_key: &'a str,
    ) -> Fut<'a, StaffReceipt> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "staff tasks are unavailable".to_owned(),
            ))
        })
    }

    fn list_conversations<'a>(&'a self) -> Fut<'a, ConversationOverview>;

    fn list_people<'a>(
        &'a self,
        search: Option<&'a str>,
        team_id: Option<&'a str>,
    ) -> Fut<'a, Vec<MsgPerson>>;

    fn list_room_messages<'a>(
        &'a self,
        room_id: &'a str,
        before: Option<i64>,
        after: Option<i64>,
    ) -> Fut<'a, Option<ConversationPage>>;

    fn list_room_members<'a>(&'a self, room_id: &'a str) -> Fut<'a, Option<MembersPage>>;

    fn list_team_members<'a>(&'a self, team_id: &'a str) -> Fut<'a, Option<MembersPage>>;

    fn list_team_channels<'a>(&'a self, team_id: &'a str) -> Fut<'a, Option<ChannelsPage>>;

    fn create_room<'a>(
        &'a self,
        kind: MsgRoomKind,
        name: &'a str,
        members: &'a [String],
        idempotency_key: &'a str,
    ) -> Fut<'a, MsgRoomReceipt>;

    fn send_message<'a>(
        &'a self,
        room_id: &'a str,
        body: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, MsgRoomReceipt>;

    fn mark_room_read<'a>(
        &'a self,
        room_id: &'a str,
        seq: i64,
        idempotency_key: &'a str,
    ) -> Fut<'a, MsgRoomReceipt>;

    fn manage_room<'a>(
        &'a self,
        room_id: &'a str,
        name: &'a str,
        members: &'a [String],
        expected_version: i64,
        idempotency_key: &'a str,
    ) -> Fut<'a, MsgRoomReceipt>;

    fn create_team<'a>(
        &'a self,
        name: &'a str,
        members: &'a [String],
        idempotency_key: &'a str,
    ) -> Fut<'a, MsgTeamReceipt>;

    fn create_channel<'a>(
        &'a self,
        team_id: &'a str,
        name: &'a str,
        private: bool,
        members: &'a [String],
        idempotency_key: &'a str,
    ) -> Fut<'a, MsgTeamReceipt>;

    fn manage_team<'a>(
        &'a self,
        team_id: &'a str,
        name: &'a str,
        members: &'a [String],
        expected_version: i64,
        idempotency_key: &'a str,
    ) -> Fut<'a, MsgTeamReceipt>;

    fn list_appointments<'a>(&'a self, query: &'a CalQuery) -> Fut<'a, CalPage>;

    fn list_announcements<'a>(&'a self, query: &'a CalQuery) -> Fut<'a, CalPage>;

    fn list_published_announcements<'a>(&'a self) -> Fut<'a, PublishedAnnouncements>;

    fn list_calendar_hierarchy<'a>(
        &'a self,
        cursor: i64,
        search: &'a str,
        limit: i64,
    ) -> Fut<'a, CalHierarchy>;

    fn create_announcement<'a>(
        &'a self,
        audience_id: &'a str,
        title: &'a str,
        content: &'a str,
        start_date: &'a str,
        end_date: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, CalReceipt>;

    fn update_announcement<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        want_status: CalAnnouncementStatus,
        audience_id: &'a str,
        title: &'a str,
        content: &'a str,
        start_date: &'a str,
        end_date: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, CalReceipt>;

    fn set_announcement_status<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        status: CalAnnouncementStatus,
        idempotency_key: &'a str,
    ) -> Fut<'a, CalReceipt>;

    fn reschedule_announcement<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        want_status: CalAnnouncementStatus,
        start_date: &'a str,
        end_date: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, CalReceipt>;

    fn create_appointment<'a>(
        &'a self,
        draft: &'a CalAppointmentDraft,
        idempotency_key: &'a str,
    ) -> Fut<'a, CalReceipt>;

    fn update_appointment<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        draft: &'a CalAppointmentDraft,
        idempotency_key: &'a str,
    ) -> Fut<'a, CalReceipt>;

    fn reschedule_appointment<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        want_status: &'a str,
        start_local: &'a str,
        end_local: &'a str,
        timezone: &'a str,
        occurrence_id: Option<&'a str>,
        scope: Option<CalScope>,
        idempotency_key: &'a str,
    ) -> Fut<'a, CalReceipt>;

    fn set_appointment_status<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        status: CalAppointmentStatus,
        occurrence_id: Option<&'a str>,
        scope: Option<CalScope>,
        idempotency_key: &'a str,
    ) -> Fut<'a, CalReceipt>;

    fn respond_appointment<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        response: CalResponse,
        occurrence_id: Option<&'a str>,
        scope: CalScope,
        idempotency_key: &'a str,
    ) -> Fut<'a, CalReceipt>;

    fn set_appointment_reminder<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        minutes: Option<i64>,
        idempotency_key: &'a str,
    ) -> Fut<'a, CalReceipt>;

    fn list_stories<'a>(&'a self) -> Fut<'a, Vec<Story>>;

    fn publish_story<'a>(
        &'a self,
        title: &'a str,
        body: &'a str,
        audience: StoryAudience,
        theme: StoryTheme,
        idempotency_key: &'a str,
    ) -> Fut<'a, StoryReceipt>;

    fn archive_story<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        idempotency_key: &'a str,
    ) -> Fut<'a, StoryReceipt>;

    fn list_post_revisions<'a>(&'a self, post_id: &'a str) -> Fut<'a, Vec<PostRevision>>;

    fn edit_post<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        body: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, FeedActionReceipt>;

    fn retract_post<'a>(
        &'a self,
        id: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, FeedActionReceipt>;

    fn hide_post<'a>(
        &'a self,
        id: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, FeedActionReceipt>;

    fn edit_comment<'a>(
        &'a self,
        post_id: &'a str,
        comment_id: &'a str,
        body: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, FeedActionReceipt>;

    fn remove_comment<'a>(
        &'a self,
        post_id: &'a str,
        comment_id: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, FeedActionReceipt>;

    fn report_post<'a>(
        &'a self,
        post_id: &'a str,
        reason: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, FeedActionReceipt>;

    fn set_topic_follow<'a>(
        &'a self,
        tag: &'a str,
        active: bool,
        idempotency_key: &'a str,
    ) -> Fut<'a, FeedActionReceipt>;

    fn list_executive_reports<'a>(&'a self) -> Fut<'a, ExecutiveLibrary>;

    fn get_executive_report<'a>(&'a self, id: &'a str) -> Fut<'a, Option<ExecutiveReport>>;

    fn get_executive_data<'a>(
        &'a self,
        id: &'a str,
        filters: Option<&'a ExecutiveFilters>,
    ) -> Fut<'a, ExecutiveData>;

    fn search_executive_downtime<'a>(
        &'a self,
        _report_id: &'a str,
        _query: &'a ExecutiveDowntimeQuery,
    ) -> Fut<'a, ExecutiveDowntimePage> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "asset downtime evidence is unavailable on this access path".to_owned(),
            ))
        })
    }

    fn read_executive_downtime<'a>(
        &'a self,
        _report_id: &'a str,
        _record_id: &'a str,
        _filters: &'a ExecutiveFilters,
    ) -> Fut<'a, ExecutiveDowntimeRecord> {
        Box::pin(async move {
            Err(AppsError::Unavailable(
                "asset downtime evidence is unavailable on this access path".to_owned(),
            ))
        })
    }

    fn branch_scoped(&self) -> bool {
        false
    }

    fn staff_beta(&self) -> bool {
        false
    }

    fn in_scope(&self) -> bool {
        self.company_audience().is_some()
            || self.branch_audience().is_some()
            || self.department_audience().is_some()
    }

    fn scope_stamp(&self) -> String {
        String::new()
    }
}

const STALE_HEADERS: [&str; 9] = [
    "x-erpx-context-branch",
    "x-erpx-context-department",
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
    "x-erpx-context-permissions",
    "x-erpx-context-role",
    "x-erpx-context-roles",
    "x-erpx-requested-company",
];

pub struct HttpAppsPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    context_user: Option<String>,
    transport: T,
    upload_transport: Option<std::sync::Arc<dyn BytesTransport>>,
    beta: bool,
}

impl<T: Transport> HttpAppsPort<T> {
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
            context: None,
            context_user: None,
            transport,
            upload_transport: None,
            beta: false,
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    pub fn with_upload_transport(mut self, transport: std::sync::Arc<dyn BytesTransport>) -> Self {
        self.upload_transport = Some(transport);
        self
    }

    pub fn with_context_user(mut self, user_id: impl Into<String>) -> Self {
        let user_id = user_id.into();
        if !user_id.is_empty()
            && user_id.len() <= 256
            && user_id.chars().all(|ch| (' '..='~').contains(&ch))
        {
            self.context_user = Some(user_id);
        } else {
            self.context_user = None;
        }
        self
    }

    pub fn with_beta(mut self, beta: bool) -> Self {
        self.beta = beta;
        self
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut out = erpx_client::legal_wire::scoped_headers(
            &self.headers,
            self.context.as_ref(),
            self.context_user.as_deref(),
        );
        out.retain(|(name, _)| {
            !STALE_HEADERS
                .iter()
                .any(|seen| seen.eq_ignore_ascii_case(name))
        });
        out
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn send(&self, suffix: &str) -> Result<TransportResponse, FetchError> {
        if self.slug.is_empty() {
            return Err(FetchError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(FetchError::Transport)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        })
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, AppsError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, AppsError> {
        match self.send(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(FetchError::Http {
                status: 404,
                code: Some(code),
                ..
            }) if not_found_codes.contains(&code.as_str()) => Ok(None),
            Err(error) => Err(error.into_error()),
        }
    }

    fn post(&self, suffix: &str, body: &str, key: &str) -> Result<TransportResponse, AppsError> {
        self.post_inner(suffix, body, key, false)
    }

    fn post_inner(
        &self,
        suffix: &str,
        body: &str,
        key: &str,
        with_origin: bool,
    ) -> Result<TransportResponse, AppsError> {
        if self.slug.is_empty() {
            return Err(AppsError::Invalid("holding slug is required".into()));
        }
        if !key_ok(key) {
            return Err(AppsError::Invalid(
                "a valid posting key is required".into(),
            ));
        }
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("content-type")
                && !name.eq_ignore_ascii_case("idempotency-key")
                && !(with_origin && name.eq_ignore_ascii_case("origin"))
        });
        if with_origin {
            if let Some(origin) = origin_of_base(&self.base) {
                headers.push(("origin".to_owned(), origin));
            }
        }
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(FetchError::Transport)
            .map_err(FetchError::into_error)?;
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

    fn put_upload(
        &self,
        suffix: &str,
        media_type: &str,
        body: &[u8],
    ) -> Result<TransportResponse, AppsError> {
        if self.slug.is_empty() {
            return Err(AppsError::Invalid("holding slug is required".into()));
        }
        let transport = self.upload_transport.as_ref().ok_or_else(|| {
            AppsError::Unavailable("evidence upload is unavailable".to_owned())
        })?;
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("content-type")
                && !name.eq_ignore_ascii_case("idempotency-key")
        });
        headers.push(("content-type".to_owned(), media_type.to_owned()));
        let reply = transport
            .put_bytes(&self.url(suffix), &headers, body)
            .map_err(AppsError::Unavailable)?;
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

    fn check_record(&self, id: &str, missing: &str) -> Result<(), AppsError> {
        if id.is_empty() {
            return Err(AppsError::Invalid(missing.into()));
        }
        if self.slug.is_empty() {
            return Err(AppsError::Invalid("holding slug is required".into()));
        }
        Ok(())
    }

    fn msg_members_page(data: &Value, id: &str, is_team: bool) -> Result<MembersPage, AppsError> {
        let got = data
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| AppsError::Unavailable("malformed members list".into()))?;
        let flag = data
            .get("isTeam")
            .and_then(Value::as_bool)
            .ok_or_else(|| AppsError::Unavailable("malformed members list".into()))?;
        if got != id || flag != is_team || !data.get("detail").is_some_and(Value::is_object) {
            return Err(AppsError::Unavailable("malformed members list".into()));
        }
        let rows = data
            .get("members")
            .and_then(Value::as_array)
            .ok_or_else(|| AppsError::Unavailable("missing members list".into()))?;
        if rows.len() > 1000 {
            return Err(AppsError::Unavailable("malformed members list".into()));
        }
        let mut seen = BTreeSet::new();
        let mut members = Vec::new();
        for row in rows {
            let person = msg_person_of(row)
                .ok_or_else(|| AppsError::Unavailable("malformed member row".into()))?;
            if !seen.insert(person.id.clone()) {
                return Err(AppsError::Unavailable("malformed member row".into()));
            }
            members.push(person);
        }
        Ok(MembersPage {
            id: id.to_owned(),
            is_team,
            members,
        })
    }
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

impl FetchError {
    fn into_error(self) -> AppsError {
        match self {
            FetchError::Transport(message) => AppsError::Unavailable(message),
            FetchError::Invalid(message) => AppsError::Invalid(message),
            FetchError::Http {
                status,
                code,
                message,
            } => match status {
                401 => AppsError::Unauthorized,
                403 if code.as_deref() == Some("BROADCAST_SCOPE") => {
                    AppsError::BroadcastScope(message)
                }
                403 if code.as_deref() == Some("AUDIENCE_FORBIDDEN") => {
                    AppsError::Forbidden(message)
                }
                403
                    if matches!(
                        code.as_deref(),
                        Some("HANDBOOK_EDITOR_REQUIRED" | "HANDBOOK_OWNER_REQUIRED")
                    ) =>
                {
                    AppsError::Forbidden(message)
                }
                403
                    if matches!(
                        code.as_deref(),
                        Some(
                            "CALENDAR_FORBIDDEN"
                            | "CALENDAR_COMPANY_FORBIDDEN"
                            | "PERMISSION_REQUIRED"
                            | "PLAN_ITEM_UNAVAILABLE"
                            | "COMMENT_AUTHOR_REQUIRED"
                            | "POST_AUTHOR_REQUIRED"
                            | "POST_MODERATOR_REQUIRED"
                            | "TASK_CREATOR_REQUIRED"
                            | "TASK_DELEGATION_REQUIRED"
                            | "TASK_SCOPE_REQUIRED"
                            | "MODULE_FORBIDDEN"
                            | "STAFF_LINK_REQUIRED"
                            | "ORIGIN_FORBIDDEN",
                        )
                    ) =>
                {
                    AppsError::Forbidden(message)
                }
                403
                    if matches!(
                        code.as_deref(),
                        Some("OWNER_REQUIRED" | "ROOM_MEMBER_REQUIRED")
                    ) =>
                {
                    AppsError::Forbidden(message)
                }
                403
                    if matches!(code.as_deref(), Some("EXECUTIVE_AUTHOR_REQUIRED")) =>
                {
                    AppsError::Forbidden(message)
                }
                403 => AppsError::Forbidden(message),
                404 => AppsError::NotFound,
                409 | 429 => AppsError::Conflict(message),
                400 | 422 => AppsError::Invalid(message),
                _ => AppsError::Unavailable(message),
            },
        }
    }
}

fn id_of(row: &Value) -> Option<String> {
    let id = row.get("id")?.as_str()?;
    if id.is_empty() {
        None
    } else {
        Some(id.to_owned())
    }
}

fn req_str(row: &Value, key: &str) -> Option<String> {
    text_of(row, key).map(str::to_owned)
}

fn req_int(row: &Value, key: &str) -> Option<i64> {
    row.get(key)?.as_i64()
}

fn req_bool(row: &Value, key: &str) -> Option<bool> {
    row.get(key)?.as_bool()
}

fn post_state_of(row: &Value) -> Option<(i64, bool, bool)> {
    let count = req_int(row, "appreciationCount")?;
    if count < 0 {
        return None;
    }
    Some((
        count,
        req_bool(row, "appreciated")?,
        req_bool(row, "followed")?,
    ))
}

fn post_version_of(row: &Value) -> Option<Option<i64>> {
    match row.get("version") {
        None | Some(Value::Null) => Some(None),
        Some(Value::Number(value)) => match value.as_i64() {
            Some(version) if (1..=FEED_MAX_VERSION).contains(&version) => Some(Some(version)),
            _ => None,
        },
        Some(_) => None,
    }
}

fn post_list_of(row: &Value) -> Option<Post> {
    let (appreciation_count, appreciated, followed) = post_state_of(row)?;
    Some(Post {
        id: id_of(row)?,
        kind: req_str(row, "kind")?,
        author_name: req_str(row, "authorName")?,
        body: req_str(row, "body")?,
        audience: req_str(row, "audience")?,
        comment_count: req_int(row, "commentCount")?,
        appreciation_count,
        appreciated,
        followed,
        created_at: req_int(row, "createdAt")?,
        version: post_version_of(row)?,
    })
}

fn post_detail_of(row: &Value) -> Option<Post> {
    let (appreciation_count, appreciated, followed) = post_state_of(row)?;
    Some(Post {
        id: id_of(row)?,
        kind: req_str(row, "kind")?,
        author_name: req_str(row, "author_name")?,
        body: req_str(row, "body")?,
        audience: req_str(row, "audienceLabel")?,
        comment_count: req_int(row, "commentCount")?,
        appreciation_count,
        appreciated,
        followed,
        created_at: req_int(row, "created_at")?,
        version: post_version_of(row)?,
    })
}

fn story_of(row: &Value) -> Option<Story> {
    let author_id = req_str(row, "authorId")?;
    let author_name = req_str(row, "authorName")?;
    let title = req_str(row, "title")?;
    let body = req_str(row, "body")?;
    let theme = req_str(row, "theme")?;
    let audience = req_str(row, "audience")?;
    let version = req_int(row, "version")?;
    let created_at = req_int(row, "createdAt")?;
    if !bounded_text(&author_id, 180)
        || author_name.trim().is_empty()
        || author_name.chars().count() > 180
        || author_name.chars().any(char::is_control)
        || js_trim(&title).is_empty()
        || title.chars().count() > 80
        || title.chars().any(char::is_control)
        || js_trim(&body).is_empty()
        || body.chars().count() > 500
        || !matches!(theme.as_str(), "sage" | "sunset" | "sky" | "plum")
        || !matches!(audience.as_str(), "Branch" | "Holding")
        || !(1..=FEED_MAX_VERSION).contains(&version)
        || created_at < 0
    {
        return None;
    }
    Some(Story {
        id: id_of(row)?,
        author_id,
        author_name,
        title,
        body,
        theme,
        audience,
        version,
        created_at,
    })
}

fn revision_of(row: &Value) -> Option<PostRevision> {
    let prior_version = req_int(row, "prior_version")?;
    let action = req_str(row, "action")?;
    let body = req_str(row, "body")?;
    let created_at = req_int(row, "created_at")?;
    if !(1..=FEED_MAX_VERSION).contains(&prior_version)
        || action.trim().is_empty()
        || action.chars().count() > 180
        || action.chars().any(char::is_control)
        || body.chars().count() > 30_000
        || created_at < 0
    {
        return None;
    }
    Some(PostRevision {
        prior_version,
        action,
        body,
        created_at,
    })
}

fn story_receipt_of(
    row: &Value,
    want_id: Option<&str>,
    want_version: i64,
    want_status: &str,
) -> Option<StoryReceipt> {
    let id = row.get("id")?.as_str()?;
    if !bounded_text(id, 180) {
        return None;
    }
    if let Some(want) = want_id {
        if id != want {
            return None;
        }
    }
    let version = row.get("version")?.as_i64()?;
    let status = row.get("status")?.as_str()?;
    if version != want_version || status != want_status {
        return None;
    }
    Some(StoryReceipt {
        id: id.to_owned(),
        version,
        status: status.to_owned(),
    })
}

fn feed_receipt_of(
    row: &Value,
    want_id: &str,
    want_version: Option<i64>,
    want_status: &str,
) -> Option<FeedActionReceipt> {
    let id = row.get("id")?.as_str()?;
    if id != want_id || !bounded_text(id, 180) {
        return None;
    }
    let version = row.get("version")?.as_i64()?;
    let status = row.get("status")?.as_str()?;
    let version_ok = match want_version {
        Some(expected) => expected.checked_add(1) == Some(version),
        None => (1..=FEED_MAX_VERSION).contains(&version),
    };
    if !version_ok || status != want_status {
        return None;
    }
    Some(FeedActionReceipt {
        id: id.to_owned(),
        version,
        status: status.to_owned(),
    })
}

fn feed_version_of(expected_version: i64) -> Result<i64, AppsError> {
    if expected_version < 1 || expected_version > FEED_MAX_VERSION - 1 {
        return Err(AppsError::Invalid("a valid version is required".into()));
    }
    Ok(expected_version)
}

fn js_trim(value: &str) -> &str {
    value.trim_matches(|c: char| {
        matches!(
            c,
            '\u{0009}'..='\u{000d}'
                | '\u{0020}'
                | '\u{00a0}'
                | '\u{1680}'
                | '\u{2000}'..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
        )
    })
}

fn feed_tag_of(tag: &str) -> Result<String, AppsError> {
    let value = js_trim(tag).to_ascii_lowercase();
    let bytes = value.as_bytes();
    let valid = !bytes.is_empty()
        && bytes.len() <= 40
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes[1..]
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-'));
    if !valid {
        return Err(AppsError::Invalid("a valid topic tag is required".into()));
    }
    Ok(value)
}

fn feed_id_of(id: &str, message: &str) -> Result<(), AppsError> {
    if !bounded_text(id, 180) {
        return Err(AppsError::Invalid(message.into()));
    }
    Ok(())
}

fn notice_list_of(row: &Value) -> Option<Notice> {
    Some(Notice {
        id: id_of(row)?,
        title: req_str(row, "title")?,
        body: String::new(),
        accepted: req_int(row, "accepted_count")?,
        delivered: req_int(row, "delivered_count")?,
        created_at: req_int(row, "created_at")?,
    })
}

fn notice_detail_of(row: &Value) -> Option<Notice> {
    Some(Notice {
        id: id_of(row)?,
        title: req_str(row, "title")?,
        body: req_str(row, "body")?,
        accepted: req_int(row, "acceptedCount")?,
        delivered: req_int(row, "completedCount")?,
        created_at: req_int(row, "created_at")?,
    })
}

fn key_ok(value: &str) -> bool {
    valid_command_key(value)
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

fn menu_id_ok(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 180 && !value.chars().any(char::is_control)
}

fn check_menu_ref(slug: &str, menu_id: &str) -> Result<(), AppsError> {
    if !menu_id_ok(menu_id) {
        return Err(AppsError::Invalid("menu reference is required".into()));
    }
    if slug.is_empty() {
        return Err(AppsError::Invalid("holding slug is required".into()));
    }
    Ok(())
}

fn bounded_text(value: &str, max: usize) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= max
        && !value.chars().any(char::is_control)
}

fn identifier_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 64
        && value.as_bytes()[0].is_ascii_lowercase()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

fn binding_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 80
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
        && !value.split('.').enumerate().any(|(index, segment)| {
            segment == "core"
                || (index == 0 && segment.split(['_', '-']).next() == Some("core"))
        })
}

fn default_ok(kind: MenuFieldKind, value: &Value) -> bool {
    match kind {
        MenuFieldKind::Text | MenuFieldKind::Date => value.is_string(),
        MenuFieldKind::Number | MenuFieldKind::Money => value.as_i64().is_some(),
        MenuFieldKind::Boolean => value.is_boolean(),
    }
}

fn rule_of(row: &Value) -> Option<(Option<i64>, Option<i64>, Option<i64>, Option<i64>)> {
    let rule = match row.get("validation") {
        None | Some(Value::Null) => return Some((None, None, None, None)),
        Some(rule) => rule,
    };
    let object = rule.as_object()?;
    let read = |key: &str| -> Option<Option<i64>> {
        match object.get(key) {
            None | Some(Value::Null) => Some(None),
            Some(Value::Number(number)) => number.as_i64().map(Some),
            Some(_) => None,
        }
    };
    let bounds = (
        read("minLength")?,
        read("maxLength")?,
        read("minValue")?,
        read("maxValue")?,
    );
    let negative = [bounds.0, bounds.1, bounds.2, bounds.3]
        .into_iter()
        .flatten()
        .any(|value| value < 0);
    let inverted = bounds.0.zip(bounds.1).is_some_and(|(min, max)| min > max)
        || bounds.2.zip(bounds.3).is_some_and(|(min, max)| min > max);
    if negative || inverted {
        return None;
    }
    Some(bounds)
}

fn audience_tags(row: &Value, key: &str) -> Option<Vec<String>> {
    let tags = match row.get(key) {
        None => return Some(Vec::new()),
        Some(tags) => tags.as_array()?,
    };
    if tags.len() > 8 {
        return None;
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut audience: Vec<String> = Vec::new();
    for tag in tags {
        let tag = tag.as_str()?;
        if !bounded_text(tag, 64) || !seen.insert(tag) {
            return None;
        }
        audience.push(tag.to_owned());
    }
    Some(audience)
}

fn menu_field_of(row: &Value) -> Option<MenuFieldDef> {
    let name = row.get("name")?.as_str()?;
    if !identifier_ok(name) {
        return None;
    }
    let label = row.get("label")?.as_str()?;
    if !bounded_text(label, 120) {
        return None;
    }
    let kind = MenuFieldKind::parse(row.get("kind")?.as_str()?)?;
    let required = match row.get("required") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(_) => return None,
    };
    let (min_length, max_length, min_value, max_value) = rule_of(row)?;
    let default = match row.get("default") {
        None | Some(Value::Null) => None,
        Some(value) => {
            if !default_ok(kind, value) {
                return None;
            }
            Some(value.clone())
        }
    };
    let audience = audience_tags(row, "audience")?;
    audience_tags(row, "readAudience")?;
    audience_tags(row, "exportAudience")?;
    let extension = row.get("extensionField")?.as_str()?;
    if !binding_ok(extension) {
        return None;
    }
    Some(MenuFieldDef {
        name: name.to_owned(),
        label: label.to_owned(),
        kind,
        required,
        min_length,
        max_length,
        min_value,
        max_value,
        default,
        audience,
    })
}

fn published_of(row: &Value) -> Option<PublishedMenu> {
    let id = row.get("id")?.as_str()?;
    if !bounded_text(id, 180) {
        return None;
    }
    let company_id = row.get("companyId")?.as_str()?;
    if !bounded_text(company_id, 180) {
        return None;
    }
    let title = row.get("title")?.as_str()?;
    if !bounded_text(title, 200) {
        return None;
    }
    let version = row.get("version")?.as_i64()?;
    if version < 1 {
        return None;
    }
    if row.get("state")?.as_str()? != "published" {
        return None;
    }
    let collection = row.get("storage")?.get("collection")?.as_str()?;
    if !binding_ok(collection) {
        return None;
    }
    let rows = row.get("fields")?.as_array()?;
    if rows.is_empty() || rows.len() > 100 {
        return None;
    }
    let mut fields: Vec<MenuFieldDef> = Vec::new();
    let mut names: BTreeSet<String> = BTreeSet::new();
    let mut extensions: BTreeSet<String> = BTreeSet::new();
    for field_row in rows {
        let field = menu_field_of(field_row)?;
        if !names.insert(field.name.clone()) {
            return None;
        }
        let extension = field_row.get("extensionField")?.as_str()?;
        if !extensions.insert(extension.to_owned()) {
            return None;
        }
        fields.push(field);
    }
    Some(PublishedMenu {
        id: id.to_owned(),
        title: title.to_owned(),
        version,
        collection: collection.to_owned(),
        fields,
    })
}

fn summary_of(row: &Value) -> Option<PublishedMenuSummary> {
    let id = row.get("id")?.as_str()?;
    if !bounded_text(id, 180) {
        return None;
    }
    let title = row.get("title")?.as_str()?;
    if !bounded_text(title, 200) {
        return None;
    }
    let version = row.get("version")?.as_i64()?;
    if version < 1 {
        return None;
    }
    Some(PublishedMenuSummary {
        id: id.to_owned(),
        title: title.to_owned(),
        version,
    })
}

fn page_id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.chars().count() <= 180
        && !value.chars().any(char::is_control)
}

fn page_title_ok(value: &str) -> bool {
    !value.trim().is_empty()
        && value.trim() == value
        && value.chars().count() <= 180
        && !value.chars().any(char::is_control)
}

fn decoded_segment(segment: &str) -> Option<String> {
    let bytes = segment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let pair = std::str::from_utf8(bytes.get(index + 1..index + 3)?).ok()?;
            out.push(u8::from_str_radix(pair, 16).ok()?);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn encoded_traversal(route: &str) -> bool {
    route.split('/').any(|segment| {
        if !segment.contains('%') {
            return false;
        }
        match decoded_segment(segment) {
            None => true,
            Some(decoded) => {
                decoded == ".."
                    || decoded.contains('/')
                    || decoded.contains('\\')
                    || decoded.contains('%')
                    || decoded
                        .chars()
                        .any(|ch| ch.is_control() || ch.is_whitespace())
            }
        }
    })
}

fn page_route_ok(route: &str) -> bool {
    route.chars().count() <= 500
        && !route.is_empty()
        && !route.contains("//")
        && !route.contains('\\')
        && !route.chars().any(|ch| ch.is_control() || ch.is_whitespace())
        && route.split('/').all(|segment| segment != "..")
        && !encoded_traversal(route)
        && route.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b'-' | b'.' | b'_' | b'~' | b'/' | b'?' | b'&' | b'=' | b'#' | b'+' | b',' | b':'
                        | b';'
                )
        })
}

fn workspace_pages_of(data: &Value, menu_id: &str) -> Option<Vec<PublishedWorkspacePage>> {
    if data.get("menuVersion")?.as_i64()? < 1 {
        return None;
    }
    let page_id = data.get("pageId")?.as_str()?;
    if !page_id_ok(page_id) {
        return None;
    }
    let document = data.get("document")?;
    if document.get("version")?.as_i64()? < 1
        || !page_id_ok(document.get("id")?.as_str()?)
        || !page_title_ok(document.get("title")?.as_str()?)
    {
        return None;
    }
    let rows = document.get("pages")?.as_array()?;
    if rows.is_empty() || rows.len() > 64 {
        return None;
    }
    let mut pages: Vec<PublishedWorkspacePage> = Vec::new();
    let mut ids: BTreeSet<String> = BTreeSet::new();
    let mut routes: BTreeSet<String> = BTreeSet::new();
    for row in rows {
        let id = row.get("id")?.as_str()?;
        let title = row.get("title")?.as_str()?;
        let route = row.get("route")?.as_str()?;
        if !page_id_ok(id)
            || !page_title_ok(title)
            || !page_route_ok(route)
            || !ids.insert(id.to_owned())
            || !routes.insert(route.to_owned())
        {
            return None;
        }
        pages.push(PublishedWorkspacePage {
            menu_id: menu_id.to_owned(),
            id: id.to_owned(),
            title: title.to_owned(),
            route: route.to_owned(),
            approved: true,
        });
    }
    if !pages.iter().any(|page| page.id == page_id) {
        return None;
    }
    Some(pages)
}

fn menu_cursor_of(data: &Value) -> Result<Option<String>, AppsError> {
    let next_cursor = match data.get("nextCursor") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => {
            return Err(AppsError::Unavailable(
                "malformed published menu cursor".into(),
            ));
        }
    };
    if next_cursor.as_deref() == Some("") {
        return Err(AppsError::Unavailable(
            "malformed published menu cursor".into(),
        ));
    }
    if let Some(has_more) = data.get("hasMore") {
        let consistent = has_more.as_bool() == Some(next_cursor.is_some());
        if !consistent {
            return Err(AppsError::Unavailable(
                "malformed published menu page".into(),
            ));
        }
    }
    Ok(next_cursor)
}

fn submitted_value_ok(value: &Value) -> bool {
    match value {
        Value::String(text) => {
            text.chars().count() <= 4000
                && !text.chars().any(|character| {
                    character.is_control() && character != '\n' && character != '\t'
                })
        }
        Value::Bool(_) => true,
        Value::Number(number) => number.as_i64().is_some(),
        _ => false,
    }
}

fn submitted_of(row: &Value, menu_id: &str, version: i64) -> Option<SubmittedMenu> {
    let got_id = row.get("menuId")?.as_str()?;
    let company_id = row.get("companyId")?.as_str()?;
    let got_version = row.get("version")?.as_i64()?;
    let collection = row.get("collection")?.as_str()?;
    if got_id != menu_id
        || got_version != version
        || !bounded_text(company_id, 180)
        || !binding_ok(collection)
    {
        return None;
    }
    let mut counts: [Option<usize>; 2] = [None, None];
    for (slot, key) in ["values", "extensionValues"].into_iter().enumerate() {
        let map = match row.get(key) {
            None => return None,
            Some(Value::Object(map)) => map,
            Some(_) => return None,
        };
        if map.len() > 100 {
            return None;
        }
        for (name, value) in map {
            let name_ok = if slot == 0 {
                identifier_ok(name)
            } else {
                binding_ok(name)
            };
            if !name_ok || !submitted_value_ok(value) {
                return None;
            }
        }
        counts[slot] = Some(map.len());
    }
    if counts[0].is_none() || counts[1].is_none() || counts[0] != counts[1] {
        return None;
    }
    Some(SubmittedMenu {
        menu_id: got_id.to_owned(),
        company_id: company_id.to_owned(),
        version: got_version,
        collection: collection.to_owned(),
    })
}

fn comment_of(row: &Value) -> Option<PostComment> {
    let parent_id = match row.get("parent_comment_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if bounded_text(value, 180) => Some(value.clone()),
        Some(_) => return None,
    };
    let parent = match row.get("parent_author_name") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        Some(_) => return None,
    };
    Some(PostComment {
        id: id_of(row)?,
        post_id: req_str(row, "post_id")?,
        author_name: req_str(row, "author_name")?,
        body: req_str(row, "body")?,
        created_at: req_int(row, "created_at")?,
        parent_comment_id: parent_id,
        parent_author_name: parent,
    })
}

fn comment_cursor_of(data: &Value) -> Result<Option<String>, AppsError> {
    let next_cursor = match data.get("nextCursor") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => {
            return Err(AppsError::Unavailable("malformed comment cursor".into()));
        }
    };
    let has_more = match data.get("hasMore") {
        Some(Value::Bool(value)) => Some(*value),
        _ => {
            return Err(AppsError::Unavailable("malformed comment page".into()));
        }
    };
    if next_cursor.as_deref() == Some("") {
        return Err(AppsError::Unavailable("malformed comment cursor".into()));
    }
    if has_more != Some(next_cursor.is_some()) {
        return Err(AppsError::Unavailable("malformed comment page".into()));
    }
    Ok(next_cursor)
}

fn posted_comment_of(row: &Value) -> Option<PostedComment> {
    let id = row.get("id")?.as_str()?;
    if !bounded_text(id, 180) {
        return None;
    }
    let version = row.get("version")?.as_i64()?;
    let status = row.get("status")?.as_str()?;
    if version < 1 || status != "published" {
        return None;
    }
    Some(PostedComment {
        id: id.to_owned(),
        version,
        status: status.to_owned(),
    })
}

fn posted_post_of(row: &Value) -> Option<PostedPost> {
    let id = row.get("id")?.as_str()?;
    if !bounded_text(id, 180) {
        return None;
    }
    let version = row.get("version")?.as_i64()?;
    let status = row.get("status")?.as_str()?;
    if version < 1 || status != "published" {
        return None;
    }
    Some(PostedPost {
        id: id.to_owned(),
        version,
        status: status.to_owned(),
    })
}

fn draft_receipt_of(
    row: &Value,
    want_id: Option<&str>,
    want_version: Option<i64>,
    want_status: &str,
) -> Option<PostDraftReceipt> {
    let id = row.get("id")?.as_str()?;
    if !bounded_text(id, 180) {
        return None;
    }
    if let Some(want) = want_id {
        if id != want {
            return None;
        }
    }
    let version = row.get("version")?.as_i64()?;
    let status = row.get("status")?.as_str()?;
    let version_ok = match want_version {
        Some(expected) => expected.checked_add(1) == Some(version),
        None => version == 1,
    };
    if !version_ok || status != want_status {
        return None;
    }
    Some(PostDraftReceipt {
        id: id.to_owned(),
        version,
        status: status.to_owned(),
    })
}

fn draft_audience_of(audience: PostAudience, branch: Option<&str>) -> Result<Value, AppsError> {
    match audience {
        PostAudience::Holding => Ok(serde_json::json!({ "kind": "company" })),
        PostAudience::Branch => {
            let id = branch.filter(|value| bounded_text(value, 180)).ok_or_else(|| {
                AppsError::Invalid("branch audience is required".into())
            })?;
            Ok(serde_json::json!({ "kind": "branch", "id": id }))
        }
    }
}

fn post_state_receipt_of(
    row: &Value,
    post_id: &str,
    expected_status: &str,
) -> Option<PostStateReceipt> {
    let id = row.get("id")?.as_str()?;
    if id != post_id || !bounded_text(id, 180) {
        return None;
    }
    let version = row.get("version")?.as_i64()?;
    let status = row.get("status")?.as_str()?;
    if version < 1 || status != expected_status {
        return None;
    }
    Some(PostStateReceipt {
        id: id.to_owned(),
        version,
        status: status.to_owned(),
    })
}

fn notice_title_body<'a>(title: &'a str, body: &'a str) -> Result<(&'a str, &'a str), AppsError> {
    let title = title.trim();
    if title.is_empty() {
        return Err(AppsError::Invalid("notice title is required".into()));
    }
    if title.encode_utf16().count() > 160 {
        return Err(AppsError::Invalid("notice title is too long".into()));
    }
    let body = body.trim();
    if body.is_empty() {
        return Err(AppsError::Invalid("notice body is required".into()));
    }
    if body.encode_utf16().count() > 5000 {
        return Err(AppsError::Invalid("notice body is too long".into()));
    }
    Ok((title, body))
}

fn inbox_person_of(row: &Value) -> Option<InboxPerson> {
    let id = req_str(row, "id")?;
    if !bounded_text(&id, 180) {
        return None;
    }
    let email = match row.get("email") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(value)) if value.chars().count() <= 500 => value.clone(),
        Some(_) => return None,
    };
    Some(InboxPerson {
        id,
        name: msg_text_of(row, "name", 500)?,
        email,
    })
}

fn posted_notice_of(row: &Value) -> Option<PostedNotice> {
    let id = row.get("id")?.as_str()?;
    if !bounded_text(id, 180) {
        return None;
    }
    let recipient_count = row.get("recipientCount")?.as_i64()?;
    if recipient_count < 0 {
        return None;
    }
    Some(PostedNotice {
        id: id.to_owned(),
        recipient_count,
    })
}

fn opt_ts_of(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::Number(value)) => match value.as_i64() {
            Some(number) if number >= 0 => Some(Some(number)),
            _ => None,
        },
        Some(_) => None,
    }
}

fn notification_of(row: &Value) -> Option<Notification> {
    let category = req_str(row, "category")?;
    NotificationCategory::parse(&category)?;
    let created_at = req_int(row, "createdAt")?;
    if created_at < 0 {
        return None;
    }
    let href = match row.get("href") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => return None,
    };
    Some(Notification {
        id: id_of(row)?,
        event_id: req_str(row, "eventId")?,
        category,
        message: req_str(row, "message")?,
        href,
        created_at,
        read_at: opt_ts_of(row, "readAt")?,
        archived_at: opt_ts_of(row, "archivedAt")?,
        source_type: req_str(row, "sourceType")?,
        source_id: req_str(row, "sourceId")?,
    })
}

fn notification_cursor_of(data: &Value) -> Result<Option<String>, AppsError> {
    let next_cursor = match data.get("nextCursor") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => {
            return Err(AppsError::Unavailable(
                "malformed notification cursor".into(),
            ));
        }
    };
    let has_more = match data.get("hasMore") {
        Some(Value::Bool(value)) => Some(*value),
        _ => {
            return Err(AppsError::Unavailable("malformed notification page".into()));
        }
    };
    if next_cursor.as_deref() == Some("") {
        return Err(AppsError::Unavailable(
            "malformed notification cursor".into(),
        ));
    }
    if has_more != Some(next_cursor.is_some()) {
        return Err(AppsError::Unavailable("malformed notification page".into()));
    }
    Ok(next_cursor)
}

fn notification_state_of(
    row: &Value,
    id: &str,
    read: Option<bool>,
    archived: Option<bool>,
) -> Option<NotificationStateReceipt> {
    let got = row.get("id")?.as_str()?;
    if got != id || !bounded_text(got, 180) {
        return None;
    }
    if row.get("readAt").is_none() || row.get("archivedAt").is_none() {
        return None;
    }
    let read_at = opt_ts_of(row, "readAt")?;
    let archived_at = opt_ts_of(row, "archivedAt")?;
    if read == Some(true) && read_at.is_none() {
        return None;
    }
    if read == Some(false) && read_at.is_some() {
        return None;
    }
    if archived == Some(true) && archived_at.is_none() {
        return None;
    }
    if archived == Some(false) && archived_at.is_some() {
        return None;
    }
    Some(NotificationStateReceipt {
        id: got.to_owned(),
        read_at,
        archived_at,
    })
}

fn inbox_summary_of(row: &Value) -> Option<InboxSummary> {
    let unread = req_int(row, "unread")?;
    let categories = row.get("categories")?;
    let work = req_int(categories, "work")?;
    let calendar = req_int(categories, "calendar")?;
    let mention = req_int(categories, "mention")?;
    let notice = req_int(categories, "notice")?;
    let system = req_int(categories, "system")?;
    if unread < 0 || work < 0 || calendar < 0 || mention < 0 || notice < 0 || system < 0 {
        return None;
    }
    let total = work
        .checked_add(calendar)?
        .checked_add(mention)?
        .checked_add(notice)?
        .checked_add(system)?;
    if unread != total {
        return None;
    }
    Some(InboxSummary {
        unread,
        work,
        calendar,
        mention,
        notice,
        system,
    })
}

fn opt_text_of(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(value)) if bounded_text(value, 180) => Some(Some(value.clone())),
        Some(_) => None,
    }
}

fn handbook_access_of(data: &Value) -> Result<(bool, bool), AppsError> {
    let access = data
        .get("access")
        .ok_or_else(|| AppsError::Unavailable("malformed handbook access".into()))?;
    let editor = access
        .get("editor")
        .and_then(Value::as_bool)
        .ok_or_else(|| AppsError::Unavailable("malformed handbook access".into()))?;
    let owner = match access.get("owner") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(_) => {
            return Err(AppsError::Unavailable("malformed handbook access".into()));
        }
    };
    Ok((editor, owner))
}

fn handbook_category_of(row: &Value) -> Option<HandbookCategory> {
    HandbookCategory::parse(req_str(row, "category")?.as_str())
}

fn handbook_cursor_of(data: &Value) -> Result<(Option<String>, Option<String>), AppsError> {
    let read = |key: &str| -> Result<Option<String>, AppsError> {
        match data.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(value)) if !value.is_empty() => Ok(Some(value.clone())),
            Some(_) => Err(AppsError::Unavailable("malformed handbook cursor".into())),
        }
    };
    let next_cursor = read("nextCursor")?;
    let previous_cursor = read("previousCursor")?;
    let has_more = match data.get("hasMore") {
        Some(Value::Bool(value)) => Some(*value),
        _ => {
            return Err(AppsError::Unavailable("malformed handbook page".into()));
        }
    };
    if has_more != Some(next_cursor.is_some()) {
        return Err(AppsError::Unavailable("malformed handbook page".into()));
    }
    Ok((next_cursor, previous_cursor))
}

fn handbook_article_of(row: &Value) -> Option<HandbookArticle> {
    let id = req_str(row, "id")?;
    if !bounded_text(&id, 180) {
        return None;
    }
    let page_key = req_str(row, "page_key")?;
    if !bounded_text(&page_key, 180) {
        return None;
    }
    let version = req_int(row, "version")?;
    let archived = req_int(row, "archived")?;
    let revision = req_int(row, "revision")?;
    let title = req_str(row, "title")?;
    if version < 1 || archived < 0 || revision < 1 || !bounded_text(&title, 200) {
        return None;
    }
    Some(HandbookArticle {
        id,
        page_key,
        version,
        archived,
        revision,
        title,
        category: handbook_category_of(row)?,
        excerpt: req_str(row, "excerpt")?,
        published_at: opt_ts_of(row, "published_at")?,
    })
}

fn handbook_revision_of(row: &Value) -> Option<HandbookRevision> {
    let revision = req_int(row, "revision")?;
    let title = req_str(row, "title")?;
    let body = req_str(row, "body")?;
    let created_by = req_str(row, "created_by")?;
    let created_at = req_int(row, "created_at")?;
    if revision < 1
        || !bounded_text(&title, 200)
        || body.encode_utf16().count() > 40_000
        || !bounded_text(&created_by, 180)
        || created_at < 0
    {
        return None;
    }
    Some(HandbookRevision {
        revision,
        title,
        category: handbook_category_of(row)?,
        body,
        created_by,
        created_at,
        published_by: opt_text_of(row, "published_by")?,
        published_at: opt_ts_of(row, "published_at")?,
    })
}

fn handbook_history_of(row: &Value) -> Option<HandbookHistory> {
    let revision = req_int(row, "revision")?;
    let title = req_str(row, "title")?;
    let created_by = req_str(row, "created_by")?;
    let created_at = req_int(row, "created_at")?;
    if revision < 1 || !bounded_text(&title, 200) || !bounded_text(&created_by, 180) || created_at < 0
    {
        return None;
    }
    Some(HandbookHistory {
        revision,
        title,
        category: handbook_category_of(row)?,
        created_by,
        created_at,
        published_by: opt_text_of(row, "published_by")?,
        published_at: opt_ts_of(row, "published_at")?,
    })
}

fn opt_revision_of(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::Number(value)) => match value.as_i64() {
            Some(number) if number >= 1 => Some(Some(number)),
            _ => None,
        },
        Some(_) => None,
    }
}

fn handbook_detail_of(
    data: &Value,
    id: &str,
    editor: bool,
    owner: bool,
) -> Option<HandbookDetail> {
    let article = data.get("article")?;
    let got = article.get("id")?.as_str()?;
    if got != id || !bounded_text(got, 180) {
        return None;
    }
    let version = req_int(article, "version")?;
    let archived = req_int(article, "archived")?;
    if version < 1 || archived < 0 {
        return None;
    }
    let mut history = Vec::new();
    for row in data.get("history")?.as_array()? {
        history.push(handbook_history_of(row)?);
    }
    Some(HandbookDetail {
        id: got.to_owned(),
        version,
        draft_revision: opt_revision_of(article, "draft_revision")?,
        published_revision: opt_revision_of(article, "published_revision")?,
        archived,
        editor,
        owner,
        revision: handbook_revision_of(data.get("revision")?)?,
        history,
    })
}

fn handbook_editor_of(row: &Value) -> Option<HandbookEditor> {
    let user_id = req_str(row, "user_id")?;
    let granted_at = req_int(row, "granted_at")?;
    if user_id.is_empty() || user_id.encode_utf16().count() > 160 || granted_at < 0 {
        return None;
    }
    Some(HandbookEditor { user_id, granted_at })
}

fn handbook_receipt_of(
    row: &Value,
    want_id: Option<&str>,
    want_version: i64,
    want_revision: Option<i64>,
    want_status: &str,
) -> Option<HandbookReceipt> {
    let id = row.get("id")?.as_str()?;
    if !bounded_text(id, 180) {
        return None;
    }
    if let Some(want) = want_id {
        if id != want {
            return None;
        }
    }
    let version = row.get("version")?.as_i64()?;
    let revision = row.get("revision")?.as_i64()?;
    let status = row.get("status")?.as_str()?;
    if version != want_version || status != want_status {
        return None;
    }
    match want_revision {
        Some(want) if revision != want => return None,
        None if revision < 1 => return None,
        _ => {}
    }
    Some(HandbookReceipt {
        id: id.to_owned(),
        version,
        revision,
        status: status.to_owned(),
    })
}

fn handbook_draft_of(title: &str, body: &str) -> Result<(String, String), AppsError> {
    let title = title.trim();
    if title.is_empty() {
        return Err(AppsError::Invalid("handbook title is required".into()));
    }
    if title.encode_utf16().count() > 200 {
        return Err(AppsError::Invalid("handbook title is too long".into()));
    }
    if body.trim().is_empty() {
        return Err(AppsError::Invalid("handbook body is required".into()));
    }
    if body.encode_utf16().count() > 40_000 {
        return Err(AppsError::Invalid("handbook body is too long".into()));
    }
    Ok((title.to_owned(), body.to_owned()))
}

fn handbook_version_of(expected_version: i64, allow_zero: bool) -> Result<i64, AppsError> {
    let minimum = if allow_zero { 0 } else { 1 };
    if expected_version < minimum || expected_version > HANDBOOK_MAX_VERSION - 1 {
        return Err(AppsError::Invalid("handbook version is required".into()));
    }
    Ok(expected_version)
}

fn plan_version_of(expected_version: i64) -> Result<i64, AppsError> {
    if expected_version < 0 || expected_version > PLAN_MAX_VERSION - 1 {
        return Err(AppsError::Invalid("daily plan version is invalid".into()));
    }
    Ok(expected_version)
}

fn plan_text_of(row: &Value, key: &str, max_chars: usize) -> Option<String> {
    let value = req_str(row, key)?;
    if value.chars().count() > max_chars || value.chars().any(char::is_control) {
        return None;
    }
    Some(value)
}

fn plan_opt_text_of(row: &Value, key: &str, max_chars: usize) -> Option<Option<String>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(value)) => {
            if value.chars().count() > max_chars || value.chars().any(char::is_control) {
                None
            } else {
                Some(Some(value.clone()))
            }
        }
        Some(_) => None,
    }
}

fn plan_work_of(row: &Value) -> Option<PlanWork> {
    let item_type = req_str(row, "type")?;
    let id = req_str(row, "id")?;
    let variant = PlanVariant::parse(req_str(row, "variant")?.as_str())?;
    let updated_at = req_int(row, "updatedAt")?;
    if !bounded_text(&item_type, 80)
        || !bounded_text(&id, 200)
        || updated_at < 0
    {
        return None;
    }
    Some(PlanWork {
        item_type,
        id,
        variant,
        title: plan_text_of(row, "title", 300)?,
        detail: plan_text_of(row, "detail", 1000)?,
        href: plan_text_of(row, "href", 500)?,
        status: plan_text_of(row, "status", 80)?,
        queue: plan_text_of(row, "queue", 80)?,
        due_at: opt_ts_of(row, "dueAt")?,
        updated_at,
        next_action: plan_opt_text_of(row, "nextAction", 300)?,
    })
}

fn plan_timing_of(row: &Value) -> Option<(Option<i64>, Option<i64>)> {
    let start = match row.get("startMinute") {
        None | Some(Value::Null) => None,
        Some(Value::Number(value)) => Some(value.as_i64()?),
        Some(_) => return None,
    };
    let planned = match row.get("plannedMinutes") {
        None | Some(Value::Null) => None,
        Some(Value::Number(value)) => Some(value.as_i64()?),
        Some(_) => return None,
    };
    if start.is_some_and(|value| !(0..=1439).contains(&value))
        || planned.is_some_and(|value| !(1..=1440).contains(&value))
        || (start.is_some() && planned.is_none())
        || matches!((start, planned), (Some(s), Some(p)) if s + p > 1440)
    {
        return None;
    }
    Some((start, planned))
}

fn plan_item_of(row: &Value) -> Option<PlanItem> {
    let item_type = req_str(row, "type")?;
    let id = req_str(row, "id")?;
    let variant = PlanVariant::parse(req_str(row, "variant")?.as_str())?;
    let source_updated_at = req_int(row, "sourceUpdatedAt")?;
    if !bounded_text(&item_type, 80) || !bounded_text(&id, 200) || source_updated_at < 0 {
        return None;
    }
    let (start_minute, planned_minutes) = plan_timing_of(row)?;
    let work = plan_work_of(row.get("work")?)?;
    if work.item_type != item_type || work.id != id || work.variant != variant {
        return None;
    }
    Some(PlanItem {
        item_type,
        id,
        variant,
        start_minute,
        planned_minutes,
        source_updated_at,
        work,
    })
}

fn plan_ref_key_of(item_type: &str, id: &str, variant: PlanVariant) -> String {
    serde_json::to_string(&(item_type, id, variant.as_str())).unwrap_or_default()
}

fn plan_view_of(data: &Value, want_date: &str) -> Option<DailyPlanView> {
    let date = req_str(data, "date")?;
    if date != want_date || !cal_date_ok(&date) {
        return None;
    }
    let owner_key = req_str(data, "ownerKey")?;
    if owner_key.is_empty() || owner_key.chars().count() > 400 || owner_key.chars().any(char::is_control) {
        return None;
    }
    let version = req_int(data, "version")?;
    if !(0..=PLAN_MAX_VERSION).contains(&version) {
        return None;
    }
    let hidden_count = req_int(data, "hiddenCount")?;
    let sources_unavailable = req_bool(data, "sourcesUnavailable")?;
    if hidden_count < 0 {
        return None;
    }
    let rows = data.get("items")?.as_array()?;
    if rows.len() > PLAN_MAX_ITEMS {
        return None;
    }
    let mut seen = BTreeSet::new();
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let item = plan_item_of(row)?;
        if item.source_updated_at != item.work.updated_at {
            return None;
        }
        if !seen.insert(plan_ref_key_of(&item.item_type, &item.id, item.variant)) {
            return None;
        }
        items.push(item);
    }
    if items.len() as i64 + hidden_count > PLAN_MAX_ITEMS as i64 {
        return None;
    }
    let choice_rows = data.get("choices")?.as_array()?;
    if choice_rows.len() > 1000 {
        return None;
    }
    let mut seen_choices = BTreeSet::new();
    let mut choices = Vec::with_capacity(choice_rows.len());
    for row in choice_rows {
        let work = plan_work_of(row)?;
        if work.queue == "completed" {
            return None;
        }
        if !seen_choices.insert(plan_ref_key_of(&work.item_type, &work.id, work.variant)) {
            return None;
        }
        choices.push(work);
    }
    Some(DailyPlanView {
        date,
        owner_key,
        version,
        items,
        choices,
        hidden_count,
        sources_unavailable,
    })
}

fn plan_save_body(
    date: &str,
    expected_version: i64,
    items: &[PlanSaveItem],
) -> Result<String, AppsError> {
    if !cal_date_ok(date) {
        return Err(AppsError::Invalid("choose a valid plan date".into()));
    }
    let expected_version = plan_version_of(expected_version)?;
    if items.len() > PLAN_MAX_ITEMS {
        return Err(AppsError::Invalid(
            "keep the daily plan under 40 items".into(),
        ));
    }
    let mut seen = BTreeSet::new();
    let mut saved: Vec<Value> = Vec::with_capacity(items.len());
    for item in items {
        if item.item_type.is_empty()
            || item.item_type.chars().count() > 80
            || item.item_type.chars().any(char::is_control)
            || item.id.is_empty()
            || item.id.chars().count() > 200
            || item.id.chars().any(char::is_control)
            || item.source_updated_at < 0
        {
            return Err(AppsError::Invalid("a valid planned item is required".into()));
        }
        if !seen.insert(plan_ref_key_of(&item.item_type, &item.id, item.variant)) {
            return Err(AppsError::Invalid(
                "add each work item only once per day".into(),
            ));
        }
        if item.start_minute.is_some_and(|value| !(0..=1439).contains(&value))
            || item
                .planned_minutes
                .is_some_and(|value| !(1..=1440).contains(&value))
        {
            return Err(AppsError::Invalid("planned times are out of range".into()));
        }
        if item.start_minute.is_some() && item.planned_minutes.is_none() {
            return Err(AppsError::Invalid(
                "set a duration for a timed work block".into(),
            ));
        }
        if matches!((item.start_minute, item.planned_minutes), (Some(s), Some(p)) if s + p > 1440)
        {
            return Err(AppsError::Invalid(
                "finish the time block within the selected day".into(),
            ));
        }
        saved.push(serde_json::json!({
            "type": item.item_type,
            "id": item.id,
            "variant": item.variant.as_str(),
            "startMinute": item.start_minute,
            "plannedMinutes": item.planned_minutes,
            "sourceUpdatedAt": item.source_updated_at,
        }));
    }
    Ok(serde_json::json!({
        "date": date,
        "expectedVersion": expected_version,
        "items": saved,
    })
    .to_string())
}

fn plan_receipt_of(row: &Value, want_date: &str, want_version: i64) -> Option<PlanReceipt> {
    let date = req_str(row, "date")?;
    let version = req_int(row, "version")?;
    if date != want_date || version != want_version {
        return None;
    }
    Some(PlanReceipt { date, version })
}

fn staff_state_ok(state: &str) -> bool {
    matches!(
        state,
        "draft"
            | "start_approval"
            | "ready"
            | "in_progress"
            | "completion_approval"
            | "rework"
            | "completed"
            | "cancelled"
    )
}

fn staff_version_of(value: i64) -> Result<i64, AppsError> {
    if (1..=STAFF_MAX_VERSION).contains(&value) {
        Ok(value)
    } else {
        Err(AppsError::Invalid("choose a valid task version".into()))
    }
}

fn staff_user_of(value: &str) -> Result<(), AppsError> {
    if value.is_empty() || value.chars().count() > 160 {
        return Err(AppsError::Invalid(
            "choose a current active staff member".into(),
        ));
    }
    Ok(())
}

pub(crate) fn staff_time_ok(value: &str) -> bool {
    let raw = value.trim();
    let bytes = raw.as_bytes();
    if bytes.len() < 20
        || bytes.get(4) != Some(&b'-')
        || bytes.get(7) != Some(&b'-')
        || !matches!(bytes.get(10), Some(b'T' | b't'))
        || bytes.get(13) != Some(&b':')
        || bytes.get(16) != Some(&b':')
    {
        return false;
    }
    let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(&raw[0..4])
        || !digits(&raw[5..7])
        || !digits(&raw[8..10])
        || !digits(&raw[11..13])
        || !digits(&raw[14..16])
        || !digits(&raw[17..19])
    {
        return false;
    }
    let year: i64 = raw[0..4].parse().unwrap_or(0);
    let month: i64 = raw[5..7].parse().unwrap_or(0);
    let day: i64 = raw[8..10].parse().unwrap_or(0);
    let hour: i64 = raw[11..13].parse().unwrap_or(0);
    let minute: i64 = raw[14..16].parse().unwrap_or(0);
    let second: i64 = raw[17..19].parse().unwrap_or(0);
    if !(1970..=9999).contains(&year)
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return false;
    }
    let rest = &raw[19..];
    let rest = rest.strip_prefix('.').map_or(rest, |fraction| {
        let cut = fraction
            .find(|ch: char| !ch.is_ascii_digit())
            .unwrap_or(fraction.len());
        if cut == 0 || cut > 9 {
            ""
        } else {
            &fraction[cut..]
        }
    });
    rest == "Z"
        || rest == "z"
        || (rest.len() == 6
            && (rest.starts_with('+') || rest.starts_with('-'))
            && rest.as_bytes().get(3) == Some(&b':')
            && rest[1..3].bytes().all(|byte| byte.is_ascii_digit())
            && rest[4..6].bytes().all(|byte| byte.is_ascii_digit()))
}

fn staff_id_of(id: &str, missing: &str) -> Result<(), AppsError> {
    if id.is_empty() || id.chars().count() > 180 || id.chars().any(char::is_control) {
        return Err(AppsError::Invalid(missing.into()));
    }
    Ok(())
}

fn staff_approvers_of(row: &Value, key: &str) -> Option<Vec<String>> {
    let raw = req_str(row, key)?;
    let parsed: Vec<String> = serde_json::from_str(&raw).ok()?;
    if parsed.len() > 100
        || parsed
            .iter()
            .any(|value| value.is_empty() || value.chars().count() > 160)
    {
        return None;
    }
    Some(parsed)
}

fn staff_task_of(row: &Value) -> Option<StaffTask> {
    let state = req_str(row, "state")?;
    if !staff_state_ok(&state) {
        return None;
    }
    let version = req_int(row, "version")?;
    let revision = req_int(row, "revision").unwrap_or(1);
    let created_at = req_int(row, "created_at")?;
    let updated_at = req_int(row, "updated_at")?;
    if !(1..=STAFF_MAX_VERSION).contains(&version)
        || !(1..=STAFF_MAX_VERSION).contains(&revision)
        || created_at < 0
        || updated_at < 0
    {
        return None;
    }
    let active_delegation_id = opt_text_of(row, "active_delegation_id")?;
    let active_delegate_user_id = opt_text_of(row, "active_delegate_user_id")?;
    let active_delegate_name = staff_display_of(row, "active_delegate_name", 180)?;
    let active_delegate_expires_at = opt_ts_of(row, "active_delegate_expires_at")?;
    let active_delegate_reason = match row.get("active_delegate_reason") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if value.chars().count() <= 2000 => {
            Some(value.clone())
        }
        Some(_) => return None,
    };
    let active_delegate_version = match row.get("active_delegate_version") {
        None | Some(Value::Null) => None,
        Some(Value::Number(value)) => match value.as_i64() {
            Some(number) if number >= 1 => Some(number),
            _ => return None,
        },
        Some(_) => return None,
    };
    if active_delegation_id.is_some()
        != (active_delegate_user_id.is_some()
            && active_delegate_expires_at.is_some()
            && active_delegate_version.is_some())
    {
        return None;
    }
    if active_delegation_id.is_none()
        && (active_delegate_user_id.is_some()
            || active_delegate_name.is_some()
            || active_delegate_expires_at.is_some()
            || active_delegate_reason.is_some()
            || active_delegate_version.is_some())
    {
        return None;
    }
    Some(StaffTask {
        id: id_of(row)?,
        title: req_str(row, "title")?,
        description: match row.get("description") {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(value)) => value.clone(),
            Some(_) => return None,
        },
        creator_user_id: req_str(row, "creator_user_id")?,
        assignee_user_id: req_str(row, "assignee_user_id")?,
        state,
        project_id: opt_text_of(row, "project_id")?,
        due_at: opt_ts_of(row, "due_at")?,
        source_post_id: opt_text_of(row, "source_post_id")?,
        blocked_reason: opt_text_of(row, "blocked_reason")?,
        revision,
        version,
        start_approvers: staff_approvers_of(row, "start_approvers_json")?,
        completion_approvers: staff_approvers_of(row, "completion_approvers_json")?,
        completion_note: match row.get("completion_note") {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(value)) if value.chars().count() <= 10_000 => value.clone(),
            Some(_) => return None,
        },
        active_delegation_id,
        active_delegate_user_id,
        active_delegate_name,
        active_delegate_expires_at,
        active_delegate_reason,
        active_delegate_version,
        created_at,
        updated_at,
    })
}

fn staff_opt_bounded_of(row: &Value, key: &str, max: usize) -> Option<Option<String>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(value)) if value.trim().is_empty() => Some(None),
        Some(Value::String(value)) if bounded_text(value, max) => Some(Some(value.clone())),
        Some(_) => None,
    }
}

fn staff_display_of(row: &Value, key: &str, max: usize) -> Option<Option<String>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(value)) => {
            let text: String = value
                .chars()
                .take(max)
                .map(|ch| if ch.is_control() { ' ' } else { ch })
                .collect();
            let text = text.trim().to_owned();
            if text.is_empty() {
                Some(None)
            } else {
                Some(Some(text))
            }
        }
        Some(_) => None,
    }
}

fn staff_approval_step_of(row: &Value) -> Option<StaffApprovalStep> {
    let id = id_of(row)?;
    if id.chars().count() > 180 || id.chars().any(char::is_control) {
        return None;
    }
    let ordinal = req_int(row, "ordinal")?;
    if ordinal < 0 {
        return None;
    }
    let approver_user_id = req_str(row, "approverUserId")?;
    if approver_user_id.is_empty()
        || approver_user_id.chars().count() > 180
        || approver_user_id.chars().any(char::is_control)
    {
        return None;
    }
    let authority = req_str(row, "authority")?;
    if !bounded_text(&authority, 180) {
        return None;
    }
    let state = req_str(row, "state")?;
    if !bounded_text(&state, 80) {
        return None;
    }
    let route_snapshot_json = match row.get("routeSnapshotJson") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if value.chars().count() <= 4096 => Some(value.clone()),
        Some(_) => None,
    };
    let decided_at = match row.get("decidedAt") {
        None | Some(Value::Null) => None,
        Some(Value::Number(value)) => Some(value.as_i64()?),
        Some(_) => return None,
    };
    if decided_at.is_some_and(|value| value < 0) {
        return None;
    }
    let (
        decision_action,
        decision_actor_user_id,
        decision_actor_name,
        decision_reason,
        decision_created_at,
    ) = match row.get("decision") {
            None | Some(Value::Null) => (None, None, None, None, None),
            Some(decision) => {
                let action = req_str(decision, "action")?;
                if !bounded_text(&action, 80) {
                    return None;
                }
                let actor_user_id = req_str(decision, "actorUserId")?;
                if actor_user_id.is_empty()
                    || actor_user_id.chars().count() > 180
                    || actor_user_id.chars().any(char::is_control)
                {
                    return None;
                }
                let created_at = req_int(decision, "createdAt")?;
                if created_at < 0 {
                    return None;
                }
                (
                    Some(action),
                    Some(actor_user_id),
                    staff_display_of(decision, "actorName", 500)?,
                    staff_display_of(decision, "reason", 500)?,
                    Some(created_at),
                )
            }
        };
    if (decided_at.is_some() || decision_created_at.is_some())
        && decided_at != decision_created_at
    {
        return None;
    }
    Some(StaffApprovalStep {
        id,
        ordinal,
        approver_user_id,
        approver_name: staff_display_of(row, "approverName", 500)?,
        authority,
        state,
        required_role: staff_opt_bounded_of(row, "requiredRole", 180)?,
        stage: staff_opt_bounded_of(row, "stage", 180)?,
        route_snapshot_json,
        decided_at,
        decision_action,
        decision_actor_user_id,
        decision_actor_name,
        decision_reason,
        decision_created_at,
    })
}

fn staff_approval_steps_of(approval: &Value) -> Option<Vec<StaffApprovalStep>> {
    let raw = approval.get("steps")?.as_array()?;
    if raw.len() > 100 {
        return None;
    }
    let mut steps: Vec<StaffApprovalStep> = Vec::new();
    for row in raw {
        let step = staff_approval_step_of(row)?;
        if steps.last().is_some_and(|seen: &StaffApprovalStep| seen.ordinal >= step.ordinal) {
            return None;
        }
        steps.push(step);
    }
    Some(steps)
}

fn staff_task_flow_step_of(row: &Value) -> Option<StaffTaskFlowStep> {
    let key = req_str(row, "key")?;
    if !bounded_text(&key, 180) {
        return None;
    }
    let action = req_str(row, "action")?;
    if !bounded_text(&action, 300) {
        return None;
    }
    let role = req_str(row, "role")?;
    if !bounded_text(&role, 180) {
        return None;
    }
    let team_name = req_str(row, "teamName")?;
    if team_name.chars().count() > 180 || team_name.chars().any(char::is_control) {
        return None;
    }
    let status = req_str(row, "status")?;
    if !matches!(status.as_str(), "current" | "upcoming" | "recorded") {
        return None;
    }
    let (primary_user_id, primary_name) = match row.get("primary") {
        None | Some(Value::Null) => (None, None),
        Some(primary) => {
            let user_id = req_str(primary, "userId")?;
            if user_id.is_empty()
                || user_id.chars().count() > 180
                || user_id.chars().any(char::is_control)
            {
                return None;
            }
            let name = staff_opt_bounded_of(primary, "name", 500)?;
            (Some(user_id), name.filter(|value| !value.is_empty()))
        }
    };
    Some(StaffTaskFlowStep {
        key,
        action,
        role,
        team_name,
        primary_user_id,
        primary_name,
        status,
        blocker: staff_opt_bounded_of(row, "blocker", 500)?,
    })
}

fn staff_task_flow_history_of(row: &Value) -> Option<StaffTaskFlowHistory> {
    let action = req_str(row, "action")?;
    if !bounded_text(&action, 180) {
        return None;
    }
    let at = match row.get("at") {
        None | Some(Value::Null) => None,
        Some(Value::Number(value)) => Some(value.as_i64()?),
        Some(_) => return None,
    };
    if at.is_some_and(|value| value < 0) {
        return None;
    }
    Some(StaffTaskFlowHistory {
        action,
        actor_name: staff_display_of(row, "actorName", 500)?,
        at,
        reason: staff_display_of(row, "reason", 500)?,
        step: staff_opt_bounded_of(row, "step", 180)?,
    })
}

fn staff_task_flow_of(data: &Value, want_id: &str) -> Option<StaffTaskFlow> {
    if data.get("kind")?.as_str()? != "staff_task" || data.get("recordId")?.as_str()? != want_id {
        return None;
    }
    let record_version = req_int(data, "recordVersion")?;
    if !(0..=STAFF_MAX_VERSION).contains(&record_version) {
        return None;
    }
    let state = req_str(data, "state")?;
    if !bounded_text(&state, 80) {
        return None;
    }
    let current = match data.get("current") {
        None | Some(Value::Null) => None,
        Some(row) => Some(staff_task_flow_step_of(row)?),
    };
    if current.as_ref().is_some_and(|step| step.status != "current") {
        return None;
    }
    let next = match data.get("next") {
        None | Some(Value::Null) => None,
        Some(row) => Some(staff_task_flow_step_of(row)?),
    };
    if next.as_ref().is_some_and(|step| step.status == "current") {
        return None;
    }
    let raw_history = data.get("history")?.as_array()?;
    if raw_history.len() > 100 {
        return None;
    }
    let mut history: Vec<StaffTaskFlowHistory> = Vec::new();
    for row in raw_history {
        history.push(staff_task_flow_history_of(row)?);
    }
    Some(StaffTaskFlow {
        record_id: want_id.to_owned(),
        record_version,
        state,
        can_act: req_bool(data, "canAct")?,
        can_manage: req_bool(data, "canManage")?,
        blocker: staff_opt_bounded_of(data, "blocker", 500)?,
        current,
        next,
        history,
    })
}

fn staff_delegation_history_of(row: &Value) -> Option<StaffTaskDelegationHistory> {
    let id = req_str(row, "id")?;
    if !bounded_text(&id, 180) {
        return None;
    }
    let starts_at = req_int(row, "starts_at")?;
    let expires_at = req_int(row, "expires_at")?;
    if starts_at < 0 || expires_at < starts_at {
        return None;
    }
    let status = req_str(row, "status")?;
    if !bounded_text(&status, 80) {
        return None;
    }
    let revoked_at = match row.get("revoked_at") {
        None | Some(Value::Null) => None,
        Some(Value::Number(value)) => Some(value.as_i64()?),
        Some(_) => return None,
    };
    if revoked_at.is_some_and(|value| value < 0) {
        return None;
    }
    Some(StaffTaskDelegationHistory {
        id,
        delegate_name: staff_display_of(row, "delegate_name", 500)?,
        delegator_name: staff_display_of(row, "delegator_name", 500)?,
        starts_at,
        expires_at,
        reason: staff_opt_bounded_of(row, "reason", 2_000)?,
        status,
        revoked_by_name: staff_display_of(row, "revoked_by_name", 500)?,
        revoked_at,
        revoke_reason: staff_opt_bounded_of(row, "revoke_reason", 2_000)?,
    })
}

fn staff_task_attachment_of(row: &Value) -> Option<StaffTaskAttachment> {
    let id = id_of(row)?;
    if id.chars().count() > 180 || id.chars().any(char::is_control) {
        return None;
    }
    let original_name = req_str(row, "original_name")?;
    if !bounded_text(&original_name, 255) {
        return None;
    }
    let media_type = req_str(row, "media_type")?;
    if !bounded_text(&media_type, 180) {
        return None;
    }
    let bytes = req_int(row, "bytes")?;
    if bytes < 0 {
        return None;
    }
    Some(StaffTaskAttachment {
        id,
        original_name,
        bytes,
        media_type,
    })
}

fn staff_task_attachments_of(data: &Value) -> Option<Vec<StaffTaskAttachment>> {
    let raw = data.get("attachments")?.as_array()?;
    if raw.len() > 500 {
        return None;
    }
    let mut attachments: Vec<StaffTaskAttachment> = Vec::new();
    for row in raw {
        attachments.push(staff_task_attachment_of(row)?);
    }
    Some(attachments)
}

fn staff_task_timeline_entry_of(row: &Value) -> Option<StaffTaskTimelineEntry> {
    let actor_user_id = req_str(row, "actor_user_id")?;
    if actor_user_id.is_empty()
        || actor_user_id.chars().count() > 180
        || actor_user_id.chars().any(char::is_control)
    {
        return None;
    }
    let state = req_str(row, "state")?;
    if !staff_state_ok(&state) {
        return None;
    }
    let action = req_str(row, "action")?;
    if !bounded_text(&action, 80) {
        return None;
    }
    let version = req_int(row, "version")?;
    let created_at = req_int(row, "created_at")?;
    if !(0..=STAFF_MAX_VERSION).contains(&version) || created_at < 0 {
        return None;
    }
    Some(StaffTaskTimelineEntry {
        action,
        actor_user_id: actor_user_id.clone(),
        actor_name: staff_display_of(row, "actor_name", 500)?
            .unwrap_or_else(|| actor_user_id.clone()),
        state,
        version,
        note: match row.get("note") {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(value)) if value.chars().count() <= 10_000 => value.clone(),
            Some(_) => return None,
        },
        created_at,
    })
}

fn staff_task_timeline_of(data: &Value) -> Option<Vec<StaffTaskTimelineEntry>> {
    match data.get("timeline") {
        None | Some(Value::Null) => Some(Vec::new()),
        Some(raw) => {
            let raw = raw.as_array()?;
            if raw.len() > 100 {
                return None;
            }
            let mut timeline: Vec<StaffTaskTimelineEntry> = Vec::new();
            for row in raw {
                timeline.push(staff_task_timeline_entry_of(row)?);
            }
            Some(timeline)
        }
    }
}

fn staff_detail_of(data: &Value, want_id: &str) -> Option<StaffTaskDetail> {
    let task = staff_task_of(data.get("task")?)?;
    if task.id != want_id {
        return None;
    }
    let raw_actions = data.get("permitted_actions")?.as_array()?;
    if raw_actions.len() > 16 {
        return None;
    }
    let mut permitted_actions: Vec<String> = Vec::new();
    for raw in raw_actions {
        let action = raw.as_str()?;
        if !matches!(
            action,
            "complete"
                | "edit"
                | "submit"
                | "revise"
                | "cancel"
                | "delegate"
                | "start"
                | "save-progress"
                | "approve"
                | "reject"
        ) || permitted_actions.iter().any(|seen| seen == action)
        {
            return None;
        }
        permitted_actions.push(action.to_owned());
    }
    let approval = data.get("approval")?;
    let can_decide = approval.get("can_decide")?.as_bool()?;
    let approval_state = req_str(approval, "state")?;
    if !bounded_text(&approval_state, 80) {
        return None;
    }
    let approval_phase = staff_opt_bounded_of(approval, "phase", 180)?;
    let approval_blocked_reason = staff_opt_bounded_of(approval, "blocked_reason", 500)?;
    let approval_steps = staff_approval_steps_of(approval)?;
    let (
        delegation_id,
        delegate_user_id,
        delegate_name,
        delegate_expires_at,
        delegate_reason,
        delegate_version,
    ) = match data.get("delegation") {
        None | Some(Value::Null) => (None, None, None, None, None, None),
        Some(row) => {
            let expires_at = req_int(row, "expires_at")?;
            let version = req_int(row, "version")?;
            if expires_at < 0 || version < 1 {
                return None;
            }
            (
                Some(req_str(row, "id")?),
                Some(req_str(row, "delegate_user_id")?),
                staff_display_of(row, "delegate_name", 500)?,
                Some(expires_at),
                staff_opt_bounded_of(row, "reason", 2_000)?,
                Some(version),
            )
        }
    };
    let raw_delegation_history = data.get("delegation_history")?.as_array()?;
    if raw_delegation_history.len() > 100 {
        return None;
    }
    let mut delegation_history: Vec<StaffTaskDelegationHistory> = Vec::new();
    for row in raw_delegation_history {
        delegation_history.push(staff_delegation_history_of(row)?);
    }
    let attachments = staff_task_attachments_of(data)?;
    let timeline = staff_task_timeline_of(data)?;
    Some(StaffTaskDetail {
        task,
        permitted_actions,
        blocked_reason: opt_text_of(data, "blocked_reason")?,
        can_decide,
        delegation_id,
        delegate_user_id,
        delegate_name,
        delegate_expires_at,
        delegate_reason,
        delegate_version,
        delegation_history,
        approval_state,
        approval_phase,
        approval_blocked_reason,
        approval_steps,
        attachments,
        timeline,
    })
}

fn task_evidence_link_of(row: &Value) -> Option<TaskEvidenceLink> {
    let created_at = req_int(row, "createdAt")?;
    let expires_at = req_int(row, "expiresAt")?;
    if created_at < 0 || expires_at < 0 {
        return None;
    }
    let nonempty = |key: &str| -> Option<String> {
        req_str(row, key).filter(|value| !value.is_empty() && value.chars().count() <= 180)
    };
    let present = |key: &str| -> Option<Option<String>> {
        match row.get(key) {
            None | Some(Value::Null) => Some(None),
            Some(Value::String(value)) if !value.is_empty() => Some(Some(value.clone())),
            Some(_) => None,
        }
    };
    let number = |key: &str| -> Option<Option<i64>> {
        match row.get(key) {
            None | Some(Value::Null) => Some(None),
            Some(Value::Number(value)) => value.as_i64().map(Some),
            Some(_) => None,
        }
    };
    Some(TaskEvidenceLink {
        id: nonempty("id")?,
        source_id: present("sourceId")?,
        filename: req_str(row, "filename")?,
        media_type: req_str(row, "mediaType")?,
        bytes: number("bytes")?,
        source_state: present("sourceState")?,
        link_state: nonempty("linkState")?,
        caption: present("caption")?,
        preview_available: req_bool(row, "previewAvailable")?,
        created_at,
        expires_at,
        bound_at: number("boundAt")?,
    })
}

fn task_evidence_set_of(row: &Value) -> Option<TaskEvidenceSet> {
    let state = req_str(row, "state")?;
    if !matches!(state.as_str(), "draft" | "bound") {
        return None;
    }
    let expected = req_int(row, "expectedTargetVersion")?;
    let policy = req_int(row, "policyVersion")?;
    let required = req_int(row, "requiredCount")?;
    let max_files = req_int(row, "maxFiles")?;
    let created_at = req_int(row, "createdAt")?;
    let updated_at = req_int(row, "updatedAt")?;
    if expected < 1
        || policy < 1
        || required < 0
        || max_files < 1
        || created_at < 0
        || updated_at < 0
    {
        return None;
    }
    let links = row
        .get("links")?
        .as_array()?
        .iter()
        .map(task_evidence_link_of)
        .collect::<Option<Vec<TaskEvidenceLink>>>()?;
    let mut seen = std::collections::BTreeSet::new();
    if links.iter().any(|link| !seen.insert(link.id.clone())) {
        return None;
    }
    let nonempty = |key: &str| -> Option<String> {
        req_str(row, key).filter(|value| !value.is_empty() && value.chars().count() <= 180)
    };
    let component_ref = match row.get("componentRef") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        Some(_) => return None,
    };
    Some(TaskEvidenceSet {
        id: nonempty("id")?,
        target_type: nonempty("targetType")?,
        target_id: nonempty("targetId")?,
        component_kind: nonempty("componentKind")?,
        component_ref,
        purpose_key: nonempty("purposeKey")?,
        expected_target_version: expected,
        policy_version: policy,
        classification: req_str(row, "classification")?,
        required_count: required,
        max_files,
        state,
        created_at,
        updated_at,
        links,
    })
}

fn task_evidence_scope_ok(set: &TaskEvidenceSet, task_id: &str, version: i64) -> bool {
    set.target_type == "staff_task"
        && set.target_id == task_id
        && set.component_kind == "action"
        && set.purpose_key == "task_evidence"
        && set.expected_target_version == version
}

fn task_evidence_page_of(
    data: &Value,
    task_id: &str,
    version: i64,
) -> Option<Vec<TaskEvidenceSet>> {
    let rows = data.as_array()?;
    let mut items = Vec::with_capacity(rows.len());
    let mut seen = std::collections::BTreeSet::new();
    for row in rows {
        let set = task_evidence_set_of(row)?;
        if !task_evidence_scope_ok(&set, task_id, version) || !seen.insert(set.id.clone()) {
            return None;
        }
        items.push(set);
    }
    Some(items)
}

fn task_evidence_reserve_of(data: &Value, slug: &str, base: &str) -> Option<TaskEvidenceReserve> {
    let upload_id = req_str(data, "uploadIntentId")?;
    let link_id = req_str(data, "attachmentLinkId")?;
    let upload_url = req_str(data, "uploadUrl")?;
    let expires_at = req_int(data, "expiresAt")?;
    if upload_id.is_empty()
        || upload_id.chars().count() > 180
        || link_id.is_empty()
        || link_id.chars().count() > 180
    {
        return None;
    }
    let path = format!(
        "/api/v1/holdings/{}/uploads/{}/content",
        escape(slug),
        escape(&upload_id)
    );
    let url_ok = upload_url == path || upload_url == format!("{base}{path}");
    if expires_at < 1 || !url_ok {
        return None;
    }
    Some(TaskEvidenceReserve {
        upload_id,
        link_id,
        upload_url,
        expires_at,
    })
}

fn task_evidence_receipt_of(
    data: &Value,
    input: &TaskEvidenceUpload,
) -> Option<TaskEvidenceReceipt> {
    let upload_id = req_str(data, "uploadIntentId")?;
    let link_id = req_str(data, "attachmentLinkId")?;
    let source_id = req_str(data, "sourceId")?;
    let state = req_str(data, "state")?;
    let status = req_str(data, "status")?;
    if upload_id != input.upload_id
        || link_id != input.link_id
        || source_id.is_empty()
        || source_id.chars().count() > 180
        || source_id.chars().any(char::is_control)
        || state.is_empty()
        || state.chars().count() > 80
        || status != "scan_pending"
    {
        return None;
    }
    if let Some(set_id) = data.get("attachmentSetId") {
        if set_id.as_str() != Some(input.set_id.as_str()) {
            return None;
        }
    }
    if let Some(id) = data.get("id") {
        if id.as_str() != Some(source_id.as_str()) {
            return None;
        }
    }
    if let Some(scan) = data.get("scan") {
        let attempts = scan.get("attempts")?.as_i64()?;
        if attempts < 0 {
            return None;
        }
    }
    Some(TaskEvidenceReceipt {
        upload_id,
        link_id,
        set_id: input.set_id.clone(),
        source_id,
        state,
        status,
    })
}

fn task_evidence_upload_of(input: &TaskEvidenceUpload) -> Result<(), AppsError> {
    staff_id_of(&input.set_id, "evidence set is required")?;
    staff_id_of(&input.upload_id, "upload reference is required")?;
    staff_id_of(&input.link_id, "evidence link is required")?;
    if !TASK_EVIDENCE_MEDIA_TYPES.contains(&input.media_type.as_str())
        || input.bytes.is_empty()
        || input.bytes.len() as i64 > TASK_EVIDENCE_MAX_BYTES
    {
        return Err(AppsError::Invalid(
            "Reload the evidence upload and try again.".to_owned(),
        ));
    }
    Ok(())
}

fn staff_receipt_of(
    row: &Value,
    want_id: Option<&str>,
    min_version: i64,
) -> Option<StaffReceipt> {
    let id = req_str(row, "id")?;
    let state = req_str(row, "state")?;
    let version = req_int(row, "version")?;
    if id.is_empty()
        || id.chars().count() > 180
        || !staff_state_ok(&state)
        || !(min_version..=STAFF_MAX_VERSION).contains(&version)
        || want_id.is_some_and(|want| want != id)
    {
        return None;
    }
    Some(StaffReceipt { id, state, version })
}

fn staff_save_body(input: &StaffSave) -> Result<String, AppsError> {
    let title = input.title.trim();
    if title.chars().count() < 2 || title.chars().count() > 200 {
        return Err(AppsError::Invalid("write a task title".into()));
    }
    if input.description.trim().chars().count() > 10_000 {
        return Err(AppsError::Invalid(
            "use a shorter task description".into(),
        ));
    }
    staff_user_of(&input.assignee_user_id)?;
    if let Some(project) = input.project_id.as_deref() {
        staff_id_of(project, "use a valid project reference")?;
    }
    for approvers in [&input.start_approvers, &input.completion_approvers] {
        if approvers.len() > 20 {
            return Err(AppsError::Invalid(
                "use at most twenty approvers for one task phase".into(),
            ));
        }
        for user_id in approvers {
            staff_user_of(user_id)?;
        }
    }
    staff_version_of(input.expected_version)?;
    if input.reason.trim().chars().count() > 2_000 {
        return Err(AppsError::Invalid("use a shorter reason".into()));
    }
    if let Some(due) = input.due_at.as_deref() {
        if !staff_time_ok(due) {
            return Err(AppsError::Invalid(
                "use an ISO-8601 task date with an explicit offset".into(),
            ));
        }
    }
    if input.due_at.is_none()
        && !(input.start_approvers.is_empty() && input.completion_approvers.is_empty())
    {
        return Err(AppsError::Invalid(
            "set a due date for work that requires approval".into(),
        ));
    }
    Ok(serde_json::json!({
        "title": input.title,
        "description": input.description,
        "assigneeUserId": input.assignee_user_id,
        "projectId": input.project_id,
        "startApprovers": input.start_approvers,
        "completionApprovers": input.completion_approvers,
        "dueAt": input.due_at,
        "expectedVersion": input.expected_version,
        "reason": input.reason,
    })
    .to_string())
}

fn msg_text_of(row: &Value, key: &str, max_chars: usize) -> Option<String> {
    let value = req_str(row, key)?;
    if value.chars().count() > max_chars || value.chars().any(char::is_control) {
        return None;
    }
    Some(value)
}

fn msg_members_read_of(row: &Value) -> Option<Vec<String>> {
    let rows = row.get("members")?.as_array()?;
    if rows.len() > 1000 {
        return None;
    }
    let mut seen = BTreeSet::new();
    let mut members = Vec::new();
    for item in rows {
        let member = item.as_str()?;
        if !bounded_text(member, 180) || !seen.insert(member.to_owned()) {
            return None;
        }
        members.push(member.to_owned());
    }
    Some(members)
}

fn msg_room_of(row: &Value) -> Option<MsgRoom> {
    let id = req_str(row, "id")?;
    if !bounded_text(&id, 180) {
        return None;
    }
    let owner_id = req_str(row, "ownerId")?;
    if !bounded_text(&owner_id, 180) {
        return None;
    }
    let version = req_int(row, "version")?;
    let last_seq = req_int(row, "lastSeq")?;
    let unread = req_int(row, "unread")?;
    if version < 1 || !(0..=MSG_MAX_SEQ).contains(&last_seq) || unread < 0 {
        return None;
    }
    Some(MsgRoom {
        id,
        kind: MsgRoomKind::parse(req_str(row, "kind")?.as_str())?,
        name: msg_text_of(row, "name", 500)?,
        owner_id,
        team_id: opt_text_of(row, "teamId")?,
        organization_node_id: opt_text_of(row, "organizationNodeId")?,
        private: req_bool(row, "private")?,
        version,
        last_seq,
        unread,
        preview: match row.get("preview") {
            None | Some(Value::Null) => None,
            Some(Value::String(value)) if value.chars().count() <= 500 => Some(value.clone()),
            Some(_) => return None,
        },
        members: msg_members_read_of(row)?,
        last_message_at: opt_ts_of(row, "lastMessageAt")?,
        updated_at: opt_ts_of(row, "updatedAt")?,
    })
}

fn msg_team_of(row: &Value) -> Option<MsgTeam> {
    let id = req_str(row, "id")?;
    if !bounded_text(&id, 180) {
        return None;
    }
    let owner_id = req_str(row, "ownerId")?;
    if !bounded_text(&owner_id, 180) {
        return None;
    }
    let version = req_int(row, "version")?;
    let created_at = req_int(row, "createdAt")?;
    if version < 1 || created_at < 0 {
        return None;
    }
    Some(MsgTeam {
        id,
        organization_managed: req_bool(row, "organizationManaged")?,
        name: msg_text_of(row, "name", 500)?,
        owner_id,
        version,
        members: msg_members_read_of(row)?,
        created_at,
    })
}

fn msg_channel_of(row: &Value) -> Option<MsgChannel> {
    let id = req_str(row, "id")?;
    if !bounded_text(&id, 180) {
        return None;
    }
    let team_id = req_str(row, "teamId")?;
    if !bounded_text(&team_id, 180) {
        return None;
    }
    let owner_id = req_str(row, "ownerId")?;
    if !bounded_text(&owner_id, 180) {
        return None;
    }
    let version = req_int(row, "version")?;
    let last_seq = req_int(row, "lastSeq")?;
    let created_at = req_int(row, "createdAt")?;
    if version < 1 || !(0..=MSG_MAX_SEQ).contains(&last_seq) || created_at < 0 {
        return None;
    }
    Some(MsgChannel {
        id,
        team_id,
        name: msg_text_of(row, "name", 500)?,
        owner_id,
        version,
        last_seq,
        private: req_bool(row, "private")?,
        members: msg_members_read_of(row)?,
        created_at,
    })
}

fn msg_person_of(row: &Value) -> Option<MsgPerson> {
    let id = req_str(row, "id")?;
    if !bounded_text(&id, 180) {
        return None;
    }
    let email = match row.get("email") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(value)) if value.chars().count() <= 500 => value.clone(),
        Some(_) => return None,
    };
    Some(MsgPerson {
        id,
        name: msg_text_of(row, "name", 500)?,
        email,
    })
}

fn msg_message_of(row: &Value, room_id: &str) -> Option<MsgMessage> {
    let id = req_str(row, "id")?;
    if !bounded_text(&id, 180) {
        return None;
    }
    if req_str(row, "roomId")?.as_str() != room_id {
        return None;
    }
    let sender_id = req_str(row, "senderId")?;
    if !bounded_text(&sender_id, 180) {
        return None;
    }
    let seq = req_int(row, "seq")?;
    let body = req_str(row, "body")?;
    let created_at = req_int(row, "createdAt")?;
    if !(1..=MSG_MAX_SEQ).contains(&seq) || body.encode_utf16().count() > 5000 || created_at < 0 {
        return None;
    }
    let file_count = match row.get("files") {
        None | Some(Value::Null) => 0,
        Some(Value::Array(files)) if files.len() <= 100 => files.len(),
        Some(_) => return None,
    };
    Some(MsgMessage {
        id,
        room_id: room_id.to_owned(),
        seq,
        sender_id,
        sender_name: msg_text_of(row, "senderName", 500)?,
        body,
        created_at,
        file_count,
    })
}

fn msg_room_receipt_of(
    row: &Value,
    want_id: Option<&str>,
    want_version: i64,
    want_status: &str,
    want_seq: Option<i64>,
    min_seq: i64,
) -> Option<MsgRoomReceipt> {
    if req_str(row, "resource")?.as_str() != "room" {
        return None;
    }
    let id = row.get("id")?.as_str()?;
    if !bounded_text(id, 180) {
        return None;
    }
    if let Some(want) = want_id {
        if id != want {
            return None;
        }
    }
    let version = row.get("version")?.as_i64()?;
    let status = row.get("status")?.as_str()?;
    let seq = row.get("seq")?.as_i64()?;
    if version != want_version || status != want_status {
        return None;
    }
    match want_seq {
        Some(want) if seq != want => return None,
        None if seq < min_seq || seq > MSG_MAX_SEQ => return None,
        _ => {}
    }
    Some(MsgRoomReceipt {
        id: id.to_owned(),
        version,
        status: status.to_owned(),
        seq,
    })
}

fn msg_team_receipt_of(
    row: &Value,
    want_id: Option<&str>,
    want_version: i64,
    want_status: &str,
    want_room: Option<&str>,
) -> Option<MsgTeamReceipt> {
    if req_str(row, "resource")?.as_str() != "team" {
        return None;
    }
    let id = row.get("id")?.as_str()?;
    if !bounded_text(id, 180) {
        return None;
    }
    if let Some(want) = want_id {
        if id != want {
            return None;
        }
    }
    let version = row.get("version")?.as_i64()?;
    let status = row.get("status")?.as_str()?;
    if version != want_version || status != want_status {
        return None;
    }
    let room_id = match row.get("roomId") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if bounded_text(value, 180) => Some(value.clone()),
        Some(_) => return None,
    };
    match want_room {
        Some(want) if room_id.as_deref() != Some(want) => return None,
        None if room_id.is_some() => return None,
        _ => {}
    }
    Some(MsgTeamReceipt {
        id: id.to_owned(),
        version,
        status: status.to_owned(),
        room_id,
    })
}

fn msg_name_of(value: &str, label: &str) -> Result<String, AppsError> {
    let name = value.trim();
    if name.is_empty() {
        return Err(AppsError::Invalid(format!("{label} name is required")));
    }
    if name.encode_utf16().count() > 120 {
        return Err(AppsError::Invalid(format!("{label} name is too long")));
    }
    Ok(name.to_owned())
}

fn msg_room_name_of(kind: MsgRoomKind, value: &str) -> Result<String, AppsError> {
    if kind == MsgRoomKind::Direct {
        let name = value.trim();
        if name.is_empty() {
            return Ok("Direct chat".to_owned());
        }
        if name.encode_utf16().count() > 120 {
            return Err(AppsError::Invalid("conversation name is too long".into()));
        }
        return Ok(name.to_owned());
    }
    msg_name_of(value, "conversation")
}

fn msg_members_of(members: &[String]) -> Result<Vec<String>, AppsError> {
    if members.len() > 100 {
        return Err(AppsError::Invalid("too many conversation members".into()));
    }
    let mut cleaned = Vec::new();
    for member in members {
        let member = member.trim();
        if member.is_empty() || member.encode_utf16().count() > 160 {
            return Err(AppsError::Invalid("conversation members are invalid".into()));
        }
        cleaned.push(member.to_owned());
    }
    Ok(cleaned)
}

fn msg_version_of(expected_version: i64) -> Result<i64, AppsError> {
    if expected_version < 1 || expected_version > MSG_MAX_SEQ - 1 {
        return Err(AppsError::Invalid("conversation version is required".into()));
    }
    Ok(expected_version)
}

fn msg_seq_of(seq: i64) -> Result<i64, AppsError> {
    if !(0..=MSG_MAX_SEQ).contains(&seq) {
        return Err(AppsError::Invalid("message position is invalid".into()));
    }
    Ok(seq)
}

fn msg_body_of(body: &str) -> Result<String, AppsError> {
    let body = body.trim();
    if body.is_empty() {
        return Err(AppsError::Invalid("message text is required".into()));
    }
    if body.encode_utf16().count() > 5000 {
        return Err(AppsError::Invalid("message text is too long".into()));
    }
    Ok(body.to_owned())
}

fn msg_check_id(id: &str, missing: &str, invalid: &str) -> Result<(), AppsError> {
    if id.is_empty() {
        return Err(AppsError::Invalid(missing.into()));
    }
    if !bounded_text(id, 180) {
        return Err(AppsError::Invalid(invalid.into()));
    }
    Ok(())
}

const CAL_LAYERS: [&str; 17] = [
    "support",
    "crm",
    "customer_followups",
    "stock_transit",
    "supplier_promises",
    "procurement_rfqs",
    "supplier_bills",
    "quality_holds",
    "supplier_batches",
    "refunds",
    "maintenance",
    "legal",
    "roster",
    "leave",
    "appointments",
    "announcements",
    "lifecycle",
];

const CAL_APPOINTMENT_STATUSES: [&str; 4] = ["scheduled", "cancelled", "completed", "no_show"];

fn cal_id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= 180
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-'))
}

fn cal_date_ok(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
    {
        return false;
    }
    let year: i64 = value[0..4].parse().unwrap_or(-1);
    let month: u32 = value[5..7].parse().unwrap_or(0);
    let day: u32 = value[8..10].parse().unwrap_or(0);
    if year < 0 || !(1..=12).contains(&month) {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1..=days).contains(&day)
}

fn cal_local_ok(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 16
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || !bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| matches!(index, 4 | 7 | 10 | 13) || byte.is_ascii_digit())
    {
        return false;
    }
    let hour: u32 = value[11..13].parse().unwrap_or(99);
    let minute: u32 = value[14..16].parse().unwrap_or(99);
    hour <= 23 && minute <= 59 && cal_date_ok(&value[0..10])
}

fn cal_tz_ok(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= 80
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'+' | b'/' | b':' | b'.')
        })
}

fn cal_trim(value: &str) -> &str {
    value.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

fn cal_version_of(expected_version: i64) -> Result<i64, AppsError> {
    if expected_version < 1 || expected_version > CAL_MAX_VERSION - 1 {
        return Err(AppsError::Invalid(
            "a valid calendar version is required".into(),
        ));
    }
    Ok(expected_version)
}

fn cal_ref_ok(slug: &str, id: &str) -> Result<(), AppsError> {
    if id.is_empty() {
        return Err(AppsError::Invalid("calendar event id is required".into()));
    }
    if !cal_id_ok(id) {
        return Err(AppsError::Invalid(
            "a valid calendar event is required".into(),
        ));
    }
    if slug.is_empty() {
        return Err(AppsError::Invalid("holding slug is required".into()));
    }
    Ok(())
}

fn cal_text_of(row: &Value, key: &str, max_chars: usize) -> Option<String> {
    let value = req_str(row, key)?;
    if value.chars().count() > max_chars || value.chars().any(char::is_control) {
        return None;
    }
    Some(value)
}

fn cal_opt_id(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(value)) if cal_id_ok(value) => Some(Some(value.clone())),
        Some(_) => None,
    }
}

fn cal_opt_text(row: &Value, key: &str, max_chars: usize) -> Option<Option<String>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(value))
            if value.chars().count() <= max_chars && !value.chars().any(char::is_control) =>
        {
            Some(Some(value.clone()))
        }
        Some(_) => None,
    }
}

fn cal_opt_int(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(value) => match value.as_i64() {
            Some(number) if (0..=CAL_MAX_VERSION).contains(&number) => Some(Some(number)),
            _ => None,
        },
    }
}

fn cal_opt_bool(row: &Value, key: &str) -> Option<Option<bool>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::Bool(value)) => Some(Some(*value)),
        Some(_) => None,
    }
}

fn cal_opt_date(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(value)) if cal_date_ok(value) => Some(Some(value.clone())),
        Some(_) => None,
    }
}

fn cal_strings_of(row: &Value, key: &str, max_items: usize, max_chars: usize) -> Option<Vec<String>> {
    let rows = row.get(key)?.as_array()?;
    if rows.len() > max_items {
        return None;
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in rows {
        let value = item.as_str()?;
        if value.is_empty()
            || value.chars().count() > max_chars
            || value.chars().any(char::is_control)
            || !seen.insert(value.to_owned())
        {
            return None;
        }
        out.push(value.to_owned());
    }
    Some(out)
}

fn cal_recurrence_of(row: &Value) -> Option<CalRecurrence> {
    if !row.is_object() {
        return None;
    }
    let frequency = req_str(row, "frequency")?;
    if !matches!(frequency.as_str(), "daily" | "weekly" | "monthly" | "yearly") {
        return None;
    }
    let interval_count = req_int(row, "intervalCount")?;
    if !(1..=99).contains(&interval_count) {
        return None;
    }
    let weekday_rows = row.get("weekdays")?.as_array()?;
    if weekday_rows.len() > 7 {
        return None;
    }
    let mut weekdays = Vec::new();
    for item in weekday_rows {
        let day = item.as_i64()?;
        if !(1..=7).contains(&day) {
            return None;
        }
        weekdays.push(day);
    }
    let end_kind = req_str(row, "endKind")?;
    if !matches!(end_kind.as_str(), "never" | "count" | "until") {
        return None;
    }
    let occurrence_count = cal_opt_int(row, "occurrenceCount")?;
    if let Some(count) = occurrence_count {
        if !(1..=1000).contains(&count) {
            return None;
        }
    }
    let until_date = cal_opt_date(row, "untilDate")?;
    if end_kind == "count" && occurrence_count.is_none() {
        return None;
    }
    if end_kind == "until" && until_date.is_none() {
        return None;
    }
    Some(CalRecurrence {
        frequency,
        interval_count,
        weekdays,
        end_kind,
        occurrence_count,
        until_date,
    })
}

fn cal_guest_of(row: &Value) -> Option<CalGuest> {
    if !row.is_object() {
        return None;
    }
    let name = cal_text_of(row, "name", 200)?;
    if name.is_empty() {
        return None;
    }
    let email = match row.get("email") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(value)) if value.chars().count() <= 254 && !value.chars().any(char::is_control) => {
            value.clone()
        }
        Some(_) => return None,
    };
    let phone = match row.get("phone") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(value)) if value.chars().count() <= 80 && !value.chars().any(char::is_control) => {
            value.clone()
        }
        Some(_) => return None,
    };
    Some(CalGuest { name, email, phone })
}

fn cal_attendee_of(row: &Value) -> Option<CalAttendee> {
    if !row.is_object() {
        return None;
    }
    let user_id = req_str(row, "userId")?;
    if !cal_id_ok(&user_id) {
        return None;
    }
    let name = match row.get("name") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(value)) if value.chars().count() <= 200 && !value.chars().any(char::is_control) => {
            value.clone()
        }
        Some(_) => return None,
    };
    let attendance = req_str(row, "attendance")?;
    if CalAttendance::parse(&attendance).is_none() {
        return None;
    }
    let response = req_str(row, "response")?;
    if !matches!(response.as_str(), "pending" | "accepted" | "tentative" | "declined") {
        return None;
    }
    Some(CalAttendee {
        user_id,
        name,
        attendance,
        response,
    })
}

fn cal_details_of(row: &Value) -> Option<Option<CalDetails>> {
    let value = match row.get("details") {
        None | Some(Value::Null) => return Some(None),
        Some(value) => value,
    };
    if !value.is_object() {
        return None;
    }
    let guest_rows = match value.get("guests") {
        None | Some(Value::Null) => Vec::new(),
        Some(rows) => rows.as_array()?.clone(),
    };
    if guest_rows.len() > 30 {
        return None;
    }
    let mut guests = Vec::new();
    for item in &guest_rows {
        guests.push(cal_guest_of(item)?);
    }
    let attendee_rows = match value.get("attendees") {
        None | Some(Value::Null) => Vec::new(),
        Some(rows) => rows.as_array()?.clone(),
    };
    if attendee_rows.len() > 100 {
        return None;
    }
    let mut attendees = Vec::new();
    for item in &attendee_rows {
        attendees.push(cal_attendee_of(item)?);
    }
    Some(Some(CalDetails {
        location: cal_opt_text(value, "location", 300)?,
        meeting_url: cal_opt_text(value, "meetingUrl", 1000)?,
        guests,
        private: cal_opt_bool(value, "private")?,
        organizer_person_id: cal_opt_id(value, "organizerPersonId")?,
        attendees,
        case_id: cal_opt_text(value, "caseId", 180)?,
        responsibility: cal_opt_text(value, "responsibility", 300)?,
        assignee_id: cal_opt_id(value, "assigneeId")?,
        privileged: cal_opt_bool(value, "privileged")?,
        requires_reason: cal_opt_bool(value, "requiresReason")?,
        published: cal_opt_bool(value, "published")?,
    }))
}

fn cal_bounded_id(row: &Value, key: &str) -> Option<String> {
    let value = req_str(row, key)?;
    if value.is_empty() || value.chars().count() > 180 || value.chars().any(char::is_control) {
        return None;
    }
    Some(value)
}

fn cal_event_of(row: &Value, want_kind: &str, want_source: &str) -> Option<CalEvent> {
    if !row.is_object() {
        return None;
    }
    let id = cal_bounded_id(row, "id")?;
    let source = req_str(row, "source")?;
    if source != want_source || !CAL_LAYERS.contains(&source.as_str()) {
        return None;
    }
    let source_id = cal_bounded_id(row, "sourceId")?;
    let kind = req_str(row, "kind")?;
    if kind != want_kind {
        return None;
    }
    let title = cal_text_of(row, "title", 500)?;
    let version = req_int(row, "version")?;
    let redacted = cal_opt_bool(row, "redacted")?.unwrap_or(false);
    let permitted_actions = cal_strings_of(row, "permittedActions", 20, 80)?;
    if version < 0
        || version > CAL_MAX_VERSION
        || (version == 0 && (!redacted || !permitted_actions.is_empty()))
    {
        return None;
    }
    let status = cal_text_of(row, "status", 80)?;
    if status.is_empty() {
        return None;
    }
    let timezone = cal_text_of(row, "timezone", 80)?;
    if timezone.is_empty() {
        return None;
    }
    let participant_rows = row.get("participants")?.as_array()?;
    if participant_rows.len() > 100 {
        return None;
    }
    let mut participants = Vec::new();
    for item in participant_rows {
        if !item.is_object() {
            return None;
        }
        participants.push(CalParticipant {
            id: cal_bounded_id(item, "id")?,
            name: cal_text_of(item, "name", 200)?,
        });
    }
    let history_rows = row.get("history")?.as_array()?;
    if history_rows.len() > 100 {
        return None;
    }
    let mut history = Vec::new();
    for item in history_rows {
        if !item.is_object() {
            return None;
        }
        let at = req_int(item, "at")?;
        if !(0..=CAL_MAX_VERSION).contains(&at) {
            return None;
        }
        history.push(CalHistory {
            action: cal_text_of(item, "action", 80)?,
            actor: cal_text_of(item, "actor", 180)?,
            at,
        });
    }
    let warning_rows = row.get("warnings")?.as_array()?;
    if warning_rows.len() > 20 {
        return None;
    }
    let mut warnings = Vec::new();
    for item in warning_rows {
        let value = item.as_str()?;
        if value.chars().count() > 500 || value.chars().any(char::is_control) {
            return None;
        }
        warnings.push(value.to_owned());
    }
    let my_response = match row.get("myResponse") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if matches!(value.as_str(), "pending" | "accepted" | "tentative" | "declined") => {
            Some(value.clone())
        }
        Some(_) => return None,
    };
    let recurrence = match row.get("recurrence") {
        None | Some(Value::Null) => None,
        Some(value) => Some(cal_recurrence_of(value)?),
    };
    Some(CalEvent {
        id,
        source,
        source_id,
        kind,
        title,
        description: cal_opt_text(row, "description", 3000)?,
        all_day: req_bool(row, "allDay")?,
        start_date: cal_opt_date(row, "startDate")?,
        end_date: cal_opt_date(row, "endDate")?,
        starts_at: cal_opt_int(row, "startsAt")?,
        ends_at: cal_opt_int(row, "endsAt")?,
        timezone,
        department_id: cal_opt_text(row, "departmentId", 180)?,
        branch_id: cal_opt_text(row, "branchId", 180)?,
        participants,
        owner: cal_opt_text(row, "owner", 180)?,
        status,
        version,
        permitted_actions,
        href: cal_opt_text(row, "href", 500)?,
        warnings,
        history,
        redacted,
        occurrence_id: cal_opt_text(row, "occurrenceId", 180)?,
        series_id: cal_opt_text(row, "seriesId", 180)?,
        my_response,
        recurrence,
        capacity: cal_opt_int(row, "capacity")?,
        assigned: cal_opt_int(row, "assigned")?,
        details: cal_details_of(row)?,
    })
}

fn cal_sources_of(data: &Value) -> Result<Vec<CalSource>, AppsError> {
    let rows = data
        .get("sources")
        .and_then(Value::as_array)
        .ok_or_else(|| AppsError::Unavailable("missing calendar sources".into()))?;
    if rows.len() > 17 {
        return Err(AppsError::Unavailable("malformed calendar sources".into()));
    }
    let mut seen = BTreeSet::new();
    let mut sources = Vec::new();
    for row in rows {
        if !row.is_object() {
            return Err(AppsError::Unavailable("malformed calendar source".into()));
        }
        let source = req_str(row, "source")
            .filter(|value| CAL_LAYERS.contains(&value.as_str()))
            .ok_or_else(|| AppsError::Unavailable("malformed calendar source".into()))?;
        let status = req_str(row, "status")
            .filter(|value| matches!(value.as_str(), "ready" | "error"))
            .ok_or_else(|| AppsError::Unavailable("malformed calendar source".into()))?;
        let message = cal_opt_text(row, "message", 500)
            .ok_or_else(|| AppsError::Unavailable("malformed calendar source".into()))?;
        if !seen.insert(source.clone()) {
            return Err(AppsError::Unavailable("malformed calendar source".into()));
        }
        sources.push(CalSource {
            source,
            status,
            message,
        });
    }
    Ok(sources)
}

fn cal_page_of(data: &Value, want_kind: &str, want_source: &str) -> Result<CalPage, AppsError> {
    let malformed = || AppsError::Unavailable("malformed calendar page".into());
    if !data.get("query").is_some_and(Value::is_object) {
        return Err(malformed());
    }
    let from = req_str(data, "from").filter(|value| cal_date_ok(value)).ok_or_else(malformed)?;
    let to = req_str(data, "to").filter(|value| cal_date_ok(value)).ok_or_else(malformed)?;
    let rows = data
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| AppsError::Unavailable("missing calendar items".into()))?;
    if rows.len() > 200 {
        return Err(malformed());
    }
    let mut seen = BTreeSet::new();
    let mut items = Vec::new();
    for row in rows {
        let item = cal_event_of(row, want_kind, want_source)
            .ok_or_else(|| AppsError::Unavailable("malformed calendar row".into()))?;
        if !seen.insert((item.id.clone(), item.occurrence_id.clone())) {
            return Err(AppsError::Unavailable("malformed calendar row".into()));
        }
        items.push(item);
    }
    let next_cursor = match data.get("nextCursor") {
        None | Some(Value::Null) => None,
        Some(value) => match value.as_i64() {
            Some(number) if (0..=10_000).contains(&number) => Some(number),
            _ => return Err(malformed()),
        },
    };
    let coverage = data.get("coverage").ok_or_else(malformed)?;
    if !coverage.is_object() {
        return Err(malformed());
    }
    for key in ["shifts", "assigned", "open", "warnings"] {
        let count = req_int(coverage, key).ok_or_else(malformed)?;
        if count < 0 {
            return Err(malformed());
        }
    }
    let partial = req_bool(coverage, "partial").ok_or_else(malformed)?;
    let sources = cal_sources_of(data)?;
    Ok(CalPage {
        from,
        to,
        items,
        next_cursor,
        sources,
        partial,
        can_schedule: req_bool(data, "canSchedule").ok_or_else(malformed)?,
        can_announce: req_bool(data, "canAnnounce").ok_or_else(malformed)?,
        team_default: req_bool(data, "teamDefault").ok_or_else(malformed)?,
        self_person_id: cal_opt_text(data, "selfPersonId", 180).ok_or_else(malformed)?,
    })
}

fn cal_query_suffix(path: &str, query: &CalQuery) -> Result<String, AppsError> {
    if let Some(date) = &query.date {
        if !cal_date_ok(date) {
            return Err(AppsError::Invalid("choose a valid calendar date".into()));
        }
    }
    if let Some(person) = &query.person {
        if !cal_id_ok(person) {
            return Err(AppsError::Invalid("choose a valid calendar person".into()));
        }
    }
    if let Some(node) = &query.node {
        if !cal_id_ok(node) {
            return Err(AppsError::Invalid("choose a valid calendar unit".into()));
        }
    }
    let search = cal_trim(&query.search);
    if search.encode_utf16().count() > 100 || search.chars().any(char::is_control) {
        return Err(AppsError::Invalid("calendar search is invalid".into()));
    }
    if !cal_tz_ok(&query.timezone) {
        return Err(AppsError::Invalid("choose an IANA timezone".into()));
    }
    if !(0..=10_000).contains(&query.cursor) {
        return Err(AppsError::Invalid("choose a valid calendar cursor".into()));
    }
    if !(1..=200).contains(&query.limit) {
        return Err(AppsError::Invalid("choose a valid calendar limit".into()));
    }
    let mut params: Vec<String> = Vec::new();
    if let Some(date) = &query.date {
        params.push(format!("date={}", escape(date)));
    }
    params.push(format!("view={}", query.view.as_str()));
    if let Some(mode) = query.mode {
        params.push(format!("mode={}", mode.as_str()));
    }
    if let Some(preset) = query.preset {
        params.push(format!("preset={}", preset.as_str()));
    }
    if let Some(person) = &query.person {
        params.push(format!("person={}", escape(person)));
    }
    if let Some(node) = &query.node {
        params.push(format!("node={}", escape(node)));
    }
    if !search.is_empty() {
        params.push(format!("search={}", escape(search)));
    }
    params.push(format!("timezone={}", escape(&query.timezone)));
    if query.cursor != 0 {
        params.push(format!("cursor={}", query.cursor));
    }
    params.push(format!("limit={}", query.limit));
    Ok(format!("{path}?{}", params.join("&")))
}

fn cal_announcement_draft(
    audience_id: &str,
    title: &str,
    content: &str,
    start_date: &str,
    end_date: &str,
) -> Result<(String, String, String, String, String), AppsError> {
    if !cal_id_ok(audience_id) {
        return Err(AppsError::Invalid(
            "a valid announcement audience is required".into(),
        ));
    }
    let title = cal_trim(title);
    if title.is_empty() {
        return Err(AppsError::Invalid("announcement title is required".into()));
    }
    if title.encode_utf16().count() > 160 {
        return Err(AppsError::Invalid("announcement title is too long".into()));
    }
    let content = cal_trim(content);
    if content.is_empty() {
        return Err(AppsError::Invalid("announcement content is required".into()));
    }
    if content.encode_utf16().count() > 5000 {
        return Err(AppsError::Invalid("announcement content is too long".into()));
    }
    if !cal_date_ok(start_date) || !cal_date_ok(end_date) {
        return Err(AppsError::Invalid("choose valid announcement dates".into()));
    }
    if end_date < start_date {
        return Err(AppsError::Invalid(
            "the announcement end date must follow the start date".into(),
        ));
    }
    Ok((
        audience_id.to_owned(),
        title.to_owned(),
        content.to_owned(),
        start_date.to_owned(),
        end_date.to_owned(),
    ))
}

fn cal_receipt_of(
    row: &Value,
    want_id: Option<&str>,
    want_version: i64,
    allowed_statuses: &[&str],
) -> Option<CalReceipt> {
    let id = row.get("id")?.as_str()?;
    if id.is_empty() || id.chars().count() > 180 || id.chars().any(char::is_control) {
        return None;
    }
    if let Some(want) = want_id {
        if id != want {
            return None;
        }
    }
    let version = row.get("version")?.as_i64()?;
    let status = row.get("status")?.as_str()?;
    if version != want_version || !allowed_statuses.contains(&status) {
        return None;
    }
    let rows = row.get("warnings")?.as_array()?;
    if rows.len() > 2 {
        return None;
    }
    let mut warnings = Vec::new();
    for item in rows {
        let value = item.as_str()?;
        if value.chars().count() > 120 || value.chars().any(char::is_control) {
            return None;
        }
        warnings.push(value.to_owned());
    }
    Some(CalReceipt {
        id: id.to_owned(),
        version,
        status: status.to_owned(),
        warnings,
    })
}

fn cal_appointment_body(
    draft: &CalAppointmentDraft,
    id: Option<&str>,
    expected_version: Option<i64>,
) -> Result<String, AppsError> {
    let invalid = |message: &str| AppsError::Invalid(message.to_owned());
    let title = cal_trim(&draft.title);
    if title.is_empty() {
        return Err(invalid("appointment title is required"));
    }
    if title.encode_utf16().count() > 160 {
        return Err(invalid("appointment title is too long"));
    }
    let description = cal_trim(&draft.description);
    if description.encode_utf16().count() > 3000 {
        return Err(invalid("appointment description is too long"));
    }
    let location = cal_trim(&draft.location);
    if location.encode_utf16().count() > 300 {
        return Err(invalid("appointment location is too long"));
    }
    let meeting_url = draft.meeting_url.as_str();
    if meeting_url.encode_utf16().count() > 1000 {
        return Err(invalid("appointment meeting link is too long"));
    }
    if !meeting_url.is_empty() {
        let rest = meeting_url
            .strip_prefix("https://")
            .or_else(|| meeting_url.strip_prefix("http://"));
        let valid = rest.is_some_and(|host| {
            !host.is_empty()
                && !meeting_url.bytes().any(|byte| byte <= b' ' || byte == 0x7f)
                && !host.starts_with('/')
        });
        if !valid {
            return Err(invalid("appointment meeting link must use HTTP or HTTPS"));
        }
    }
    if !draft.timezone.is_empty() && !cal_tz_ok(&draft.timezone) {
        return Err(invalid("choose an IANA timezone"));
    }
    if let Some(organizer) = &draft.organizer_person_id {
        if !cal_id_ok(organizer) {
            return Err(invalid("a valid organizer is required"));
        }
    }
    if draft.participant_ids.len() > 100 {
        return Err(invalid("keep participants under 100 people"));
    }
    let mut seen = BTreeSet::new();
    let mut participants: Vec<Value> = Vec::new();
    for person in &draft.participant_ids {
        if !cal_id_ok(person) {
            return Err(invalid("a valid participant is required"));
        }
        if seen.insert(person.clone()) {
            participants.push(Value::String(person.clone()));
        }
    }
    let attendees = match &draft.attendees {
        None => None,
        Some(rows) => {
            if rows.len() > 100 {
                return Err(invalid("keep attendees under 100 people"));
            }
            let mut out = Vec::new();
            for attendee in rows {
                if !cal_id_ok(&attendee.user_id) || attendee.attendance == CalAttendance::Organizer {
                    return Err(invalid("a valid attendee is required"));
                }
                out.push(serde_json::json!({
                    "userId": attendee.user_id,
                    "attendance": attendee.attendance.as_str(),
                }));
            }
            Some(Value::Array(out))
        }
    };
    if draft.guests.len() > 30 {
        return Err(invalid("keep guests under 30"));
    }
    let mut guests = Vec::new();
    for guest in &draft.guests {
        let name = cal_trim(&guest.name);
        if name.is_empty() || name.encode_utf16().count() > 120 {
            return Err(invalid("a valid guest name is required"));
        }
        let email = guest.email.as_str();
        let email_ok = email.is_empty()
            || (!email.bytes().any(|byte| byte <= b' ' || byte == 0x7f)
                && email.bytes().filter(|byte| *byte == b'@').count() == 1
                && email
                    .split_once('@')
                    .is_some_and(|(local, domain)| !local.is_empty() && !domain.is_empty()));
        if !email_ok {
            return Err(invalid("a valid guest email is required"));
        }
        let phone = cal_trim(&guest.phone);
        if phone.encode_utf16().count() > 80 {
            return Err(invalid("guest phone is too long"));
        }
        guests.push(serde_json::json!({
            "name": name,
            "email": email,
            "phone": phone,
        }));
    }
    let timing_ok = if draft.all_day {
        matches!((&draft.start_date, &draft.end_date), (Some(start), Some(end)) if cal_date_ok(start) && cal_date_ok(end) && end.as_str() > start.as_str())
    } else {
        matches!((&draft.start_local, &draft.end_local), (Some(start), Some(end)) if cal_local_ok(start) && cal_local_ok(end) && end.as_str() > start.as_str())
    };
    if !timing_ok {
        return Err(invalid("choose a valid start and end"));
    }
    let recurrence = match &draft.recurrence {
        None => None,
        Some(item) => {
            if !matches!(item.frequency.as_str(), "daily" | "weekly" | "monthly" | "yearly")
                || !(1..=99).contains(&item.interval_count)
                || item.weekdays.len() > 7
                || item.weekdays.iter().any(|day| !(1..=7).contains(day))
                || !matches!(item.end_kind.as_str(), "never" | "count" | "until")
            {
                return Err(invalid("a valid recurrence is required"));
            }
            if let Some(count) = item.occurrence_count {
                if !(1..=1000).contains(&count) {
                    return Err(invalid("a valid recurrence is required"));
                }
            }
            if item.end_kind == "count" && item.occurrence_count.is_none() {
                return Err(invalid("choose the number of occurrences"));
            }
            if item.end_kind == "until" && item.until_date.is_none() {
                return Err(invalid("choose a final recurrence date"));
            }
            if let Some(until) = &item.until_date {
                if !cal_date_ok(until) {
                    return Err(invalid("a valid recurrence is required"));
                }
            }
            let mut body = serde_json::json!({
                "frequency": item.frequency,
                "intervalCount": item.interval_count,
                "weekdays": item.weekdays,
                "endKind": item.end_kind,
            });
            if let Some(count) = item.occurrence_count {
                body["occurrenceCount"] = serde_json::json!(count);
            }
            if let Some(until) = &item.until_date {
                body["untilDate"] = serde_json::json!(until);
            }
            Some(body)
        }
    };
    let mut body = serde_json::json!({
        "action": "appointment.save",
        "title": title,
        "description": description,
        "allDay": draft.all_day,
        "location": location,
        "meetingUrl": meeting_url,
        "private": draft.private,
        "participantIds": participants,
        "guests": guests,
    });
    if let Some(id) = id {
        body["id"] = serde_json::json!(id);
    }
    if let Some(expected) = expected_version {
        body["expectedVersion"] = serde_json::json!(expected);
    }
    if let Some(organizer) = &draft.organizer_person_id {
        body["organizerPersonId"] = serde_json::json!(organizer);
    }
    if let Some(attendees) = attendees {
        body["attendees"] = attendees;
    }
    if draft.all_day {
        body["startDate"] = serde_json::json!(draft.start_date.as_deref().unwrap_or_default());
        body["endDate"] = serde_json::json!(draft.end_date.as_deref().unwrap_or_default());
    } else {
        body["startLocal"] = serde_json::json!(draft.start_local.as_deref().unwrap_or_default());
        body["endLocal"] = serde_json::json!(draft.end_local.as_deref().unwrap_or_default());
    }
    if let Some(recurrence) = recurrence {
        body["recurrence"] = recurrence;
    }
    if !draft.timezone.is_empty() {
        body["timezone"] = serde_json::json!(draft.timezone);
    }
    Ok(body.to_string())
}

fn executive_filters_check(value: &ExecutiveFilters) -> Result<(), AppsError> {
    let invalid = || AppsError::Invalid("executive report date range is invalid".into());
    if !cal_date_ok(&value.from) || !cal_date_ok(&value.to) {
        return Err(invalid());
    }
    if value.from > value.to {
        return Err(invalid());
    }
    let last = crate::plan::shift_plan_date(&value.from, 366).ok_or_else(invalid)?;
    if value.to.as_str() > last.as_str() {
        return Err(invalid());
    }
    let currency_ok = value.currency.len() == 3
        && value
            .currency
            .bytes()
            .all(|byte| byte.is_ascii_uppercase());
    if !currency_ok {
        return Err(invalid());
    }
    Ok(())
}

fn executive_version_of(row: &Value, key: &str) -> Option<i64> {
    let version = req_int(row, key)?;
    if !(1..=EXECUTIVE_MAX_VERSION).contains(&version) {
        return None;
    }
    Some(version)
}

fn executive_opt_text(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(value)) => Some(Some(value.clone())),
        Some(_) => None,
    }
}

fn executive_opt_int(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::Number(value)) => match value.as_i64() {
            Some(number) if number >= 0 => Some(Some(number)),
            _ => None,
        },
        Some(_) => None,
    }
}

fn executive_summary_of(row: &Value) -> Option<ExecutiveSummary> {
    let version = executive_version_of(row, "version")?;
    let updated_at = req_int(row, "updatedAt")?;
    let widgets = req_int(row, "widgets")?;
    if updated_at < 0 || widgets < 0 {
        return None;
    }
    Some(ExecutiveSummary {
        id: id_of(row)?,
        title: req_str(row, "title")?,
        description: req_str(row, "description")?,
        theme: req_str(row, "theme")?,
        version,
        updated_at,
        owner: req_bool(row, "owner")?,
        shared: req_bool(row, "shared")?,
        widgets,
    })
}

fn executive_access_setup_of(row: &Value) -> Option<ExecutiveAccessSetup> {
    let level = req_int(row, "level")?;
    if level < 0 {
        return None;
    }
    Some(ExecutiveAccessSetup {
        id: id_of(row)?,
        name: req_str(row, "name")?,
        level,
        ready: req_bool(row, "ready")?,
    })
}

fn executive_library_of(data: &Value) -> Result<ExecutiveLibrary, AppsError> {
    let malformed = || AppsError::Unavailable("malformed executive library".into());
    let rows = data
        .get("reports")
        .and_then(Value::as_array)
        .ok_or_else(|| AppsError::Unavailable("missing executive reports".into()))?;
    if rows.len() > 1000 {
        return Err(malformed());
    }
    let mut seen = BTreeSet::new();
    let mut reports = Vec::with_capacity(rows.len());
    for row in rows {
        let item = executive_summary_of(row).ok_or_else(malformed)?;
        if !seen.insert(item.id.clone()) {
            return Err(malformed());
        }
        reports.push(item);
    }
    let catalog = data
        .get("catalog")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if catalog.len() > 1000 {
        return Err(malformed());
    }
    let coverage = data.get("coverage").cloned().ok_or_else(malformed)?;
    if coverage.is_null() {
        return Err(malformed());
    }
    let setup_rows = data
        .get("accessSetup")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if setup_rows.len() > 1000 {
        return Err(malformed());
    }
    let mut seen_setup = BTreeSet::new();
    let mut access_setup = Vec::with_capacity(setup_rows.len());
    for row in setup_rows {
        let item = executive_access_setup_of(row).ok_or_else(malformed)?;
        if !seen_setup.insert(item.id.clone()) {
            return Err(malformed());
        }
        access_setup.push(item);
    }
    Ok(ExecutiveLibrary {
        can_create: req_bool(data, "canCreate").ok_or_else(malformed)?,
        reports,
        catalog: catalog.clone(),
        coverage,
        eligible: req_bool(data, "eligible").ok_or_else(malformed)?,
        access_setup,
    })
}

fn executive_widget_of(row: &Value) -> Option<ExecutiveWidget> {
    Some(ExecutiveWidget {
        id: id_of(row)?,
        title: req_str(row, "title")?,
        metric: req_str(row, "metric")?,
        kind: req_str(row, "kind")?,
        html: executive_opt_text(row, "html")?,
        css: executive_opt_text(row, "css")?,
        breakdown: executive_opt_text(row, "breakdown")?,
        compare_period: executive_opt_text(row, "comparePeriod")?,
        columns: executive_opt_int(row, "columns")?,
        height: executive_opt_int(row, "height")?,
        width: req_str(row, "width")?,
        section: req_str(row, "section")?,
        description: req_str(row, "description")?,
    })
}

fn executive_definition_of(row: &Value) -> Option<ExecutiveDefinition> {
    let appearance = match row.get("appearance") {
        None | Some(Value::Null) => None,
        Some(value) => Some(ExecutiveAppearance {
            font: req_str(value, "font")?,
            corners: req_str(value, "corners")?,
            surface: req_str(value, "surface")?,
        }),
    };
    let rows = row.get("widgets")?.as_array()?;
    if rows.len() > 200 {
        return None;
    }
    let mut seen = BTreeSet::new();
    let mut widgets = Vec::with_capacity(rows.len());
    for item in rows {
        let widget = executive_widget_of(item)?;
        if !seen.insert(widget.id.clone()) {
            return None;
        }
        widgets.push(widget);
    }
    Some(ExecutiveDefinition {
        title: req_str(row, "title")?,
        description: req_str(row, "description")?,
        theme: req_str(row, "theme")?,
        color_mode: executive_opt_text(row, "colorMode")?,
        accent: req_str(row, "accent")?,
        density: req_str(row, "density")?,
        navigation: req_str(row, "navigation")?,
        appearance,
        widgets,
    })
}

fn executive_filters_of(row: &Value) -> Option<ExecutiveFilters> {
    let filters = ExecutiveFilters {
        from: req_str(row, "from")?,
        to: req_str(row, "to")?,
        currency: req_str(row, "currency")?,
    };
    executive_filters_check(&filters).ok()?;
    Some(filters)
}

fn executive_share_of(row: &Value) -> Option<ExecutiveShare> {
    let version = executive_version_of(row, "version")?;
    let widget_rows = row.get("widgetIds")?.as_array()?;
    if widget_rows.len() > 200 {
        return None;
    }
    let mut widget_ids = Vec::with_capacity(widget_rows.len());
    for item in widget_rows {
        widget_ids.push(item.as_str()?.to_owned());
    }
    Some(ExecutiveShare {
        id: id_of(row)?,
        recipient_id: req_str(row, "recipientId")?,
        name: req_str(row, "name")?,
        role: req_str(row, "role")?,
        mode: req_str(row, "mode")?,
        widget_ids,
        expires_at: opt_ts_of(row, "expiresAt")?,
        version,
    })
}

fn executive_revision_of(row: &Value) -> Option<ExecutiveRevision> {
    let version = executive_version_of(row, "version")?;
    let created_at = req_int(row, "createdAt")?;
    if created_at < 0 {
        return None;
    }
    Some(ExecutiveRevision { version, created_at })
}

fn executive_report_of(data: &Value, id: &str) -> Option<ExecutiveReport> {
    if data.get("id")?.as_str()? != id {
        return None;
    }
    let definition_version = req_int(data, "definitionVersion")?;
    if definition_version != 1 {
        return None;
    }
    let version = executive_version_of(data, "version")?;
    let updated_at = req_int(data, "updatedAt")?;
    if updated_at < 0 {
        return None;
    }
    let share_rows = data.get("shares")?.as_array()?;
    if share_rows.len() > 200 {
        return None;
    }
    let mut seen_shares = BTreeSet::new();
    let mut shares = Vec::with_capacity(share_rows.len());
    for row in share_rows {
        let share = executive_share_of(row)?;
        if !seen_shares.insert(share.id.clone()) {
            return None;
        }
        shares.push(share);
    }
    let revision_rows = data.get("revisions")?.as_array()?;
    if revision_rows.len() > 500 {
        return None;
    }
    let mut revisions = Vec::with_capacity(revision_rows.len());
    for row in revision_rows {
        revisions.push(executive_revision_of(row)?);
    }
    Some(ExecutiveReport {
        id: id.to_owned(),
        definition_version,
        owner: req_bool(data, "owner")?,
        can_edit: req_bool(data, "canEdit")?,
        can_share: req_bool(data, "canShare")?,
        version,
        definition: executive_definition_of(data.get("definition")?)?,
        filters: executive_filters_of(data.get("filters")?)?,
        locked_filters: req_bool(data, "lockedFilters")?,
        updated_at,
        shares,
        revisions,
    })
}

fn executive_data_map(
    data: &Value,
    key: &str,
) -> Option<BTreeMap<String, Value>> {
    let row = data.get(key)?.as_object()?;
    if row.len() > 200 {
        return None;
    }
    let mut out = std::collections::BTreeMap::new();
    for (name, value) in row {
        out.insert(name.clone(), value.clone());
    }
    Some(out)
}

fn executive_data_of(data: &Value) -> Result<ExecutiveData, AppsError> {
    let malformed = || AppsError::Unavailable("malformed executive data".into());
    let updated_at = req_int(data, "updatedAt").ok_or_else(malformed)?;
    let version = executive_version_of(data, "version").ok_or_else(malformed)?;
    let share_version = req_int(data, "shareVersion").ok_or_else(malformed)?;
    if updated_at < 0 || share_version < 0 {
        return Err(malformed());
    }
    Ok(ExecutiveData {
        metrics: executive_data_map(data, "metrics").ok_or_else(malformed)?,
        comparisons: executive_data_map(data, "comparisons").ok_or_else(malformed)?,
        documents: executive_data_map(data, "documents").ok_or_else(malformed)?,
        updated_at,
        version,
        share_version,
        mode: req_str(data, "mode").ok_or_else(malformed)?,
    })
}

const DOWNTIME_FIELDS: [&str; 7] = [
    "title",
    "status",
    "asset_code",
    "asset_name",
    "downtime_started_at",
    "downtime_ended_at",
    "version",
];

fn downtime_query_check(query: &ExecutiveDowntimeQuery) -> Result<(), AppsError> {
    let invalid = || AppsError::Invalid("asset downtime evidence request is invalid".into());
    executive_filters_check(&query.filters)?;
    let text_ok = query.query.trim().chars().count() <= 100
        && !query.query.chars().any(char::is_control);
    let cursor_ok = query.cursor.as_ref().is_none_or(|cursor| {
        !cursor.trim().is_empty()
            && cursor.chars().count() <= 2000
            && !cursor.chars().any(char::is_control)
    });
    if !text_ok || !cursor_ok || !(1..=50).contains(&query.limit) {
        return Err(invalid());
    }
    Ok(())
}

fn downtime_report_check(port_id: &str) -> Result<(), AppsError> {
    if !bounded_text(port_id, 180) {
        return Err(AppsError::Invalid(
            "a valid executive report is required".into(),
        ));
    }
    Ok(())
}

fn downtime_href(id: &str) -> String {
    let encoded: String = id
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("/maintenance/{encoded}")
}

fn downtime_safe_int(value: i64) -> bool {
    (-EXECUTIVE_MAX_VERSION..=EXECUTIVE_MAX_VERSION).contains(&value)
}

fn downtime_head_ok(data: &Value, keys: &[&str]) -> bool {
    let Some(object) = data.as_object() else {
        return false;
    };
    object.len() == keys.len()
        && keys.iter().all(|key| object.contains_key(*key))
        && req_str(data, "provider").as_deref() == Some(EXECUTIVE_DOWNTIME_PROVIDER)
        && req_str(data, "metric").as_deref() == Some(EXECUTIVE_DOWNTIME_METRIC)
        && data["fields"]
            == Value::Array(
                DOWNTIME_FIELDS
                    .iter()
                    .map(|field| Value::String(field.to_string()))
                    .collect(),
            )
        && req_str(data, "queryHash").is_some_and(|hash| {
            hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
        })
}

fn downtime_exact_keys(row: &Value, known: &[&str]) -> bool {
    row.as_object().is_some_and(|object| {
        object.len() == known.len() && object.keys().all(|key| known.contains(&key.as_str()))
    })
}

fn downtime_item_of(row: &Value) -> Option<ExecutiveDowntimeItem> {
    let known = [
        "id",
        "title",
        "status",
        "asset_code",
        "asset_name",
        "downtime_started_at",
        "downtime_ended_at",
        "version",
        "href",
        "label",
        "summary",
    ];
    if !downtime_exact_keys(row, &known) {
        return None;
    }
    let id = req_str(row, "id")?;
    let title = req_str(row, "title")?;
    let status = req_str(row, "status")?;
    let asset_code = req_str(row, "asset_code")?;
    let asset_name = req_str(row, "asset_name")?;
    let href = req_str(row, "href")?;
    let started = req_int(row, "downtime_started_at")?;
    let ended = req_int(row, "downtime_ended_at")?;
    let version = executive_version_of(row, "version")?;
    let expected_summary =
        format!("{asset_code} \u{00b7} {asset_name} \u{00b7} {status}");
    if id.is_empty()
        || title.is_empty()
        || status.is_empty()
        || asset_code.is_empty()
        || asset_name.is_empty()
        || !downtime_safe_int(started)
        || !downtime_safe_int(ended)
        || ended < started
        || href != downtime_href(&id)
        || req_str(row, "label").as_deref() != Some(title.as_str())
        || req_str(row, "summary").as_deref() != Some(expected_summary.as_str())
    {
        return None;
    }
    Some(ExecutiveDowntimeItem {
        id,
        title,
        status,
        asset_code,
        asset_name,
        downtime_started_at: started,
        downtime_ended_at: ended,
        version,
        href,
    })
}

fn executive_downtime_search_of(
    data: &Value,
    limit: usize,
) -> Result<ExecutiveDowntimePage, AppsError> {
    let malformed = || AppsError::Unavailable("malformed asset downtime evidence".into());
    if !downtime_head_ok(
        data,
        &[
            "provider",
            "metric",
            "fields",
            "items",
            "hasMore",
            "nextCursor",
            "queryHash",
        ],
    ) {
        return Err(malformed());
    }
    let rows = data
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let has_more = data
        .get("hasMore")
        .and_then(Value::as_bool)
        .ok_or_else(malformed)?;
    let next_cursor = match data.get("nextCursor") {
        Some(Value::Null) if !has_more => None,
        Some(Value::String(cursor))
            if has_more
                && !cursor.trim().is_empty()
                && cursor.chars().count() <= 2000
                && !cursor.chars().any(char::is_control) =>
        {
            Some(cursor.clone())
        }
        _ => return Err(malformed()),
    };
    if rows.len() > limit || (has_more && rows.len() != limit) {
        return Err(malformed());
    }
    let mut items = Vec::with_capacity(rows.len());
    let mut seen = std::collections::HashSet::new();
    for row in rows {
        let item = downtime_item_of(row).ok_or_else(malformed)?;
        if !seen.insert(item.id.clone()) {
            return Err(malformed());
        }
        items.push(item);
    }
    Ok(ExecutiveDowntimePage {
        items,
        has_more,
        next_cursor,
    })
}

fn executive_downtime_read_of(
    data: &Value,
    record_id: &str,
) -> Result<ExecutiveDowntimeRecord, AppsError> {
    let malformed = || AppsError::Unavailable("malformed asset downtime evidence".into());
    if !downtime_head_ok(
        data,
        &["provider", "metric", "fields", "record", "queryHash"],
    ) {
        return Err(malformed());
    }
    let row = &data["record"];
    let known = [
        "id",
        "title",
        "status",
        "asset_code",
        "asset_name",
        "downtime_started_at",
        "downtime_ended_at",
        "duration_ms",
        "version",
        "href",
    ];
    if !downtime_exact_keys(row, &known) {
        return Err(malformed());
    }
    let id = req_str(row, "id").ok_or_else(malformed)?;
    let title = req_str(row, "title").ok_or_else(malformed)?;
    let status = req_str(row, "status").ok_or_else(malformed)?;
    let asset_code = req_str(row, "asset_code").ok_or_else(malformed)?;
    let asset_name = req_str(row, "asset_name").ok_or_else(malformed)?;
    let href = req_str(row, "href").ok_or_else(malformed)?;
    let duration_ms = req_str(row, "duration_ms").ok_or_else(malformed)?;
    let started = req_int(row, "downtime_started_at").ok_or_else(malformed)?;
    let ended = req_int(row, "downtime_ended_at").ok_or_else(malformed)?;
    let version = executive_version_of(row, "version").ok_or_else(malformed)?;
    let expected_duration = i128::from(ended)
        .checked_sub(i128::from(started))
        .map(|value| value.to_string());
    if id != record_id
        || title.is_empty()
        || status.is_empty()
        || asset_code.is_empty()
        || asset_name.is_empty()
        || !downtime_safe_int(started)
        || !downtime_safe_int(ended)
        || ended < started
        || href != downtime_href(&id)
        || expected_duration.as_deref() != Some(duration_ms.as_str())
    {
        return Err(malformed());
    }
    Ok(ExecutiveDowntimeRecord {
        id,
        title,
        status,
        asset_code,
        asset_name,
        downtime_started_at: started,
        downtime_ended_at: ended,
        duration_ms,
        version,
        href,
    })
}

fn data_of(body: &str) -> Result<Value, AppsError> {
    data_envelope(body).map_err(AppsError::Unavailable)
}

fn rows_of<'a>(data: &'a Value, label: &str) -> Result<&'a Vec<Value>, AppsError> {
    data.as_array()
        .ok_or_else(|| AppsError::Unavailable(format!("missing {label} list")))
}

fn cursor_of(data: &Value) -> Result<Option<String>, AppsError> {
    let next_cursor = match data.get("nextCursor") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => {
            return Err(AppsError::Unavailable("malformed post cursor".into()));
        }
    };
    let has_more = match data.get("hasMore") {
        Some(Value::Bool(value)) => Some(*value),
        _ => {
            return Err(AppsError::Unavailable("malformed post page".into()));
        }
    };
    if next_cursor.as_deref() == Some("") {
        return Err(AppsError::Unavailable("malformed post cursor".into()));
    }
    if has_more != Some(next_cursor.is_some()) {
        return Err(AppsError::Unavailable("malformed post page".into()));
    }
    Ok(next_cursor)
}

impl<T: Transport + Send + Sync> HttpAppsPort<T> {
    fn publish_comment_inner<'a>(
        &'a self,
        post_id: &'a str,
        parent_comment_id: Option<&'a str>,
        body: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostedComment> {
        Box::pin(async move {
            self.check_record(post_id, "post id is required")?;
            let text = js_trim(body);
            if text.is_empty() {
                return Err(AppsError::Invalid("comment text is required".into()));
            }
            if text.chars().count() > 24_000 {
                return Err(AppsError::Invalid("comment text is too long".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            if let Some(parent) = parent_comment_id {
                if !bounded_text(parent, 180) {
                    return Err(AppsError::Invalid("a valid parent comment is required".into()));
                }
            }
            let sent = match parent_comment_id {
                Some(parent) => {
                    serde_json::json!({ "body": text, "parentCommentId": parent }).to_string()
                }
                None => serde_json::json!({ "body": text }).to_string(),
            };
            let suffix = format!("/posts/{}/comments", escape(post_id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            posted_comment_of(&data)
                .ok_or_else(|| AppsError::Unavailable("malformed comment receipt".into()))
        })
    }

    fn set_post_state_inner<'a>(
        &'a self,
        post_id: &'a str,
        active: bool,
        idempotency_key: &'a str,
        segment: &'static str,
        on_status: &'static str,
        off_status: &'static str,
    ) -> Fut<'a, PostStateReceipt> {
        Box::pin(async move {
            self.check_record(post_id, "post id is required")?;
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({ "active": active }).to_string();
            let suffix = format!("/feed/{}/{segment}", escape(post_id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            let expected = if active { on_status } else { off_status };
            post_state_receipt_of(&data, post_id, expected).ok_or_else(|| {
                AppsError::Unavailable("malformed post state receipt".into())
            })
        })
    }

    fn feed_receipt_post(
        &self,
        suffix: &str,
        sent: &str,
        idempotency_key: &str,
        want_id: &str,
        want_version: Option<i64>,
        want_status: &str,
    ) -> Result<FeedActionReceipt, AppsError> {
        let reply = self.post_inner(suffix, sent, idempotency_key, true)?;
        let data = data_of(&reply.body)?;
        feed_receipt_of(&data, want_id, want_version, want_status)
            .ok_or_else(|| AppsError::Unavailable("malformed feed receipt".into()))
    }
}

impl<T: Transport + Send + Sync> AppsPort for HttpAppsPort<T> {
    fn scope_stamp(&self) -> String {
        let base = if self.context.is_none() && self.context_user.is_none() {
            self.slug.clone()
        } else {
            format!(
                "{}\u{1f}{}",
                self.slug,
                ContextIdentity::stamp_with_user(&self.context, self.context_user.as_deref())
            )
        };
        let stamp = ContextIdentity::stamp_with_selector(&base, &self.send_headers());
        if self.beta {
            format!("{stamp}|beta")
        } else {
            stamp
        }
    }

    fn staff_beta(&self) -> bool {
        self.beta
    }

    fn list_posts<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, PostPage> {
        Box::pin(async move {
            let suffix = format!("/feed{}", cursor_suffix(cursor));
            let reply = self.get(&suffix)?;
            let root: Value = serde_json::from_str(&reply.body)
                .map_err(|error| AppsError::Unavailable(error.to_string()))?;
            let data = root
                .get("data")
                .cloned()
                .ok_or_else(|| AppsError::Unavailable("missing data envelope".into()))?;
            let (rows, next_cursor) = match &data {
                Value::Array(values) => (values.clone(), cursor_of(&root)?),
                _ => {
                    let rows = data
                        .get("items")
                        .and_then(Value::as_array)
                        .ok_or_else(|| AppsError::Unavailable("missing post items".into()))?
                        .clone();
                    let next_cursor = cursor_of(&data)?;
                    (rows, next_cursor)
                }
            };
            let items = rows
                .iter()
                .map(|row| {
                    post_list_of(row)
                        .ok_or_else(|| AppsError::Unavailable("malformed post row".into()))
                })
                .collect::<Result<Vec<Post>, AppsError>>()?;
            Ok(PostPage { items, next_cursor })
        })
    }

    fn get_post<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Post>> {
        Box::pin(async move {
            self.check_record(id, "post id is required")?;
            let suffix = format!("/posts/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["POST_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let post = post_detail_of(&data)
                .ok_or_else(|| AppsError::Unavailable("malformed post".into()))?;
            if post.id != id {
                return Err(AppsError::Unavailable("post id mismatch".into()));
            }
            Ok(Some(post))
        })
    }

    fn list_notices<'a>(&'a self) -> Fut<'a, NoticePage> {
        Box::pin(async move {
            let reply = self.get("/inbox/notices")?;
            let data = data_of(&reply.body)?;
            let items = rows_of(&data, "notices")?
                .iter()
                .map(|row| {
                    notice_list_of(row)
                        .ok_or_else(|| AppsError::Unavailable("malformed notice row".into()))
                })
                .collect::<Result<Vec<Notice>, AppsError>>()?;
            Ok(NoticePage { items })
        })
    }

    fn get_notice<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Notice>> {
        Box::pin(async move {
            self.check_record(id, "notice id is required")?;
            let suffix = format!("/inbox/notices/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["NOTICE_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let notice = notice_detail_of(&data)
                .ok_or_else(|| AppsError::Unavailable("malformed notice".into()))?;
            if notice.id != id {
                return Err(AppsError::Unavailable("notice id mismatch".into()));
            }
            Ok(Some(notice))
        })
    }

    fn list_post_comments<'a>(
        &'a self,
        post_id: &'a str,
        cursor: Option<&'a str>,
    ) -> Fut<'a, CommentPage> {
        Box::pin(async move {
            self.check_record(post_id, "post id is required")?;
            let suffix = format!(
                "/posts/{}/comments{}",
                escape(post_id),
                cursor_suffix(cursor)
            );
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let rows = data
                .get("items")
                .and_then(Value::as_array)
                .ok_or_else(|| AppsError::Unavailable("missing comment items".into()))?;
            let mut items = Vec::new();
            for row in rows {
                let comment = comment_of(row)
                    .ok_or_else(|| AppsError::Unavailable("malformed comment row".into()))?;
                if comment.post_id != post_id {
                    return Err(AppsError::Unavailable("comment post id mismatch".into()));
                }
                items.push(comment);
            }
            Ok(CommentPage {
                items,
                next_cursor: comment_cursor_of(&data)?,
            })
        })
    }

    fn publish_comment<'a>(
        &'a self,
        post_id: &'a str,
        body: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostedComment> {
        self.publish_comment_inner(post_id, None, body, idempotency_key)
    }

    fn publish_comment_reply<'a>(
        &'a self,
        post_id: &'a str,
        parent_comment_id: &'a str,
        body: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostedComment> {
        self.publish_comment_inner(post_id, Some(parent_comment_id), body, idempotency_key)
    }

    fn publish_post<'a>(
        &'a self,
        body: &'a str,
        audience: PostAudience,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostedPost> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let text = js_trim(body);
            if text.is_empty() {
                return Err(AppsError::Invalid("post text is required".into()));
            }
            if text.chars().count() > 3000 {
                return Err(AppsError::Invalid("post text is too long".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent =
                serde_json::json!({ "body": text, "audience": audience.as_str() }).to_string();
            let reply = self.post_inner("/feed", &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            let receipt = posted_post_of(&data)
                .ok_or_else(|| AppsError::Unavailable("malformed post receipt".into()))?;
            let suffix = format!("/posts/{}", escape(&receipt.id));
            let saved = match self.get_opt(&suffix, &["POST_NOT_FOUND"]) {
                Err(_) => false,
                Ok(None) => false,
                Ok(Some(reply)) => data_of(&reply.body)
                    .ok()
                    .and_then(|data| post_detail_of(&data))
                    .is_some_and(|post| post.id == receipt.id && post.body == text),
            };
            if saved {
                Ok(receipt)
            } else {
                Err(AppsError::Unavailable(
                    "saved post could not be verified; try again with the same reference"
                        .into(),
                ))
            }
        })
    }

    fn save_post_draft<'a>(
        &'a self,
        body: &'a str,
        audience: PostAudience,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostDraftReceipt> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let text = js_trim(body);
            if text.is_empty() {
                return Err(AppsError::Invalid("post text is required".into()));
            }
            if text.chars().count() > 3000 {
                return Err(AppsError::Invalid("post text is too long".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let audience = draft_audience_of(audience, self.branch_audience().as_deref())?;
            let sent = serde_json::json!({ "body": text, "audience": audience }).to_string();
            let reply = self.post_inner("/feed/drafts", &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            draft_receipt_of(&data, None, None, "draft")
                .ok_or_else(|| AppsError::Unavailable("malformed draft receipt".into()))
        })
    }

    fn update_post_draft<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        body: &'a str,
        audience: PostAudience,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostDraftReceipt> {
        Box::pin(async move {
            feed_id_of(id, "draft id is required")?;
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let expected_version = feed_version_of(expected_version)?;
            let text = js_trim(body);
            if text.is_empty() {
                return Err(AppsError::Invalid("post text is required".into()));
            }
            if text.chars().count() > 3000 {
                return Err(AppsError::Invalid("post text is too long".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let audience = draft_audience_of(audience, self.branch_audience().as_deref())?;
            let sent = serde_json::json!({
                "body": text,
                "audience": audience,
                "expectedVersion": expected_version,
            })
            .to_string();
            let suffix = format!("/feed/drafts/{}", escape(id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            draft_receipt_of(&data, Some(id), Some(expected_version), "draft")
                .ok_or_else(|| AppsError::Unavailable("malformed draft receipt".into()))
        })
    }

    fn publish_post_draft<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostDraftReceipt> {
        Box::pin(async move {
            feed_id_of(id, "draft id is required")?;
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let expected_version = feed_version_of(expected_version)?;
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({ "version": expected_version }).to_string();
            let suffix = format!("/feed/drafts/{}/publish", escape(id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            draft_receipt_of(&data, None, None, "published")
                .ok_or_else(|| AppsError::Unavailable("malformed draft receipt".into()))
        })
    }

    fn set_post_reaction<'a>(
        &'a self,
        post_id: &'a str,
        active: bool,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostStateReceipt> {
        self.set_post_state_inner(
            post_id,
            active,
            idempotency_key,
            "reactions",
            "active",
            "inactive",
        )
    }

    fn set_post_follow<'a>(
        &'a self,
        post_id: &'a str,
        active: bool,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostStateReceipt> {
        self.set_post_state_inner(
            post_id,
            active,
            idempotency_key,
            "follows",
            "followed",
            "unfollowed",
        )
    }

    fn list_stories<'a>(&'a self) -> Fut<'a, Vec<Story>> {
        Box::pin(async move {
            let reply = self.get("/stories")?;
            let data = data_of(&reply.body)?;
            let rows = rows_of(&data, "story")?;
            if rows.len() > 100 {
                return Err(AppsError::Unavailable("malformed story list".into()));
            }
            rows.iter()
                .map(|row| {
                    story_of(row).ok_or_else(|| AppsError::Unavailable("malformed story row".into()))
                })
                .collect()
        })
    }

    fn publish_story<'a>(
        &'a self,
        title: &'a str,
        body: &'a str,
        audience: StoryAudience,
        theme: StoryTheme,
        idempotency_key: &'a str,
    ) -> Fut<'a, StoryReceipt> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let title = js_trim(title);
            if title.is_empty() {
                return Err(AppsError::Invalid("story title is required".into()));
            }
            if title.chars().count() > 80 {
                return Err(AppsError::Invalid("story title is too long".into()));
            }
            let body = js_trim(body);
            if body.is_empty() {
                return Err(AppsError::Invalid("story text is required".into()));
            }
            if body.chars().count() > 500 {
                return Err(AppsError::Invalid("story text is too long".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "title": title,
                "body": body,
                "audience": audience.as_str(),
                "theme": theme.as_str(),
            })
            .to_string();
            let reply = self.post_inner("/stories", &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            story_receipt_of(&data, None, 1, "published")
                .ok_or_else(|| AppsError::Unavailable("malformed story receipt".into()))
        })
    }

    fn archive_story<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        idempotency_key: &'a str,
    ) -> Fut<'a, StoryReceipt> {
        Box::pin(async move {
            feed_id_of(id, "story id is required")?;
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let expected_version = feed_version_of(expected_version)?;
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent =
                serde_json::json!({ "expectedVersion": expected_version }).to_string();
            let suffix = format!("/stories/{}/archive", escape(id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            story_receipt_of(&data, Some(id), expected_version + 1, "archived")
                .ok_or_else(|| AppsError::Unavailable("malformed story receipt".into()))
        })
    }

    fn list_post_revisions<'a>(&'a self, post_id: &'a str) -> Fut<'a, Vec<PostRevision>> {
        Box::pin(async move {
            feed_id_of(post_id, "post id is required")?;
            let suffix = format!("/feed/{}/revisions", escape(post_id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let rows = rows_of(&data, "revision")?;
            if rows.len() > 1000 {
                return Err(AppsError::Unavailable("malformed revision list".into()));
            }
            rows.iter()
                .map(|row| {
                    revision_of(row)
                        .ok_or_else(|| AppsError::Unavailable("malformed revision row".into()))
                })
                .collect()
        })
    }

    fn edit_post<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        body: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, FeedActionReceipt> {
        Box::pin(async move {
            feed_id_of(id, "post id is required")?;
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let expected_version = feed_version_of(expected_version)?;
            let text = js_trim(body);
            if text.is_empty() {
                return Err(AppsError::Invalid("post text is required".into()));
            }
            if text.chars().count() > 3000 {
                return Err(AppsError::Invalid("post text is too long".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "action": "edit",
                "expectedVersion": expected_version,
                "body": text,
            })
            .to_string();
            let suffix = format!("/feed/{}/actions", escape(id));
            self.feed_receipt_post(
                &suffix,
                &sent,
                idempotency_key,
                id,
                Some(expected_version),
                "published",
            )
        })
    }

    fn retract_post<'a>(
        &'a self,
        id: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, FeedActionReceipt> {
        Box::pin(async move {
            feed_id_of(id, "post id is required")?;
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({ "action": "retract" }).to_string();
            let suffix = format!("/feed/{}/actions", escape(id));
            self.feed_receipt_post(&suffix, &sent, idempotency_key, id, None, "archived")
        })
    }

    fn hide_post<'a>(
        &'a self,
        id: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, FeedActionReceipt> {
        Box::pin(async move {
            feed_id_of(id, "post id is required")?;
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({ "action": "hide" }).to_string();
            let suffix = format!("/feed/{}/actions", escape(id));
            self.feed_receipt_post(&suffix, &sent, idempotency_key, id, None, "moderated")
        })
    }

    fn edit_comment<'a>(
        &'a self,
        post_id: &'a str,
        comment_id: &'a str,
        body: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, FeedActionReceipt> {
        Box::pin(async move {
            feed_id_of(post_id, "post id is required")?;
            feed_id_of(comment_id, "comment id is required")?;
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let text = js_trim(body);
            if text.is_empty() {
                return Err(AppsError::Invalid("comment text is required".into()));
            }
            if text.chars().count() > 10_000 {
                return Err(AppsError::Invalid("comment text is too long".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({ "action": "edit", "body": text }).to_string();
            let suffix = format!(
                "/feed/{}/comments/{}/actions",
                escape(post_id),
                escape(comment_id)
            );
            self.feed_receipt_post(
                &suffix,
                &sent,
                idempotency_key,
                comment_id,
                None,
                "published",
            )
        })
    }

    fn remove_comment<'a>(
        &'a self,
        post_id: &'a str,
        comment_id: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, FeedActionReceipt> {
        Box::pin(async move {
            feed_id_of(post_id, "post id is required")?;
            feed_id_of(comment_id, "comment id is required")?;
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({ "action": "remove" }).to_string();
            let suffix = format!(
                "/feed/{}/comments/{}/actions",
                escape(post_id),
                escape(comment_id)
            );
            self.feed_receipt_post(
                &suffix,
                &sent,
                idempotency_key,
                comment_id,
                None,
                "tombstoned",
            )
        })
    }

    fn report_post<'a>(
        &'a self,
        post_id: &'a str,
        reason: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, FeedActionReceipt> {
        Box::pin(async move {
            feed_id_of(post_id, "post id is required")?;
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let reason = js_trim(reason);
            if reason.is_empty() {
                return Err(AppsError::Invalid("report reason is required".into()));
            }
            if reason.chars().count() > 2000 {
                return Err(AppsError::Invalid("report reason is too long".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({ "reason": reason }).to_string();
            let suffix = format!("/feed/{}/reports", escape(post_id));
            self.feed_receipt_post(&suffix, &sent, idempotency_key, post_id, Some(0), "reported")
        })
    }

    fn set_topic_follow<'a>(
        &'a self,
        tag: &'a str,
        active: bool,
        idempotency_key: &'a str,
    ) -> Fut<'a, FeedActionReceipt> {
        Box::pin(async move {
            let tag = feed_tag_of(tag)?;
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({ "active": active }).to_string();
            let suffix = format!("/topics/{}/follows", escape(&tag));
            let expected = if active { "followed" } else { "unfollowed" };
            self.feed_receipt_post(&suffix, &sent, idempotency_key, &tag, None, expected)
        })
    }

    fn list_executive_reports<'a>(&'a self) -> Fut<'a, ExecutiveLibrary> {
        Box::pin(async move {
            let reply = self.get("/executive")?;
            let data = data_of(&reply.body)?;
            executive_library_of(&data)
        })
    }

    fn get_executive_report<'a>(&'a self, id: &'a str) -> Fut<'a, Option<ExecutiveReport>> {
        Box::pin(async move {
            self.check_record(id, "executive report id is required")?;
            if !bounded_text(id, 180) {
                return Err(AppsError::Invalid(
                    "a valid executive report is required".into(),
                ));
            }
            let suffix = format!("/executive/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["REPORT_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let report = executive_report_of(&data, id)
                .ok_or_else(|| AppsError::Unavailable("malformed executive report".into()))?;
            Ok(Some(report))
        })
    }

    fn get_executive_data<'a>(
        &'a self,
        id: &'a str,
        filters: Option<&'a ExecutiveFilters>,
    ) -> Fut<'a, ExecutiveData> {
        Box::pin(async move {
            self.check_record(id, "executive report id is required")?;
            if !bounded_text(id, 180) {
                return Err(AppsError::Invalid(
                    "a valid executive report is required".into(),
                ));
            }
            if let Some(value) = filters {
                executive_filters_check(value)?;
            }
            let mut suffix = format!("/executive/{}/data", escape(id));
            if let Some(value) = filters {
                suffix.push_str(&format!(
                    "?from={}&to={}&currency={}",
                    escape(&value.from),
                    escape(&value.to),
                    escape(&value.currency)
                ));
            }
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            executive_data_of(&data)
        })
    }

    fn search_executive_downtime<'a>(
        &'a self,
        report_id: &'a str,
        query: &'a ExecutiveDowntimeQuery,
    ) -> Fut<'a, ExecutiveDowntimePage> {
        Box::pin(async move {
            self.check_record(report_id, "executive report id is required")?;
            downtime_report_check(report_id)?;
            downtime_query_check(query)?;
            let mut suffix = format!(
                "/executive/{}/evidence?metric={}&from={}&to={}&currency={}&query={}&limit={}",
                escape(report_id),
                EXECUTIVE_DOWNTIME_METRIC,
                escape(&query.filters.from),
                escape(&query.filters.to),
                escape(&query.filters.currency),
                escape(query.query.trim()),
                query.limit
            );
            if let Some(cursor) = &query.cursor {
                suffix.push_str(&format!("&cursor={}", escape(cursor)));
            }
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            executive_downtime_search_of(&data, query.limit)
        })
    }

    fn read_executive_downtime<'a>(
        &'a self,
        report_id: &'a str,
        record_id: &'a str,
        filters: &'a ExecutiveFilters,
    ) -> Fut<'a, ExecutiveDowntimeRecord> {
        Box::pin(async move {
            self.check_record(report_id, "executive report id is required")?;
            downtime_report_check(report_id)?;
            executive_filters_check(filters)?;
            let record_id = record_id.trim();
            if record_id.is_empty()
                || record_id.chars().count() > 320
                || record_id
                    .chars()
                    .any(|ch| ch.is_control() || ch.is_whitespace())
            {
                return Err(AppsError::Invalid(
                    "a valid downtime record is required".into(),
                ));
            }
            let suffix = format!(
                "/executive/{}/evidence/{}/{}?from={}&to={}&currency={}",
                escape(report_id),
                EXECUTIVE_DOWNTIME_METRIC,
                escape(record_id),
                escape(&filters.from),
                escape(&filters.to),
                escape(&filters.currency)
            );
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            executive_downtime_read_of(&data, record_id)
        })
    }

    fn publish_notice<'a>(
        &'a self,
        title: &'a str,
        body: &'a str,
        audience: NoticeAudience,
        audience_id: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, PostedNotice> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let (title, body) = notice_title_body(title, body)?;
            if audience_id.is_empty() || audience_id.encode_utf16().count() > 160 {
                return Err(AppsError::Invalid("notice audience is required".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "title": title,
                "body": body,
                "audience": { "kind": audience.as_str(), "id": audience_id },
            })
            .to_string();
            let reply = self.post_inner("/inbox/notices", &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            posted_notice_of(&data)
                .ok_or_else(|| AppsError::Unavailable("malformed notice receipt".into()))
        })
    }

    fn list_inbox_people<'a>(&'a self, search: Option<&'a str>) -> Fut<'a, Vec<InboxPerson>> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let search = search.map(str::trim).filter(|value| !value.is_empty());
            if let Some(value) = search {
                if value.encode_utf16().count() > 160 {
                    return Err(AppsError::Invalid(
                        "inbox people search is too long".into(),
                    ));
                }
            }
            let mut suffix = "/inbox/people".to_owned();
            if let Some(value) = search {
                suffix.push_str(&format!("?q={}", escape(value)));
            }
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let rows = data
                .as_array()
                .ok_or_else(|| AppsError::Unavailable("missing people list".into()))?;
            if rows.len() > 100 {
                return Err(AppsError::Unavailable("malformed people list".into()));
            }
            let mut seen = BTreeSet::new();
            let mut people = Vec::new();
            for row in rows {
                let person = inbox_person_of(row)
                    .ok_or_else(|| AppsError::Unavailable("malformed person row".into()))?;
                if !seen.insert(person.id.clone()) {
                    return Err(AppsError::Unavailable("malformed person row".into()));
                }
                people.push(person);
            }
            Ok(people)
        })
    }

    fn publish_notice_to_recipients<'a>(
        &'a self,
        title: &'a str,
        body: &'a str,
        recipients: &'a [String],
        idempotency_key: &'a str,
    ) -> Fut<'a, PostedNotice> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let (title, body) = notice_title_body(title, body)?;
            if recipients.is_empty()
                || recipients.len() > 100
                || recipients.iter().any(|id| {
                    id.is_empty()
                        || id.encode_utf16().count() > 160
                        || id.chars().any(char::is_control)
                })
            {
                return Err(AppsError::Invalid(
                    "choose up to 100 named recipients".into(),
                ));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid(
                    "a valid posting key is required".into(),
                ));
            }
            let sent = serde_json::json!({
                "title": title,
                "body": body,
                "recipients": recipients,
            })
            .to_string();
            let reply = self.post_inner("/inbox/notices", &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            posted_notice_of(&data)
                .ok_or_else(|| AppsError::Unavailable("malformed notice receipt".into()))
        })
    }

    fn list_notifications<'a>(
        &'a self,
        view: NotificationView,
        category: Option<NotificationCategory>,
        search: Option<&'a str>,
        cursor: Option<&'a str>,
    ) -> Fut<'a, NotificationPage> {
        Box::pin(async move {
            let trimmed = search.map(str::trim).filter(|value| !value.is_empty());
            if let Some(value) = trimmed {
                if value.chars().count() > 180 || value.chars().any(char::is_control) {
                    return Err(AppsError::Invalid("notification search is invalid".into()));
                }
            }
            let cursor = cursor.filter(|value| !value.is_empty());
            if let Some(value) = cursor {
                if value.len() > 4_224 || value.chars().any(char::is_control) {
                    return Err(AppsError::Invalid("notification cursor is invalid".into()));
                }
            }
            let mut suffix = format!(
                "/inbox/notifications?view={}&limit=100",
                view.as_str()
            );
            if let Some(category) = category {
                suffix.push_str("&category=");
                suffix.push_str(category.as_str());
            }
            if let Some(value) = trimmed {
                suffix.push_str("&search=");
                suffix.push_str(&escape(value));
            }
            if let Some(value) = cursor {
                suffix.push_str("&cursor=");
                suffix.push_str(&escape(value));
            }
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let rows = data
                .get("items")
                .and_then(Value::as_array)
                .ok_or_else(|| AppsError::Unavailable("missing notification items".into()))?;
            let mut seen = std::collections::BTreeSet::new();
            let mut items = Vec::new();
            for row in rows {
                let item = notification_of(row).ok_or_else(|| {
                    AppsError::Unavailable("malformed notification row".into())
                })?;
                if !seen.insert(item.id.clone()) {
                    return Err(AppsError::Unavailable("duplicate notification row".into()));
                }
                items.push(item);
            }
            Ok(NotificationPage {
                items,
                next_cursor: notification_cursor_of(&data)?,
            })
        })
    }

    fn set_notification_state<'a>(
        &'a self,
        id: &'a str,
        read: Option<bool>,
        archived: Option<bool>,
        idempotency_key: &'a str,
    ) -> Fut<'a, NotificationStateReceipt> {
        Box::pin(async move {
            self.check_record(id, "notification id is required")?;
            if !bounded_text(id, 180) {
                return Err(AppsError::Invalid(
                    "a valid notification is required".into(),
                ));
            }
            if read.is_none() && archived.is_none() {
                return Err(AppsError::Invalid("notification state is required".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let mut body = serde_json::Map::new();
            if let Some(value) = read {
                body.insert("read".to_owned(), Value::Bool(value));
            }
            if let Some(value) = archived {
                body.insert("archived".to_owned(), Value::Bool(value));
            }
            let sent = Value::Object(body).to_string();
            let suffix = format!("/inbox/notifications/{}/state", escape(id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            notification_state_of(&data, id, read, archived)
                .ok_or_else(|| AppsError::Unavailable("malformed notification receipt".into()))
        })
    }

    fn get_inbox_summary<'a>(&'a self) -> Fut<'a, InboxSummary> {
        Box::pin(async move {
            let reply = self.get("/inbox/summary")?;
            let data = data_of(&reply.body)?;
            inbox_summary_of(&data)
                .ok_or_else(|| AppsError::Unavailable("malformed inbox summary".into()))
        })
    }

    fn company_audience(&self) -> Option<String> {
        let context = self.context.as_ref()?;
        if context.branch().is_some() || context.department().is_some() {
            return None;
        }
        Some(context.company().to_owned())
    }

    fn branch_audience(&self) -> Option<String> {
        let context = self.context.as_ref()?;
        if context.department().is_some() {
            return None;
        }
        context.branch().map(str::to_owned)
    }

    fn department_audience(&self) -> Option<String> {
        self.context
            .as_ref()
            .and_then(|context| context.department().map(str::to_owned))
    }

    fn list_milestones<'a>(
        &'a self,
        tag: Option<&'a str>,
    ) -> Fut<'a, crate::calendar::CalendarPage> {
        Box::pin(async move {
            let headers = self.send_headers();
            crate::calendar::fetch_milestones(
                &self.transport,
                &self.base,
                &self.slug,
                &headers,
                self.context.as_ref(),
                tag,
            )
        })
    }

    fn branch_scoped(&self) -> bool {
        self.context
            .as_ref()
            .is_some_and(|context| context.branch().is_some())
    }

    fn get_published_menu<'a>(&'a self, menu_id: &'a str) -> Fut<'a, Option<PublishedMenu>> {
        Box::pin(async move {
            check_menu_ref(&self.slug, menu_id)?;
            let suffix = format!("/agent/supplementary-menus/{}/published", escape(menu_id));
            let Some(reply) = self.get_opt(&suffix, &["MENU_PUBLISHED_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let definition = data
                .get("definition")
                .ok_or_else(|| AppsError::Unavailable("missing published definition".into()))?;
            let menu = published_of(definition)
                .ok_or_else(|| AppsError::Unavailable("malformed published menu".into()))?;
            if menu.id != menu_id {
                return Err(AppsError::Unavailable("published menu id mismatch".into()));
            }
            Ok(Some(menu))
        })
    }

    fn list_published_menus<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, PublishedMenuPage> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let suffix = format!(
                "/agent/supplementary-menus/published{}",
                cursor_suffix(cursor)
            );
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let rows = data
                .get("items")
                .and_then(Value::as_array)
                .ok_or_else(|| AppsError::Unavailable("missing published menu items".into()))?;
            if rows.len() > 200 {
                return Err(AppsError::Unavailable(
                    "malformed published menu page".into(),
                ));
            }
            let mut items: Vec<PublishedMenuSummary> = Vec::new();
            let mut ids: BTreeSet<String> = BTreeSet::new();
            for row in rows {
                let summary = summary_of(row)
                    .ok_or_else(|| AppsError::Unavailable("malformed published menu row".into()))?;
                if !ids.insert(summary.id.clone()) {
                    return Err(AppsError::Unavailable(
                        "malformed published menu row".into(),
                    ));
                }
                items.push(summary);
            }
            Ok(PublishedMenuPage {
                items,
                next_cursor: menu_cursor_of(&data)?,
            })
        })
    }

    fn published_workspace_pages<'a>(
        &'a self,
        menu_id: &'a str,
    ) -> Fut<'a, Vec<PublishedWorkspacePage>> {
        Box::pin(async move {
            check_menu_ref(&self.slug, menu_id)?;
            let suffix = format!(
                "/agent/supplementary-menus/{}/published/workspace",
                escape(menu_id)
            );
            let reply = self.get(&suffix)?;
            if reply.body.len() > 1_000_000 {
                return Err(AppsError::Unavailable(
                    "malformed published workspace".into(),
                ));
            }
            let data = data_of(&reply.body)?;
            workspace_pages_of(&data, menu_id).ok_or_else(|| {
                AppsError::Unavailable("malformed published workspace".into())
            })
        })
    }

    fn list_handbook<'a>(
        &'a self,
        query: Option<&'a str>,
        editing: bool,
        cursor: Option<&'a str>,
    ) -> Fut<'a, HandbookPage> {
        Box::pin(async move {
            let query = query.filter(|value| !value.is_empty());
            if let Some(value) = query {
                if value.encode_utf16().count() > 100 || value.chars().any(char::is_control) {
                    return Err(AppsError::Invalid("handbook search is invalid".into()));
                }
            }
            let cursor = cursor.filter(|value| !value.is_empty());
            if let Some(value) = cursor {
                if value.len() > 4_224 || value.chars().any(char::is_control) {
                    return Err(AppsError::Invalid("handbook cursor is invalid".into()));
                }
            }
            let mut suffix = "/handbook?limit=100".to_owned();
            if editing {
                suffix.push_str("&edit=1");
            }
            if let Some(value) = query {
                suffix.push_str("&q=");
                suffix.push_str(&escape(value));
            }
            if let Some(value) = cursor {
                suffix.push_str("&cursor=");
                suffix.push_str(&escape(value));
            }
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let (editor, owner) = handbook_access_of(&data)?;
            let rows = data
                .get("articles")
                .and_then(Value::as_array)
                .ok_or_else(|| AppsError::Unavailable("missing handbook articles".into()))?;
            if rows.len() > 100 {
                return Err(AppsError::Unavailable("malformed handbook page".into()));
            }
            let mut seen = BTreeSet::new();
            let mut items = Vec::new();
            for row in rows {
                let item = handbook_article_of(row)
                    .ok_or_else(|| AppsError::Unavailable("malformed handbook row".into()))?;
                if !seen.insert(item.id.clone()) {
                    return Err(AppsError::Unavailable("malformed handbook row".into()));
                }
                items.push(item);
            }
            let (next_cursor, previous_cursor) = handbook_cursor_of(&data)?;
            Ok(HandbookPage {
                items,
                editor,
                owner,
                next_cursor,
                previous_cursor,
            })
        })
    }

    fn get_handbook_article<'a>(
        &'a self,
        id: &'a str,
        editing: bool,
        revision: Option<i64>,
    ) -> Fut<'a, Option<HandbookDetail>> {
        Box::pin(async move {
            self.check_record(id, "handbook article id is required")?;
            if !bounded_text(id, 180) {
                return Err(AppsError::Invalid(
                    "a valid handbook article is required".into(),
                ));
            }
            if let Some(value) = revision {
                if value < 1 || value > HANDBOOK_MAX_VERSION {
                    return Err(AppsError::Invalid("handbook revision is invalid".into()));
                }
            }
            let mut suffix = format!("/handbook/{}", escape(id));
            let mut params: Vec<String> = Vec::new();
            if editing {
                params.push("edit=1".to_owned());
            }
            if let Some(value) = revision {
                params.push(format!("revision={value}"));
            }
            if !params.is_empty() {
                suffix.push('?');
                suffix.push_str(&params.join("&"));
            }
            let Some(reply) = self.get_opt(&suffix, &["ARTICLE_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let (editor, owner) = handbook_access_of(&data)?;
            let detail = handbook_detail_of(&data, id, editor, owner)
                .ok_or_else(|| AppsError::Unavailable("malformed handbook article".into()))?;
            Ok(Some(detail))
        })
    }

    fn list_handbook_editors<'a>(&'a self) -> Fut<'a, HandbookEditors> {
        Box::pin(async move {
            let reply = self.get("/handbook/editors")?;
            let data = data_of(&reply.body)?;
            let version = data
                .get("version")
                .and_then(Value::as_i64)
                .filter(|value| *value >= 0)
                .ok_or_else(|| AppsError::Unavailable("malformed handbook editors".into()))?;
            let rows = data
                .get("editors")
                .and_then(Value::as_array)
                .ok_or_else(|| AppsError::Unavailable("missing handbook editors".into()))?;
            let mut seen = BTreeSet::new();
            let mut editors = Vec::new();
            for row in rows {
                let editor = handbook_editor_of(row)
                    .ok_or_else(|| AppsError::Unavailable("malformed handbook editor row".into()))?;
                if !seen.insert(editor.user_id.clone()) {
                    return Err(AppsError::Unavailable("malformed handbook editor row".into()));
                }
                editors.push(editor);
            }
            Ok(HandbookEditors { version, editors })
        })
    }

    fn create_handbook_article<'a>(
        &'a self,
        title: &'a str,
        category: HandbookCategory,
        body: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, HandbookReceipt> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let (title, body) = handbook_draft_of(title, body)?;
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "title": title,
                "category": category.as_str(),
                "body": body,
            })
            .to_string();
            let reply = self.post_inner("/handbook", &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            handbook_receipt_of(&data, None, 1, Some(1), "draft")
                .ok_or_else(|| AppsError::Unavailable("malformed handbook receipt".into()))
        })
    }

    fn update_handbook_article<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        title: &'a str,
        category: HandbookCategory,
        body: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, HandbookReceipt> {
        Box::pin(async move {
            self.check_record(id, "handbook article id is required")?;
            if !bounded_text(id, 180) {
                return Err(AppsError::Invalid(
                    "a valid handbook article is required".into(),
                ));
            }
            let expected_version = handbook_version_of(expected_version, false)?;
            let (title, body) = handbook_draft_of(title, body)?;
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "title": title,
                "category": category.as_str(),
                "body": body,
                "expectedVersion": expected_version,
            })
            .to_string();
            let suffix = format!("/handbook/{}", escape(id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            handbook_receipt_of(&data, Some(id), expected_version + 1, None, "draft")
                .ok_or_else(|| AppsError::Unavailable("malformed handbook receipt".into()))
        })
    }

    fn set_handbook_action<'a>(
        &'a self,
        id: &'a str,
        action: HandbookAction,
        expected_version: i64,
        idempotency_key: &'a str,
    ) -> Fut<'a, HandbookReceipt> {
        Box::pin(async move {
            self.check_record(id, "handbook article id is required")?;
            if !bounded_text(id, 180) {
                return Err(AppsError::Invalid(
                    "a valid handbook article is required".into(),
                ));
            }
            let expected_version = handbook_version_of(expected_version, false)?;
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "action": action.as_str(),
                "expectedVersion": expected_version,
            })
            .to_string();
            let suffix = format!("/handbook/{}/actions", escape(id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            let want_revision = match action {
                HandbookAction::Publish => None,
                HandbookAction::Archive | HandbookAction::Restore => Some(0),
            };
            handbook_receipt_of(
                &data,
                Some(id),
                expected_version + 1,
                want_revision,
                action.status(),
            )
            .ok_or_else(|| AppsError::Unavailable("malformed handbook receipt".into()))
        })
    }

    fn set_handbook_editor<'a>(
        &'a self,
        user_id: &'a str,
        active: bool,
        expected_version: i64,
        idempotency_key: &'a str,
    ) -> Fut<'a, HandbookReceipt> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            if user_id.is_empty() || user_id.encode_utf16().count() > 160 {
                return Err(AppsError::Invalid("handbook editor is required".into()));
            }
            let expected_version = handbook_version_of(expected_version, true)?;
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "userId": user_id,
                "active": active,
                "expectedVersion": expected_version,
            })
            .to_string();
            let reply = self.post_inner("/handbook/editors", &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            let want_version = if expected_version == 0 {
                1
            } else {
                expected_version + 1
            };
            let want_status = if active { "active" } else { "inactive" };
            handbook_receipt_of(&data, Some(user_id), want_version, Some(0), want_status)
                .ok_or_else(|| AppsError::Unavailable("malformed handbook receipt".into()))
        })
    }

    fn get_daily_plan<'a>(&'a self, date: &'a str) -> Fut<'a, DailyPlanView> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            if !cal_date_ok(date) {
                return Err(AppsError::Invalid("choose a valid plan date".into()));
            }
            let suffix = format!("/daily-plan?date={}", escape(date));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            plan_view_of(&data, date)
                .ok_or_else(|| AppsError::Unavailable("malformed daily plan".into()))
        })
    }

    fn save_daily_plan<'a>(
        &'a self,
        date: &'a str,
        expected_version: i64,
        items: &'a [PlanSaveItem],
        idempotency_key: &'a str,
    ) -> Fut<'a, PlanReceipt> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let sent = plan_save_body(date, expected_version, items)?;
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let reply = self.post_inner("/daily-plan", &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            plan_receipt_of(&data, date, expected_version + 1)
                .ok_or_else(|| AppsError::Unavailable("malformed daily plan receipt".into()))
        })
    }

    fn list_staff_tasks<'a>(
        &'a self,
        project_id: Option<&'a str>,
    ) -> Fut<'a, Vec<StaffTask>> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let suffix = match project_id {
                Some(project) => {
                    staff_id_of(project, "use a valid project reference")?;
                    format!("/staff-tasks?projectId={}", escape(project))
                }
                None => "/staff-tasks".to_owned(),
            };
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let rows = data
                .as_array()
                .ok_or_else(|| AppsError::Unavailable("malformed staff task list".into()))?;
            if rows.len() > 250 {
                return Err(AppsError::Unavailable("malformed staff task list".into()));
            }
            let mut tasks: Vec<StaffTask> = Vec::new();
            for row in rows {
                let task = staff_task_of(row)
                    .ok_or_else(|| AppsError::Unavailable("malformed staff task row".into()))?;
                if tasks.iter().any(|seen| seen.id == task.id) {
                    return Err(AppsError::Unavailable("malformed staff task row".into()));
                }
                tasks.push(task);
            }
            Ok(tasks)
        })
    }

    fn assigned_staff_tasks<'a>(
        &'a self,
        project_id: Option<&'a str>,
    ) -> Fut<'a, Vec<StaffTask>> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let suffix = match project_id {
                Some(project) => {
                    staff_id_of(project, "use a valid project reference")?;
                    format!("/staff-tasks?view=inbox&projectId={}", escape(project))
                }
                None => "/staff-tasks?view=inbox".to_owned(),
            };
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let rows = data
                .as_array()
                .ok_or_else(|| AppsError::Unavailable("malformed staff task list".into()))?;
            if rows.len() > 250 {
                return Err(AppsError::Unavailable("malformed staff task list".into()));
            }
            let mut tasks: Vec<StaffTask> = Vec::new();
            for row in rows {
                let task = staff_task_of(row)
                    .ok_or_else(|| AppsError::Unavailable("malformed staff task row".into()))?;
                if tasks.iter().any(|seen| seen.id == task.id) {
                    return Err(AppsError::Unavailable("malformed staff task row".into()));
                }
                tasks.push(task);
            }
            Ok(tasks)
        })
    }

    fn get_staff_task<'a>(&'a self, id: &'a str) -> Fut<'a, Option<StaffTaskDetail>> {
        Box::pin(async move {
            self.check_record(id, "staff task reference is required")?;
            let suffix = format!("/staff-tasks/{}", escape(id));
            let reply = self.get_opt(&suffix, &["TASK_NOT_FOUND"])?;
            let Some(reply) = reply else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            staff_detail_of(&data, id)
                .map(Some)
                .ok_or_else(|| AppsError::Unavailable("malformed staff task".into()))
        })
    }

    fn get_staff_task_flow<'a>(&'a self, id: &'a str) -> Fut<'a, Option<StaffTaskFlow>> {
        Box::pin(async move {
            self.check_record(id, "staff task reference is required")?;
            let suffix = format!("/flows/staff_task/{}", escape(id));
            let reply = self.get_opt(&suffix, &["NOT_FOUND"])?;
            let Some(reply) = reply else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            staff_task_flow_of(&data, id)
                .map(Some)
                .ok_or_else(|| AppsError::Unavailable("malformed staff task flow".into()))
        })
    }

    fn save_staff_task<'a>(
        &'a self,
        input: &'a StaffSave,
        idempotency_key: &'a str,
    ) -> Fut<'a, StaffReceipt> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let sent = staff_save_body(input)?;
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let reply = self.post_inner("/staff-tasks", &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            staff_receipt_of(&data, None, input.expected_version)
                .ok_or_else(|| AppsError::Unavailable("malformed staff task receipt".into()))
        })
    }

    fn update_staff_task<'a>(
        &'a self,
        id: &'a str,
        input: &'a StaffSave,
        idempotency_key: &'a str,
    ) -> Fut<'a, StaffReceipt> {
        Box::pin(async move {
            self.check_record(id, "staff task reference is required")?;
            let sent = staff_save_body(input)?;
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let suffix = format!("/staff-tasks/{}", escape(id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            staff_receipt_of(&data, Some(id), input.expected_version)
                .ok_or_else(|| AppsError::Unavailable("malformed staff task receipt".into()))
        })
    }

    fn revise_staff_task<'a>(
        &'a self,
        id: &'a str,
        input: &'a StaffSave,
        idempotency_key: &'a str,
    ) -> Fut<'a, StaffReceipt> {
        Box::pin(async move {
            self.check_record(id, "staff task reference is required")?;
            let sent = staff_save_body(input)?;
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let suffix = format!("/staff-tasks/{}/revise", escape(id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            staff_receipt_of(&data, Some(id), input.expected_version)
                .ok_or_else(|| AppsError::Unavailable("malformed staff task receipt".into()))
        })
    }

    fn transition_staff_task<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        note: &'a str,
        attachment_set_id: Option<&'a str>,
        idempotency_key: &'a str,
    ) -> Fut<'a, StaffReceipt> {
        Box::pin(async move {
            self.check_record(id, "staff task reference is required")?;
            if !matches!(
                action,
                "submit" | "start" | "save-progress" | "complete" | "approve" | "reject" | "cancel"
            ) {
                return Err(AppsError::Invalid("choose a valid task action".into()));
            }
            staff_version_of(expected_version)?;
            if note.trim().chars().count() > 10_000 {
                return Err(AppsError::Invalid("use a shorter note".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let evidence_ids: Vec<&str> = match attachment_set_id {
                Some(set_id) => {
                    staff_id_of(set_id, "evidence set is required")?;
                    if !matches!(action, "submit" | "save-progress" | "complete") {
                        return Err(AppsError::Invalid(
                            "Attach evidence only when submitting, saving progress, or completing the task."
                                .into(),
                        ));
                    }
                    vec![set_id]
                }
                None => Vec::new(),
            };
            let sent = serde_json::json!({
                "action": action,
                "expectedVersion": expected_version,
                "note": note,
                "attachmentSetIds": evidence_ids,
            })
            .to_string();
            let suffix = format!("/staff-tasks/{}/transition", escape(id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            staff_receipt_of(&data, Some(id), expected_version)
                .ok_or_else(|| AppsError::Unavailable("malformed staff task receipt".into()))
        })
    }

    fn list_task_evidence_sets<'a>(
        &'a self,
        task_id: &'a str,
        expected_version: i64,
    ) -> Fut<'a, Vec<TaskEvidenceSet>> {
        Box::pin(async move {
            self.check_record(task_id, "staff task reference is required")?;
            staff_version_of(expected_version)?;
            let suffix = format!(
                "/attachment-sets?targetType=staff_task&targetId={}&purposeKey=task_evidence&componentKind=action&expectedTargetVersion={}",
                escape(task_id),
                expected_version
            );
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            task_evidence_page_of(&data, task_id, expected_version)
                .ok_or_else(|| AppsError::Unavailable("malformed task evidence".into()))
        })
    }

    fn create_task_evidence_set<'a>(
        &'a self,
        task_id: &'a str,
        task_state: &'a str,
        expected_version: i64,
        idempotency_key: &'a str,
    ) -> Fut<'a, TaskEvidenceSet> {
        Box::pin(async move {
            self.check_record(task_id, "staff task reference is required")?;
            if !staff_state_ok(task_state) {
                return Err(AppsError::Invalid(
                    "reload the task before adding evidence".into(),
                ));
            }
            staff_version_of(expected_version)?;
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid(
                    "a valid posting key is required".into(),
                ));
            }
            let component_ref = format!("task:{task_state}");
            let sent = serde_json::json!({
                "targetType": "staff_task",
                "targetId": task_id,
                "componentKind": "action",
                "componentRef": component_ref.clone(),
                "purposeKey": "task_evidence",
                "expectedTargetVersion": expected_version,
            })
            .to_string();
            let reply = self.post_inner("/attachment-sets", &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            let set = task_evidence_set_of(&data)
                .ok_or_else(|| AppsError::Unavailable("malformed task evidence".into()))?;
            if set.target_type != "staff_task"
                || set.target_id != task_id
                || set.component_kind != "action"
                || set.component_ref.as_deref() != Some(component_ref.as_str())
                || set.purpose_key != "task_evidence"
                || set.expected_target_version != expected_version
            {
                return Err(AppsError::Unavailable("malformed task evidence".into()));
            }
            Ok(set)
        })
    }

    fn reserve_task_evidence_file<'a>(
        &'a self,
        set_id: &'a str,
        filename: &'a str,
        media_type: &'a str,
        bytes: i64,
        idempotency_key: &'a str,
    ) -> Fut<'a, TaskEvidenceReserve> {
        Box::pin(async move {
            staff_id_of(set_id, "evidence set is required")?;
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let filename = filename.trim();
            if filename.is_empty()
                || filename.chars().count() > 255
                || filename.chars().any(char::is_control)
                || !TASK_EVIDENCE_MEDIA_TYPES.contains(&media_type)
                || !(1..=TASK_EVIDENCE_MAX_BYTES).contains(&bytes)
            {
                return Err(AppsError::Invalid(
                    "choose a valid evidence file".into(),
                ));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid(
                    "a valid posting key is required".into(),
                ));
            }
            let sent = serde_json::json!({
                "filename": filename,
                "mediaType": media_type,
                "bytes": bytes,
            })
            .to_string();
            let suffix = format!("/attachment-sets/{}/files", escape(set_id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            task_evidence_reserve_of(&data, &self.slug, &self.base)
                .ok_or_else(|| AppsError::Unavailable("malformed evidence reserve".into()))
        })
    }

    fn complete_task_evidence_upload<'a>(
        &'a self,
        input: &'a TaskEvidenceUpload,
    ) -> Fut<'a, TaskEvidenceReceipt> {
        Box::pin(async move {
            task_evidence_upload_of(input)?;
            let suffix = format!("/uploads/{}/content", escape(&input.upload_id));
            let reply = self.put_upload(&suffix, &input.media_type, &input.bytes)?;
            let data = data_of(&reply.body)?;
            task_evidence_receipt_of(&data, input)
                .ok_or_else(|| AppsError::Unavailable("malformed evidence receipt".into()))
        })
    }

    fn delegate_staff_task<'a>(
        &'a self,
        id: &'a str,
        delegate_user_id: &'a str,
        expires_at: &'a str,
        expected_version: i64,
        reason: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, StaffReceipt> {
        Box::pin(async move {
            self.check_record(id, "staff task reference is required")?;
            staff_user_of(delegate_user_id)?;
            if !staff_time_ok(expires_at) {
                return Err(AppsError::Invalid(
                    "use an ISO-8601 task date with an explicit offset".into(),
                ));
            }
            staff_version_of(expected_version)?;
            if reason.trim().chars().count() < 3 || reason.trim().chars().count() > 2_000 {
                return Err(AppsError::Invalid("write a delegation reason".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "delegateUserId": delegate_user_id,
                "expiresAt": expires_at,
                "expectedVersion": expected_version,
                "reason": reason,
            })
            .to_string();
            let suffix = format!("/staff-tasks/{}/delegate", escape(id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            staff_receipt_of(&data, Some(id), expected_version)
                .ok_or_else(|| AppsError::Unavailable("malformed staff task receipt".into()))
        })
    }

    fn reschedule_staff_task<'a>(
        &'a self,
        id: &'a str,
        due_at: Option<&'a str>,
        expected_version: i64,
        reason: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, StaffReceipt> {
        Box::pin(async move {
            self.check_record(id, "staff task reference is required")?;
            let due = match due_at {
                Some(value) => {
                    let value = value.trim();
                    if !staff_time_ok(value) {
                        return Err(AppsError::Invalid(
                            "use an ISO-8601 task date with an explicit offset, or leave it empty to clear the due date"
                                .into(),
                        ));
                    }
                    Some(value)
                }
                None => None,
            };
            staff_version_of(expected_version)?;
            if reason.trim().chars().count() < 3 || reason.trim().chars().count() > 2_000 {
                return Err(AppsError::Invalid("write a reschedule reason".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "dueAt": due,
                "expectedVersion": expected_version,
                "reason": reason,
            })
            .to_string();
            let suffix = format!("/staff-tasks/{}/reschedule", escape(id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            staff_receipt_of(&data, Some(id), expected_version)
                .ok_or_else(|| AppsError::Unavailable("malformed staff task receipt".into()))
        })
    }

    fn revoke_staff_delegation<'a>(
        &'a self,
        id: &'a str,
        delegation_id: &'a str,
        expected_version: i64,
        reason: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, StaffReceipt> {
        Box::pin(async move {
            self.check_record(id, "staff task reference is required")?;
            staff_id_of(delegation_id, "delegation reference is required")?;
            staff_version_of(expected_version)?;
            if reason.trim().chars().count() < 3 || reason.trim().chars().count() > 2_000 {
                return Err(AppsError::Invalid("write a revocation reason".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "delegationId": delegation_id,
                "expectedVersion": expected_version,
                "reason": reason,
            })
            .to_string();
            let suffix = format!(
                "/staff-tasks/{}/delegate/revoke/{}",
                escape(id),
                escape(delegation_id)
            );
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            staff_receipt_of(&data, Some(id), expected_version)
                .ok_or_else(|| AppsError::Unavailable("malformed staff task receipt".into()))
        })
    }

    fn reassign_staff_task<'a>(
        &'a self,
        id: &'a str,
        assignee_user_id: &'a str,
        expected_version: i64,
        reason: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, StaffReceipt> {
        Box::pin(async move {
            self.check_record(id, "staff task reference is required")?;
            staff_user_of(assignee_user_id)?;
            staff_version_of(expected_version)?;
            if reason.trim().chars().count() < 3 || reason.trim().chars().count() > 2_000 {
                return Err(AppsError::Invalid("write a reassignment reason".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "assigneeUserId": assignee_user_id,
                "expectedVersion": expected_version,
                "reason": reason,
            })
            .to_string();
            let suffix = format!("/staff-tasks/{}/reassign", escape(id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            staff_receipt_of(&data, Some(id), expected_version)
                .ok_or_else(|| AppsError::Unavailable("malformed staff task receipt".into()))
        })
    }

    fn reopen_staff_task<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, StaffReceipt> {
        Box::pin(async move {
            self.check_record(id, "staff task reference is required")?;
            staff_version_of(expected_version)?;
            if reason.trim().chars().count() < 3 || reason.trim().chars().count() > 2_000 {
                return Err(AppsError::Invalid("write a reopening reason".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "expectedVersion": expected_version,
                "reason": reason,
            })
            .to_string();
            let suffix = format!("/staff-tasks/{}/reopen", escape(id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            staff_receipt_of(&data, Some(id), expected_version)
                .ok_or_else(|| AppsError::Unavailable("malformed staff task receipt".into()))
        })
    }

    fn unblock_staff_task<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        reason: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, StaffReceipt> {
        Box::pin(async move {
            self.check_record(id, "staff task reference is required")?;
            staff_version_of(expected_version)?;
            if reason.trim().chars().count() < 3 || reason.trim().chars().count() > 2_000 {
                return Err(AppsError::Invalid("write a resolution reason".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "expectedVersion": expected_version,
                "reason": reason,
            })
            .to_string();
            let suffix = format!("/staff-tasks/{}/unblock", escape(id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            staff_receipt_of(&data, Some(id), expected_version)
                .ok_or_else(|| AppsError::Unavailable("malformed staff task receipt".into()))
        })
    }

    fn set_staff_task_project<'a>(
        &'a self,
        id: &'a str,
        project_id: Option<&'a str>,
        expected_version: i64,
        reason: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, StaffReceipt> {
        Box::pin(async move {
            self.check_record(id, "staff task reference is required")?;
            if let Some(project) = project_id {
                staff_id_of(project, "project reference is required")?;
            }
            staff_version_of(expected_version)?;
            if reason.trim().chars().count() < 3 || reason.trim().chars().count() > 2_000 {
                return Err(AppsError::Invalid("write a project change reason".into()));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "projectId": project_id,
                "expectedVersion": expected_version,
                "reason": reason,
            })
            .to_string();
            let suffix = format!("/staff-tasks/{}/set-project", escape(id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            staff_receipt_of(&data, Some(id), expected_version)
                .ok_or_else(|| AppsError::Unavailable("malformed staff task receipt".into()))
        })
    }

    fn list_conversations<'a>(&'a self) -> Fut<'a, ConversationOverview> {
        Box::pin(async move {
            let reply = self.get("/messaging")?;
            let data = data_of(&reply.body)?;
            let team_rows = data
                .get("teams")
                .and_then(Value::as_array)
                .ok_or_else(|| AppsError::Unavailable("missing message teams".into()))?;
            let room_rows = data
                .get("rooms")
                .and_then(Value::as_array)
                .ok_or_else(|| AppsError::Unavailable("missing message rooms".into()))?;
            if team_rows.len() > 200 || room_rows.len() > 1000 {
                return Err(AppsError::Unavailable("malformed conversation list".into()));
            }
            let (history_access, new_work) = match data.get("purchase") {
                None | Some(Value::Null) => (None, None),
                Some(purchase) => {
                    let history = purchase
                        .get("history")
                        .and_then(Value::as_bool)
                        .ok_or_else(|| {
                            AppsError::Unavailable("malformed conversation access".into())
                        })?;
                    let fresh = purchase
                        .get("newWork")
                        .and_then(Value::as_bool)
                        .ok_or_else(|| {
                            AppsError::Unavailable("malformed conversation access".into())
                        })?;
                    (Some(history), Some(fresh))
                }
            };
            let mut seen_teams = BTreeSet::new();
            let mut teams = Vec::new();
            for row in team_rows {
                let team = msg_team_of(row)
                    .ok_or_else(|| AppsError::Unavailable("malformed message team".into()))?;
                if !seen_teams.insert(team.id.clone()) {
                    return Err(AppsError::Unavailable("malformed message team".into()));
                }
                teams.push(team);
            }
            let mut seen_rooms = BTreeSet::new();
            let mut rooms = Vec::new();
            for row in room_rows {
                let room = msg_room_of(row)
                    .ok_or_else(|| AppsError::Unavailable("malformed conversation".into()))?;
                if !seen_rooms.insert(room.id.clone()) {
                    return Err(AppsError::Unavailable("malformed conversation".into()));
                }
                rooms.push(room);
            }
            Ok(ConversationOverview {
                teams,
                rooms,
                history_access,
                new_work,
            })
        })
    }

    fn list_people<'a>(
        &'a self,
        search: Option<&'a str>,
        team_id: Option<&'a str>,
    ) -> Fut<'a, Vec<MsgPerson>> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let search = search.map(str::trim).filter(|value| !value.is_empty());
            if let Some(value) = search {
                if value.encode_utf16().count() > 160 {
                    return Err(AppsError::Invalid("people search is too long".into()));
                }
            }
            let team_id = team_id.filter(|value| !value.is_empty());
            if let Some(value) = team_id {
                if value.len() > 200
                    || !value
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"-_.:+".contains(&byte))
                {
                    return Err(AppsError::Invalid("a valid team is required".into()));
                }
            }
            let mut suffix = "/messaging/people".to_owned();
            let mut params: Vec<String> = Vec::new();
            if let Some(value) = search {
                params.push(format!("q={}", escape(value)));
            }
            if let Some(value) = team_id {
                params.push(format!("team={}", escape(value)));
            }
            if !params.is_empty() {
                suffix.push('?');
                suffix.push_str(&params.join("&"));
            }
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let rows = data
                .as_array()
                .ok_or_else(|| AppsError::Unavailable("missing people list".into()))?;
            if rows.len() > 100 {
                return Err(AppsError::Unavailable("malformed people list".into()));
            }
            let mut seen = BTreeSet::new();
            let mut people = Vec::new();
            for row in rows {
                let person = msg_person_of(row)
                    .ok_or_else(|| AppsError::Unavailable("malformed person row".into()))?;
                if !seen.insert(person.id.clone()) {
                    return Err(AppsError::Unavailable("malformed person row".into()));
                }
                people.push(person);
            }
            Ok(people)
        })
    }

    fn list_room_messages<'a>(
        &'a self,
        room_id: &'a str,
        before: Option<i64>,
        after: Option<i64>,
    ) -> Fut<'a, Option<ConversationPage>> {
        Box::pin(async move {
            msg_check_id(
                room_id,
                "conversation id is required",
                "a valid conversation is required",
            )?;
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            if before.is_some() && after.is_some() {
                return Err(AppsError::Invalid("choose one message cursor".into()));
            }
            if let Some(seq) = before {
                msg_seq_of(seq)?;
            }
            if let Some(seq) = after {
                msg_seq_of(seq)?;
            }
            let mut suffix = format!("/messaging/rooms/{}/messages?limit=50", escape(room_id));
            if let Some(seq) = before {
                suffix.push_str(&format!("&before={seq}"));
            }
            if let Some(seq) = after {
                suffix.push_str(&format!("&after={seq}"));
            }
            let Some(reply) = self.get_opt(&suffix, &["NOT_FOUND", "ROOM_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let room = msg_room_of(data.get("room").ok_or_else(|| {
                AppsError::Unavailable("missing conversation room".into())
            })?)
            .ok_or_else(|| AppsError::Unavailable("malformed conversation room".into()))?;
            if room.id != room_id {
                return Err(AppsError::Unavailable("malformed conversation room".into()));
            }
            let rows = data
                .get("messages")
                .and_then(Value::as_array)
                .ok_or_else(|| AppsError::Unavailable("missing conversation messages".into()))?;
            if rows.len() > 50 {
                return Err(AppsError::Unavailable("malformed conversation page".into()));
            }
            let has_more = data
                .get("hasMore")
                .and_then(Value::as_bool)
                .ok_or_else(|| AppsError::Unavailable("malformed conversation page".into()))?;
            if has_more && rows.is_empty() {
                return Err(AppsError::Unavailable("malformed conversation page".into()));
            }
            let mut seen = BTreeSet::new();
            let mut messages = Vec::new();
            let mut previous_seq: Option<i64> = None;
            for row in rows {
                let message = msg_message_of(row, room_id)
                    .ok_or_else(|| AppsError::Unavailable("malformed message row".into()))?;
                if !seen.insert(message.id.clone()) {
                    return Err(AppsError::Unavailable("malformed message row".into()));
                }
                if previous_seq.is_some_and(|previous| message.seq <= previous) {
                    return Err(AppsError::Unavailable("malformed message row".into()));
                }
                previous_seq = Some(message.seq);
                messages.push(message);
            }
            Ok(Some(ConversationPage {
                room,
                messages,
                has_more,
            }))
        })
    }

    fn list_room_members<'a>(&'a self, room_id: &'a str) -> Fut<'a, Option<MembersPage>> {
        Box::pin(async move {
            msg_check_id(
                room_id,
                "conversation id is required",
                "a valid conversation is required",
            )?;
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let suffix = format!("/messaging/rooms/{}/members", escape(room_id));
            let Some(reply) = self.get_opt(&suffix, &["CHAT_NOT_FOUND", "NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Self::msg_members_page(&data, room_id, false).map(Some)
        })
    }

    fn list_team_members<'a>(&'a self, team_id: &'a str) -> Fut<'a, Option<MembersPage>> {
        Box::pin(async move {
            msg_check_id(team_id, "team id is required", "a valid team is required")?;
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let suffix = format!("/messaging/teams/{}/members", escape(team_id));
            let Some(reply) = self.get_opt(&suffix, &["CHAT_NOT_FOUND", "NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Self::msg_members_page(&data, team_id, true).map(Some)
        })
    }

    fn list_team_channels<'a>(&'a self, team_id: &'a str) -> Fut<'a, Option<ChannelsPage>> {
        Box::pin(async move {
            msg_check_id(team_id, "team id is required", "a valid team is required")?;
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let suffix = format!("/messaging/teams/{}/channels", escape(team_id));
            let Some(reply) = self.get_opt(&suffix, &["NOT_FOUND", "TEAM_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let team = msg_team_of(data.get("team").ok_or_else(|| {
                AppsError::Unavailable("missing team channels".into())
            })?)
            .ok_or_else(|| AppsError::Unavailable("malformed team".into()))?;
            if team.id != team_id {
                return Err(AppsError::Unavailable("malformed team".into()));
            }
            let rows = data
                .get("channels")
                .and_then(Value::as_array)
                .ok_or_else(|| AppsError::Unavailable("missing team channels".into()))?;
            if rows.len() > 100 {
                return Err(AppsError::Unavailable("malformed channel list".into()));
            }
            let mut seen = BTreeSet::new();
            let mut channels = Vec::new();
            for row in rows {
                let channel = msg_channel_of(row)
                    .ok_or_else(|| AppsError::Unavailable("malformed channel row".into()))?;
                if channel.team_id != team_id || !seen.insert(channel.id.clone()) {
                    return Err(AppsError::Unavailable("malformed channel row".into()));
                }
                channels.push(channel);
            }
            Ok(Some(ChannelsPage { team, channels }))
        })
    }

    fn create_room<'a>(
        &'a self,
        kind: MsgRoomKind,
        name: &'a str,
        members: &'a [String],
        idempotency_key: &'a str,
    ) -> Fut<'a, MsgRoomReceipt> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let name = msg_room_name_of(kind, name)?;
            let members = msg_members_of(members)?;
            if kind == MsgRoomKind::Direct {
                let mut unique = BTreeSet::new();
                let others: Vec<&String> = members
                    .iter()
                    .filter(|member| unique.insert((*member).clone()))
                    .collect();
                if others.len() != 1 {
                    return Err(AppsError::Invalid(
                        "choose one person for a direct chat".into(),
                    ));
                }
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "kind": kind.as_str(),
                "name": name,
                "members": members,
            })
            .to_string();
            let reply = self.post_inner("/messaging/rooms", &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            msg_room_receipt_of(&data, None, 1, "created", Some(0), 0)
                .ok_or_else(|| AppsError::Unavailable("malformed conversation receipt".into()))
        })
    }

    fn send_message<'a>(
        &'a self,
        room_id: &'a str,
        body: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, MsgRoomReceipt> {
        Box::pin(async move {
            msg_check_id(
                room_id,
                "conversation id is required",
                "a valid conversation is required",
            )?;
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let body = msg_body_of(body)?;
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({ "body": body }).to_string();
            let suffix = format!("/messaging/rooms/{}/messages", escape(room_id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            msg_room_receipt_of(&data, None, 1, "sent", None, 1)
                .ok_or_else(|| AppsError::Unavailable("malformed message receipt".into()))
        })
    }

    fn mark_room_read<'a>(
        &'a self,
        room_id: &'a str,
        seq: i64,
        idempotency_key: &'a str,
    ) -> Fut<'a, MsgRoomReceipt> {
        Box::pin(async move {
            msg_check_id(
                room_id,
                "conversation id is required",
                "a valid conversation is required",
            )?;
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let seq = msg_seq_of(seq)?;
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({ "seq": seq }).to_string();
            let suffix = format!("/messaging/rooms/{}/read", escape(room_id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            msg_room_receipt_of(&data, Some(room_id), 1, "read", Some(seq), 0)
                .ok_or_else(|| AppsError::Unavailable("malformed read receipt".into()))
        })
    }

    fn manage_room<'a>(
        &'a self,
        room_id: &'a str,
        name: &'a str,
        members: &'a [String],
        expected_version: i64,
        idempotency_key: &'a str,
    ) -> Fut<'a, MsgRoomReceipt> {
        Box::pin(async move {
            msg_check_id(
                room_id,
                "conversation id is required",
                "a valid conversation is required",
            )?;
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let name = msg_name_of(name, "conversation")?;
            let members = msg_members_of(members)?;
            let expected_version = msg_version_of(expected_version)?;
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "name": name,
                "members": members,
                "expectedVersion": expected_version,
            })
            .to_string();
            let suffix = format!("/messaging/rooms/{}", escape(room_id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            msg_room_receipt_of(
                &data,
                Some(room_id),
                expected_version + 1,
                "updated",
                Some(0),
                0,
            )
            .ok_or_else(|| AppsError::Unavailable("malformed conversation receipt".into()))
        })
    }

    fn create_team<'a>(
        &'a self,
        name: &'a str,
        members: &'a [String],
        idempotency_key: &'a str,
    ) -> Fut<'a, MsgTeamReceipt> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let name = msg_name_of(name, "team")?;
            let members = msg_members_of(members)?;
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "name": name,
                "members": members,
            })
            .to_string();
            let reply = self.post_inner("/messaging/teams", &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            let want_room = format!("general-{idempotency_key}");
            msg_team_receipt_of(&data, None, 1, "created", Some(&want_room))
                .ok_or_else(|| AppsError::Unavailable("malformed team receipt".into()))
        })
    }

    fn create_channel<'a>(
        &'a self,
        team_id: &'a str,
        name: &'a str,
        private: bool,
        members: &'a [String],
        idempotency_key: &'a str,
    ) -> Fut<'a, MsgTeamReceipt> {
        Box::pin(async move {
            msg_check_id(team_id, "team id is required", "a valid team is required")?;
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let name = msg_name_of(name, "channel")?;
            let members = msg_members_of(members)?;
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "name": name,
                "private": private,
                "members": members,
            })
            .to_string();
            let suffix = format!("/messaging/teams/{}/channels", escape(team_id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            msg_team_receipt_of(&data, None, 1, "created", None)
                .ok_or_else(|| AppsError::Unavailable("malformed channel receipt".into()))
        })
    }

    fn manage_team<'a>(
        &'a self,
        team_id: &'a str,
        name: &'a str,
        members: &'a [String],
        expected_version: i64,
        idempotency_key: &'a str,
    ) -> Fut<'a, MsgTeamReceipt> {
        Box::pin(async move {
            msg_check_id(team_id, "team id is required", "a valid team is required")?;
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let name = msg_name_of(name, "team")?;
            let members = msg_members_of(members)?;
            let expected_version = msg_version_of(expected_version)?;
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "name": name,
                "members": members,
                "expectedVersion": expected_version,
            })
            .to_string();
            let suffix = format!("/messaging/teams/{}", escape(team_id));
            let reply = self.post_inner(&suffix, &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            msg_team_receipt_of(
                &data,
                Some(team_id),
                expected_version + 1,
                "updated",
                None,
            )
            .ok_or_else(|| AppsError::Unavailable("malformed team receipt".into()))
        })
    }

    fn list_appointments<'a>(&'a self, query: &'a CalQuery) -> Fut<'a, CalPage> {
        Box::pin(async move {
            let suffix = cal_query_suffix("/calendar/appointments", query)?;
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            cal_page_of(&data, "appointment", "appointments")
        })
    }

    fn list_announcements<'a>(&'a self, query: &'a CalQuery) -> Fut<'a, CalPage> {
        Box::pin(async move {
            let suffix = cal_query_suffix("/calendar/announcements", query)?;
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            cal_page_of(&data, "announcement", "announcements")
        })
    }

    fn list_published_announcements<'a>(&'a self) -> Fut<'a, PublishedAnnouncements> {
        Box::pin(async move {
            let reply = self.get("/calendar/announcements?published=true")?;
            let data = data_of(&reply.body)?;
            let rows = data
                .get("items")
                .and_then(Value::as_array)
                .ok_or_else(|| AppsError::Unavailable("missing published announcements".into()))?;
            if rows.len() > 1000 {
                return Err(AppsError::Unavailable("malformed published announcements".into()));
            }
            let mut seen = BTreeSet::new();
            let mut items = Vec::new();
            for row in rows {
                let item = cal_event_of(row, "announcement", "announcements")
                    .ok_or_else(|| AppsError::Unavailable("malformed published announcement".into()))?;
                if !seen.insert((item.id.clone(), item.occurrence_id.clone())) {
                    return Err(AppsError::Unavailable("malformed published announcement".into()));
                }
                items.push(item);
            }
            let sources = cal_sources_of(&data)?;
            Ok(PublishedAnnouncements { items, sources })
        })
    }

    fn list_calendar_hierarchy<'a>(
        &'a self,
        cursor: i64,
        search: &'a str,
        limit: i64,
    ) -> Fut<'a, CalHierarchy> {
        Box::pin(async move {
            if !(0..=10_000).contains(&cursor) {
                return Err(AppsError::Invalid("choose a valid calendar cursor".into()));
            }
            if !(1..=200).contains(&limit) {
                return Err(AppsError::Invalid("choose a valid calendar limit".into()));
            }
            let search = cal_trim(search);
            if search.encode_utf16().count() > 100 || search.chars().any(char::is_control) {
                return Err(AppsError::Invalid("calendar search is invalid".into()));
            }
            let mut suffix = format!("/calendar/hierarchy?cursor={cursor}&limit={limit}");
            if !search.is_empty() {
                suffix.push_str("&search=");
                suffix.push_str(&escape(search));
            }
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let malformed = || AppsError::Unavailable("malformed calendar hierarchy".into());
            let cap = limit as usize;
            let node_rows = data
                .get("nodes")
                .and_then(Value::as_array)
                .ok_or_else(|| AppsError::Unavailable("missing calendar nodes".into()))?;
            if node_rows.len() > cap {
                return Err(malformed());
            }
            let mut seen_nodes = BTreeSet::new();
            let mut nodes = Vec::new();
            for row in node_rows {
                if !row.is_object() {
                    return Err(malformed());
                }
                let kind = cal_text_of(row, "kind", 80).ok_or_else(malformed)?;
                if kind.is_empty() {
                    return Err(malformed());
                }
                let node = CalNode {
                    id: cal_bounded_id(row, "id").ok_or_else(malformed)?,
                    parent_id: cal_opt_text(row, "parentId", 180).ok_or_else(malformed)?,
                    name: cal_text_of(row, "name", 200).ok_or_else(malformed)?,
                    kind,
                    branch_id: cal_opt_text(row, "branchId", 180).ok_or_else(malformed)?,
                    in_scope: cal_opt_bool(row, "inScope").ok_or_else(malformed)?,
                };
                if !seen_nodes.insert(node.id.clone()) {
                    return Err(malformed());
                }
                nodes.push(node);
            }
            let people_rows = data
                .get("people")
                .and_then(Value::as_array)
                .ok_or_else(|| AppsError::Unavailable("missing calendar people".into()))?;
            if people_rows.len() > cap {
                return Err(malformed());
            }
            let mut seen_people = BTreeSet::new();
            let mut people = Vec::new();
            for row in people_rows {
                if !row.is_object() {
                    return Err(malformed());
                }
                let person = CalPerson {
                    id: cal_bounded_id(row, "id").ok_or_else(malformed)?,
                    name: cal_text_of(row, "name", 200).ok_or_else(malformed)?,
                    user_id: cal_opt_text(row, "userId", 180).ok_or_else(malformed)?,
                    department_id: cal_opt_text(row, "departmentId", 180).ok_or_else(malformed)?,
                    branch_id: cal_opt_text(row, "branchId", 180).ok_or_else(malformed)?,
                    manager_id: cal_opt_text(row, "managerId", 180).ok_or_else(malformed)?,
                    status: cal_text_of(row, "status", 80).ok_or_else(malformed)?,
                };
                if !seen_people.insert(person.id.clone()) {
                    return Err(malformed());
                }
                people.push(person);
            }
            let next_cursor = match data.get("nextCursor") {
                None | Some(Value::Null) => None,
                Some(value) => match value.as_i64() {
                    Some(number) if (0..=10_000).contains(&number) => Some(number),
                    _ => return Err(malformed()),
                },
            };
            Ok(CalHierarchy {
                nodes,
                people,
                next_cursor,
                self_person_id: cal_opt_text(&data, "selfPersonId", 180).ok_or_else(malformed)?,
            })
        })
    }

    fn create_announcement<'a>(
        &'a self,
        audience_id: &'a str,
        title: &'a str,
        content: &'a str,
        start_date: &'a str,
        end_date: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, CalReceipt> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let (audience_id, title, content, start_date, end_date) =
                cal_announcement_draft(audience_id, title, content, start_date, end_date)?;
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "action": "announcement.save",
                "audienceId": audience_id,
                "title": title,
                "content": content,
                "startDate": start_date,
                "endDate": end_date,
            })
            .to_string();
            let reply = self.post_inner("/calendar/announcements", &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            cal_receipt_of(&data, None, 1, &["draft"])
                .ok_or_else(|| AppsError::Unavailable("malformed calendar receipt".into()))
        })
    }

    fn update_announcement<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        want_status: CalAnnouncementStatus,
        audience_id: &'a str,
        title: &'a str,
        content: &'a str,
        start_date: &'a str,
        end_date: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, CalReceipt> {
        Box::pin(async move {
            cal_ref_ok(&self.slug, id)?;
            let expected_version = cal_version_of(expected_version)?;
            let (audience_id, title, content, start_date, end_date) =
                cal_announcement_draft(audience_id, title, content, start_date, end_date)?;
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "action": "announcement.save",
                "id": id,
                "expectedVersion": expected_version,
                "audienceId": audience_id,
                "title": title,
                "content": content,
                "startDate": start_date,
                "endDate": end_date,
            })
            .to_string();
            let reply = self.post_inner("/calendar/announcements", &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            cal_receipt_of(&data, Some(id), expected_version + 1, &[want_status.as_str()])
                .ok_or_else(|| AppsError::Unavailable("malformed calendar receipt".into()))
        })
    }

    fn set_announcement_status<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        status: CalAnnouncementStatus,
        idempotency_key: &'a str,
    ) -> Fut<'a, CalReceipt> {
        Box::pin(async move {
            cal_ref_ok(&self.slug, id)?;
            let expected_version = cal_version_of(expected_version)?;
            if status == CalAnnouncementStatus::Draft {
                return Err(AppsError::Invalid(
                    "a valid announcement status is required".into(),
                ));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "action": "announcement.status",
                "id": id,
                "expectedVersion": expected_version,
                "status": status.as_str(),
            })
            .to_string();
            let reply = self.post_inner("/calendar/announcements", &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            cal_receipt_of(&data, Some(id), expected_version + 1, &[status.as_str()])
                .ok_or_else(|| AppsError::Unavailable("malformed calendar receipt".into()))
        })
    }

    fn reschedule_announcement<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        want_status: CalAnnouncementStatus,
        start_date: &'a str,
        end_date: &'a str,
        idempotency_key: &'a str,
    ) -> Fut<'a, CalReceipt> {
        Box::pin(async move {
            cal_ref_ok(&self.slug, id)?;
            let expected_version = cal_version_of(expected_version)?;
            if want_status == CalAnnouncementStatus::Withdrawn {
                return Err(AppsError::Invalid(
                    "a valid announcement status is required".into(),
                ));
            }
            if !cal_date_ok(start_date) || !cal_date_ok(end_date) || end_date < start_date {
                return Err(AppsError::Invalid(
                    "choose a valid announcement date range".into(),
                ));
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "action": "announcement.reschedule",
                "id": id,
                "expectedVersion": expected_version,
                "startDate": start_date,
                "endDate": end_date,
            })
            .to_string();
            let reply = self.post_inner("/calendar/announcements", &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            cal_receipt_of(&data, Some(id), expected_version + 1, &[want_status.as_str()])
                .ok_or_else(|| AppsError::Unavailable("malformed calendar receipt".into()))
        })
    }

    fn create_appointment<'a>(
        &'a self,
        draft: &'a CalAppointmentDraft,
        idempotency_key: &'a str,
    ) -> Fut<'a, CalReceipt> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(AppsError::Invalid("holding slug is required".into()));
            }
            let sent = cal_appointment_body(draft, None, None)?;
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let reply = self.post_inner("/calendar/appointments", &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            cal_receipt_of(&data, None, 1, &["scheduled"])
                .ok_or_else(|| AppsError::Unavailable("malformed calendar receipt".into()))
        })
    }

    fn update_appointment<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        draft: &'a CalAppointmentDraft,
        idempotency_key: &'a str,
    ) -> Fut<'a, CalReceipt> {
        Box::pin(async move {
            cal_ref_ok(&self.slug, id)?;
            let expected_version = cal_version_of(expected_version)?;
            let sent = cal_appointment_body(draft, Some(id), Some(expected_version))?;
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let reply = self.post_inner("/calendar/appointments", &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            cal_receipt_of(&data, Some(id), expected_version + 1, &["scheduled"])
                .ok_or_else(|| AppsError::Unavailable("malformed calendar receipt".into()))
        })
    }

    fn reschedule_appointment<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        want_status: &'a str,
        start_local: &'a str,
        end_local: &'a str,
        timezone: &'a str,
        occurrence_id: Option<&'a str>,
        scope: Option<CalScope>,
        idempotency_key: &'a str,
    ) -> Fut<'a, CalReceipt> {
        Box::pin(async move {
            cal_ref_ok(&self.slug, id)?;
            let expected_version = cal_version_of(expected_version)?;
            if !CAL_APPOINTMENT_STATUSES.contains(&want_status) {
                return Err(AppsError::Invalid(
                    "a valid appointment status is required".into(),
                ));
            }
            if !cal_local_ok(start_local) || !cal_local_ok(end_local) || end_local <= start_local {
                return Err(AppsError::Invalid("choose a valid start and end".into()));
            }
            if !cal_tz_ok(timezone) {
                return Err(AppsError::Invalid("choose an IANA timezone".into()));
            }
            if let Some(occurrence) = occurrence_id {
                if !cal_local_ok(occurrence) {
                    return Err(AppsError::Invalid(
                        "a valid appointment occurrence is required".into(),
                    ));
                }
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let mut body = serde_json::json!({
                "action": "appointment.reschedule",
                "id": id,
                "expectedVersion": expected_version,
                "startLocal": start_local,
                "endLocal": end_local,
                "timezone": timezone,
            });
            if let Some(occurrence) = occurrence_id {
                body["occurrenceId"] = serde_json::json!(occurrence);
            }
            if let Some(scope) = scope {
                body["scope"] = serde_json::json!(scope.as_str());
            }
            let reply = self.post_inner(
                "/calendar/appointments",
                &body.to_string(),
                idempotency_key,
                true,
            )?;
            let data = data_of(&reply.body)?;
            cal_receipt_of(&data, Some(id), expected_version + 1, &[want_status])
                .ok_or_else(|| AppsError::Unavailable("malformed calendar receipt".into()))
        })
    }

    fn set_appointment_status<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        status: CalAppointmentStatus,
        occurrence_id: Option<&'a str>,
        scope: Option<CalScope>,
        idempotency_key: &'a str,
    ) -> Fut<'a, CalReceipt> {
        Box::pin(async move {
            cal_ref_ok(&self.slug, id)?;
            let expected_version = cal_version_of(expected_version)?;
            if let Some(occurrence) = occurrence_id {
                if !cal_local_ok(occurrence) {
                    return Err(AppsError::Invalid(
                        "a valid appointment occurrence is required".into(),
                    ));
                }
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let mut body = serde_json::json!({
                "action": "appointment.status",
                "id": id,
                "expectedVersion": expected_version,
                "status": status.as_str(),
            });
            if let Some(occurrence) = occurrence_id {
                body["occurrenceId"] = serde_json::json!(occurrence);
            }
            if let Some(scope) = scope {
                body["scope"] = serde_json::json!(scope.as_str());
            }
            let reply = self.post_inner(
                "/calendar/appointments",
                &body.to_string(),
                idempotency_key,
                true,
            )?;
            let data = data_of(&reply.body)?;
            let allowed: &[&str] = match scope {
                Some(CalScope::Single) | Some(CalScope::Future) => {
                    if status.as_str() == "scheduled" {
                        &["scheduled"]
                    } else {
                        &[status.as_str(), "scheduled"]
                    }
                }
                _ => &[status.as_str()],
            };
            cal_receipt_of(&data, Some(id), expected_version + 1, allowed)
                .ok_or_else(|| AppsError::Unavailable("malformed calendar receipt".into()))
        })
    }

    fn respond_appointment<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        response: CalResponse,
        occurrence_id: Option<&'a str>,
        scope: CalScope,
        idempotency_key: &'a str,
    ) -> Fut<'a, CalReceipt> {
        Box::pin(async move {
            cal_ref_ok(&self.slug, id)?;
            let expected_version = cal_version_of(expected_version)?;
            if scope == CalScope::Future {
                return Err(AppsError::Invalid("a valid response scope is required".into()));
            }
            if let Some(occurrence) = occurrence_id {
                if !cal_local_ok(occurrence) {
                    return Err(AppsError::Invalid(
                        "a valid appointment occurrence is required".into(),
                    ));
                }
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let mut body = serde_json::json!({
                "action": "appointment.respond",
                "id": id,
                "expectedVersion": expected_version,
                "response": response.as_str(),
                "scope": scope.as_str(),
            });
            if let Some(occurrence) = occurrence_id {
                body["occurrenceId"] = serde_json::json!(occurrence);
            }
            let reply = self.post_inner(
                "/calendar/appointments",
                &body.to_string(),
                idempotency_key,
                true,
            )?;
            let data = data_of(&reply.body)?;
            cal_receipt_of(&data, Some(id), expected_version + 1, &CAL_APPOINTMENT_STATUSES)
                .ok_or_else(|| AppsError::Unavailable("malformed calendar receipt".into()))
        })
    }

    fn set_appointment_reminder<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        minutes: Option<i64>,
        idempotency_key: &'a str,
    ) -> Fut<'a, CalReceipt> {
        Box::pin(async move {
            cal_ref_ok(&self.slug, id)?;
            let expected_version = cal_version_of(expected_version)?;
            if let Some(minutes) = minutes {
                if !(0..=10080).contains(&minutes) {
                    return Err(AppsError::Invalid(
                        "choose a reminder between 0 and 10080 minutes".into(),
                    ));
                }
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid("a valid posting key is required".into()));
            }
            let sent = serde_json::json!({
                "action": "appointment.reminder.set",
                "id": id,
                "expectedVersion": expected_version,
                "minutes": minutes,
            })
            .to_string();
            let reply = self.post_inner("/calendar/appointments", &sent, idempotency_key, true)?;
            let data = data_of(&reply.body)?;
            cal_receipt_of(&data, Some(id), expected_version + 1, &CAL_APPOINTMENT_STATUSES)
                .ok_or_else(|| AppsError::Unavailable("malformed calendar receipt".into()))
        })
    }

    fn submit_menu<'a>(
        &'a self,
        menu_id: &'a str,
        expected_version: i64,
        values: &'a BTreeMap<String, Value>,
        idempotency_key: &'a str,
    ) -> Fut<'a, SubmittedMenu> {
        Box::pin(async move {
            check_menu_ref(&self.slug, menu_id)?;
            if expected_version < 1 {
                return Err(AppsError::Invalid(
                    "published menu version is required".into(),
                ));
            }
            if values.len() > 100 {
                return Err(AppsError::Invalid("too many submitted fields".into()));
            }
            for (name, value) in values {
                if !identifier_ok(name) || !submitted_value_ok(value) {
                    return Err(AppsError::Invalid("invalid submitted field".into()));
                }
            }
            if !key_ok(idempotency_key) {
                return Err(AppsError::Invalid(
                    "a valid submission key is required".into(),
                ));
            }
            let body = serde_json::json!({
                "expectedVersion": expected_version,
                "values": Value::Object(
                    values.iter().map(|(name, value)| (name.clone(), value.clone())).collect(),
                ),
            })
            .to_string();
            let suffix = format!("/agent/supplementary-menus/{}/submissions", escape(menu_id));
            let reply = self.post(&suffix, &body, idempotency_key)?;
            let data = data_of(&reply.body)?;
            submitted_of(&data, menu_id, expected_version)
                .ok_or_else(|| AppsError::Unavailable("malformed submission receipt".into()))
        })
    }
}

#[cfg(test)]
mod menu_tests {
    use super::*;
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

    fn definition(state: &str) -> String {
        format!(
            r#"{{"data":{{"definition":{{"id":"shift-record","companyId":"company","title":"Shift record","version":2,"state":"{state}","storage":{{"collection":"ext_shift_records"}},"fields":[{{"name":"note","label":"Note","kind":"text","required":true,"validation":{{"minLength":2,"maxLength":9}},"extensionField":"shift.note"}},{{"name":"hours","label":"Hours","kind":"number","required":false,"validation":{{"minValue":0}},"default":4,"extensionField":"shift.hours"}}]}}}}}}"#
        )
    }

    #[test]
    fn published_menu_parses_and_rejects_non_published_state() {
        let ok = Stub::new(vec![reply(200, &definition("published"))]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], ok);
        let menu = run(port.get_published_menu("shift-record"))
            .expect("published menu")
            .expect("menu present");
        assert_eq!(menu.id, "shift-record");
        assert_eq!(menu.version, 2);
        assert_eq!(menu.collection, "ext_shift_records");
        assert_eq!(menu.fields.len(), 2);
        assert_eq!(menu.fields[0].kind, MenuFieldKind::Text);
        assert_eq!(menu.fields[0].min_length, Some(2));
        assert_eq!(menu.fields[1].default, Some(Value::from(4)));

        let draft = Stub::new(vec![reply(200, &definition("draft"))]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], draft);
        assert_eq!(
            run(port.get_published_menu("shift-record")),
            Err(AppsError::Unavailable("malformed published menu".into()))
        );
    }

    #[test]
    fn scope_stamp_tracks_slug_and_context() {
        let plain = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]));
        assert_eq!(plain.scope_stamp(), "4:acme|0|");
        let other_slug = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "northstar",
            vec![],
            Stub::new(vec![]),
        );
        assert_eq!(other_slug.scope_stamp(), "9:northstar|0|");
        let ctx = Context::new("company", "assign", 3, 1, None, None).expect("valid context");
        let with_ctx =
            HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]))
                .with_context(ctx);
        assert_ne!(with_ctx.scope_stamp(), plain.scope_stamp());
        let ctx2 = Context::new("company", "assign", 4, 1, None, None).expect("valid context");
        let newer = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]))
            .with_context(ctx2);
        assert_ne!(newer.scope_stamp(), with_ctx.scope_stamp());
    }

    #[test]
    fn staff_beta_defaults_off_and_joins_scope_stamp() {
        let plain = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]));
        assert!(!plain.staff_beta());
        assert_eq!(plain.scope_stamp(), "4:acme|0|");
        let beta = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]))
            .with_beta(true);
        assert!(beta.staff_beta());
        assert_ne!(beta.scope_stamp(), plain.scope_stamp());
        let still_plain =
            HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]))
                .with_beta(false);
        assert!(!still_plain.staff_beta());
        assert_eq!(still_plain.scope_stamp(), plain.scope_stamp());
    }

    #[test]
    fn scope_stamp_tracks_actor_module_destination_and_proof() {
        let ctx = || Context::new("company", "assign", 3, 1, None, None).expect("valid context");
        let build = |context: Context, user: Option<&str>| {
            let port =
                HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]))
                    .with_context(context);
            match user {
                Some(user) => port.with_context_user(user),
                None => port,
            }
        };
        let first = build(ctx(), Some("user-1"));
        assert_eq!(
            first.scope_stamp(),
            build(ctx(), Some("user-1")).scope_stamp()
        );
        assert_ne!(
            first.scope_stamp(),
            build(ctx(), Some("user-2")).scope_stamp()
        );
        assert_ne!(first.scope_stamp(), build(ctx(), None).scope_stamp());
        assert_ne!(
            first.scope_stamp(),
            build(ctx().with_module("ops"), Some("user-1")).scope_stamp()
        );
        assert_ne!(
            first.scope_stamp(),
            build(ctx().with_destination("desk"), Some("user-1")).scope_stamp()
        );
        assert_ne!(
            first.scope_stamp(),
            build(ctx().with_proof("proof"), Some("user-1")).scope_stamp()
        );
        let plain = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]));
        let actor_only = plain.with_context_user("user-1");
        assert_ne!(actor_only.scope_stamp(), "4:acme|0|");
    }

    #[test]
    fn scope_stamp_tracks_plain_requested_company() {
        let build = |headers: Vec<(String, String)>| {
            HttpAppsPort::new("http://127.0.0.1:4100", "acme", headers, Stub::new(vec![]))
        };
        let selector = |value: &str| {
            vec![(
                "x-erpx-requested-company".to_owned(),
                value.to_owned(),
            )]
        };
        assert_eq!(build(vec![]).scope_stamp(), "4:acme|0|");
        assert!(build(selector("co-1"))
            .send_headers()
            .iter()
            .all(|(name, _)| !name.eq_ignore_ascii_case("x-erpx-requested-company")));
        assert_eq!(build(selector("co-1")).scope_stamp(), "4:acme|0|");
        assert_eq!(
            build(selector("co-1")).scope_stamp(),
            build(selector("co-2")).scope_stamp()
        );
        assert_eq!(
            build(vec![("authorization".to_owned(), "Bearer secret".to_owned())])
                .scope_stamp(),
            "4:acme|0|"
        );
        assert_eq!(build(selector("bad\u{1}co")).scope_stamp(), "4:acme|0|");
        assert_eq!(build(selector("")).scope_stamp(), "4:acme|0|");
        let mut duplicated = selector("co-1");
        duplicated.extend(selector("co-2"));
        assert_eq!(build(duplicated).scope_stamp(), "4:acme|0|");
        assert_eq!(
            build(selector("co-1"))
                .with_context_user("user-1")
                .scope_stamp(),
            build(vec![])
                .with_context_user("user-1")
                .scope_stamp()
        );
        let framed_slug = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "4:acme|0|",
            vec![],
            Stub::new(vec![]),
        );
        assert_eq!(framed_slug.scope_stamp(), "9:4:acme|0||0|");
        assert_ne!(framed_slug.scope_stamp(), build(vec![]).scope_stamp());
        let colliding_slug = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "x|1|1:a;",
            vec![],
            Stub::new(vec![]),
        );
        let colliding_selector = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "x",
            selector("a"),
            Stub::new(vec![]),
        );
        assert_eq!(colliding_slug.scope_stamp(), "8:x|1|1:a;|0|");
        assert_eq!(colliding_selector.scope_stamp(), "1:x|0|");
        assert_ne!(
            colliding_slug.scope_stamp(),
            colliding_selector.scope_stamp()
        );
    }

    #[test]
    fn published_menu_keeps_audience_and_marks_gated_fields_not_visible() {
        let body = r#"{"data":{"definition":{"id":"shift-record","companyId":"company","title":"Shift record","version":2,"state":"published","storage":{"collection":"ext_shift_records"},"fields":[{"name":"note","label":"Note","kind":"text","required":true,"extensionField":"shift.note"},{"name":"pay_band","label":"Pay band","kind":"money","required":true,"audience":["managers"],"default":900,"extensionField":"shift.pay_band"}]}}}"#;
        let stub = Stub::new(vec![reply(200, body)]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let menu = run(port.get_published_menu("shift-record"))
            .expect("published menu")
            .expect("menu present");
        assert!(menu.fields[0].audience.is_empty());
        assert!(menu.fields[0].visible());
        assert_eq!(menu.fields[1].audience, vec!["managers".to_owned()]);
        assert!(!menu.fields[1].visible());
        assert_eq!(menu.visible_fields().len(), 1);
        assert_eq!(menu.visible_fields()[0].name, "note");
        assert!(menu.submit_blocked());
    }

    #[test]
    fn published_not_found_is_none_and_bad_ref_is_invalid() {
        let stub = Stub::new(vec![reply(
            404,
            r#"{"error":{"code":"MENU_PUBLISHED_NOT_FOUND","message":"No published supplementary menu exists for this menu."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(run(port.get_published_menu("missing")), Ok(None));
        assert_eq!(
            run(port.get_published_menu("bad\nref")),
            Err(AppsError::Invalid("menu reference is required".into()))
        );
    }

    #[test]
    fn published_list_parses_items_cursor_and_url() {
        let first = r#"{"data":{"items":[{"id":"shift-record","title":"Shift record","version":2,"companyId":"hidden-company","fields":[{"name":"note"}]},{"id":"leave-record","title":"Leave record","version":1}],"nextCursor":"cur:2"}}"#;
        let second = r#"{"data":{"items":[],"nextCursor":null}}"#;
        let stub = Stub::new(vec![reply(200, first), reply(200, second)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let page = run(port.list_published_menus(Some("cur:1"))).expect("published list");
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].id, "shift-record");
        assert_eq!(page.items[0].title, "Shift record");
        assert_eq!(page.items[0].version, 2);
        assert_eq!(page.items[1].id, "leave-record");
        assert_eq!(page.next_cursor, Some("cur:2".to_owned()));
        let end = run(port.list_published_menus(None)).expect("published list end");
        assert!(end.items.is_empty());
        assert_eq!(end.next_cursor, None);
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 2);
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/agent/supplementary-menus/published?cursor=cur%3A1"
        );
        assert_eq!(
            logged[1].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/agent/supplementary-menus/published"
        );
    }

    #[test]
    fn published_list_rejects_bad_rows_cursors_dupes_and_maps_errors() {
        let bad_version = r#"{"data":{"items":[{"id":"shift-record","title":"Shift record","version":0}],"nextCursor":null}}"#;
        let port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(200, bad_version)]),
        );
        assert_eq!(
            run(port.list_published_menus(None)),
            Err(AppsError::Unavailable(
                "malformed published menu row".into()
            ))
        );
        let dupes = r#"{"data":{"items":[{"id":"shift-record","title":"Shift record","version":2},{"id":"shift-record","title":"Shift record","version":2}],"nextCursor":null}}"#;
        let port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(200, dupes)]),
        );
        assert_eq!(
            run(port.list_published_menus(None)),
            Err(AppsError::Unavailable(
                "malformed published menu row".into()
            ))
        );
        let bad_cursor = r#"{"data":{"items":[],"nextCursor":""}}"#;
        let port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(200, bad_cursor)]),
        );
        assert_eq!(
            run(port.list_published_menus(None)),
            Err(AppsError::Unavailable(
                "malformed published menu cursor".into()
            ))
        );
        let bad_page = r#"{"data":{"items":[],"nextCursor":null,"hasMore":true}}"#;
        let port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(200, bad_page)]),
        );
        assert_eq!(
            run(port.list_published_menus(None)),
            Err(AppsError::Unavailable(
                "malformed published menu page".into()
            ))
        );
        let denied = Stub::new(vec![reply(
            401,
            r#"{"error":{"code":"UNAUTHORIZED","message":"no"}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], denied);
        assert_eq!(
            run(port.list_published_menus(None)),
            Err(AppsError::Unauthorized)
        );
        let gated = Stub::new(vec![reply(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], gated);
        assert_eq!(
            run(port.list_published_menus(None)),
            Err(AppsError::NotFound)
        );
        let slugless = Stub::new(vec![]);
        let calls = slugless.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "", vec![], slugless);
        assert_eq!(
            run(port.list_published_menus(None)),
            Err(AppsError::Invalid("holding slug is required".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn published_workspace_pages_parse_pages_and_reject_malformed() {
        let body = r#"{"data":{"menuVersion":2,"pageId":"page-main","document":{"id":"workspace-shift","title":"Shift workspace","version":1,"pages":[{"id":"page-main","title":"Main","route":"ext/shift-record","nodes":[]},{"id":"page-extra","title":"Extra","route":"ext/shift-extra","nodes":[]}]}}}"#;
        let stub = Stub::new(vec![reply(200, body)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let pages = run(port.published_workspace_pages("shift-record"))
            .expect("published workspace pages");
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].menu_id, "shift-record");
        assert_eq!(pages[0].id, "page-main");
        assert_eq!(pages[0].title, "Main");
        assert_eq!(pages[0].route, "ext/shift-record");
        assert!(pages[0].approved);
        assert_eq!(pages[1].id, "page-extra");
        assert_eq!(pages[1].route, "ext/shift-extra");
        assert!(pages[1].approved);
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/agent/supplementary-menus/shift-record/published/workspace"
        );
        drop(logged);
        let malformed = AppsError::Unavailable("malformed published workspace".into());
        let missing_page = r#"{"data":{"menuVersion":2,"pageId":"page-gone","document":{"id":"workspace-shift","title":"Shift workspace","version":1,"pages":[{"id":"page-main","title":"Main","route":"ext/shift-record","nodes":[]}]}}}"#;
        let port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(200, missing_page)]),
        );
        assert_eq!(run(port.published_workspace_pages("shift-record")), Err(malformed.clone()));
        let traversal = r#"{"data":{"menuVersion":1,"pageId":"page-main","document":{"id":"workspace-shift","title":"Shift workspace","version":1,"pages":[{"id":"page-main","title":"Main","route":"../secret","nodes":[]}]}}}"#;
        let port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(200, traversal)]),
        );
        assert_eq!(run(port.published_workspace_pages("shift-record")), Err(malformed));
        let hidden = Stub::new(vec![reply(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], hidden);
        assert_eq!(
            run(port.published_workspace_pages("shift-record")),
            Err(AppsError::NotFound)
        );
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]));
        assert_eq!(
            run(port.published_workspace_pages("bad\nref")),
            Err(AppsError::Invalid("menu reference is required".into()))
        );
    }

    #[test]
    fn published_workspace_pages_reject_malformed_rows_and_keep_supported_routes() {
        let malformed = AppsError::Unavailable("malformed published workspace".into());
        let fetch = |body: &str| {
            let port = HttpAppsPort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![],
                Stub::new(vec![reply(200, body)]),
            );
            run(port.published_workspace_pages("shift-record"))
        };
        let padded = r#"{"data":{"menuVersion":1,"pageId":"page-main","document":{"id":"workspace-shift","title":"Shift workspace","version":1,"pages":[{"id":"page-main","title":" Main","route":"ext/shift-record","nodes":[]}]}}}"#;
        assert_eq!(fetch(padded), Err(malformed.clone()));
        let double_slash = r#"{"data":{"menuVersion":1,"pageId":"page-main","document":{"id":"workspace-shift","title":"Shift workspace","version":1,"pages":[{"id":"page-main","title":"Main","route":"ext//shift-record","nodes":[]}]}}}"#;
        assert_eq!(fetch(double_slash), Err(malformed.clone()));
        let encoded = r#"{"data":{"menuVersion":1,"pageId":"page-main","document":{"id":"workspace-shift","title":"Shift workspace","version":1,"pages":[{"id":"page-main","title":"Main","route":"ext/%2e%2e/secret","nodes":[]}]}}}"#;
        assert_eq!(fetch(encoded), Err(malformed.clone()));
        let stale_doc = r#"{"data":{"menuVersion":1,"pageId":"page-main","document":{"id":"workspace-shift","title":"Shift workspace","version":0,"pages":[{"id":"page-main","title":"Main","route":"ext/shift-record","nodes":[]}]}}}"#;
        assert_eq!(fetch(stale_doc), Err(malformed.clone()));
        let query_route = r#"{"data":{"menuVersion":1,"pageId":"page-main","document":{"id":"workspace-shift","title":"Shift workspace","version":1,"pages":[{"id":"page-main","title":"Main","route":"ext/shift-record?tab=main","nodes":[]}]}}}"#;
        let pages = fetch(query_route).expect("query route stays supported");
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].route, "ext/shift-record?tab=main");
        assert!(pages[0].approved);
        let leading = r#"{"data":{"menuVersion":1,"pageId":"page-main","document":{"id":"workspace-shift","title":"Shift workspace","version":1,"pages":[{"id":"page-main","title":"Main","route":"/ext/shift-record","nodes":[]}]}}}"#;
        let pages = fetch(leading).expect("leading slash route stays supported");
        assert_eq!(pages[0].route, "/ext/shift-record");
    }

    #[test]
    fn submit_posts_typed_values_with_key_and_checks_receipt() {
        let stub = Stub::new(vec![reply(
            200,
            r#"{"data":{"menuId":"shift-record","companyId":"company","version":2,"collection":"ext_shift_records","values":{"note":"ok"},"extensionValues":{"shift.note":"ok"}}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let mut values = BTreeMap::new();
        values.insert("note".to_owned(), Value::String("ok".to_owned()));
        let done = run(port.submit_menu("shift-record", 2, &values, "key-00000001"))
            .expect("submission receipt");
        assert_eq!(done.version, 2);
        assert_eq!(done.collection, "ext_shift_records");
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(logged[0].0, "POST");
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/agent/supplementary-menus/shift-record/submissions"
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "idempotency-key" && value == "key-00000001")
                .count(),
            1
        );
        let body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(body["expectedVersion"], 2);
        assert_eq!(body["values"]["note"], "ok");
    }

    #[test]
    fn post_inner_rejects_empty_and_invalid_keys_without_sending() {
        let stub = Stub::new(vec![reply(200, r#"{"data":{}}"#)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("idempotency-key".to_owned(), "stale-key-0001".to_owned())],
            stub,
        );
        assert_eq!(
            port.post_inner("/feed", "{}", "", true).err(),
            Some(AppsError::Invalid("a valid posting key is required".into()))
        );
        assert_eq!(
            port.post_inner("/feed", "{}", "bad key!", true).err(),
            Some(AppsError::Invalid("a valid posting key is required".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
        assert_eq!(
            port.post_inner("/feed", "{}", "key-00000001", true)
                .expect("valid key posts")
                .status,
            200
        );
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                .map(|(_, value)| value.as_str())
                .collect::<Vec<_>>(),
            vec!["key-00000001"]
        );
    }

    #[test]
    fn submit_maps_conflict_and_unavailable_without_success() {
        let conflict = Stub::new(vec![reply(
            409,
            r#"{"error":{"code":"MENU_SUBMISSION_VERSION_MISMATCH","message":"Submit only against the current published supplementary menu version."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], conflict);
        let values = BTreeMap::new();
        assert!(matches!(
            run(port.submit_menu("shift-record", 2, &values, "key-00000001")),
            Err(AppsError::Conflict(_))
        ));

        let down = Stub::new(vec![reply(
            503,
            r#"{"error":{"code":"MENU_SUBMISSION_PERSISTENCE_UNAVAILABLE","message":"Supplementary menu form submission persistence is unavailable."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], down);
        assert!(matches!(
            run(port.submit_menu("shift-record", 2, &values, "key-00000001")),
            Err(AppsError::Unavailable(_))
        ));

        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]));
        assert_eq!(
            run(port.submit_menu("shift-record", 0, &values, "key-00000001")),
            Err(AppsError::Invalid(
                "published menu version is required".into()
            ))
        );
    }

    #[test]
    fn published_menu_rejects_core_bindings_and_bad_read_audiences() {
        let bodies = [
            r#"{"data":{"definition":{"id":"shift-record","companyId":"company","title":"Shift record","version":2,"state":"published","storage":{"collection":"ext.core"},"fields":[{"name":"note","label":"Note","kind":"text","extensionField":"shift.note"}]}}}"#,
            r#"{"data":{"definition":{"id":"shift-record","companyId":"company","title":"Shift record","version":2,"state":"published","storage":{"collection":"ext_shift_records"},"fields":[{"name":"note","label":"Note","kind":"text","extensionField":"shift.core"}]}}}"#,
            r#"{"data":{"definition":{"id":"shift-record","companyId":"company","title":"Shift record","version":2,"state":"published","storage":{"collection":"ext_shift_records"},"fields":[{"name":"note","label":"Note","kind":"text","readAudience":["managers","managers"],"extensionField":"shift.note"}]}}}"#,
            r#"{"data":{"definition":{"id":"shift-record","companyId":"company","title":"Shift record","version":2,"state":"published","storage":{"collection":"ext_shift_records"},"fields":[{"name":"note","label":"Note","kind":"text","exportAudience":"managers","extensionField":"shift.note"}]}}}"#,
        ];
        for body in bodies {
            let port = HttpAppsPort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![],
                Stub::new(vec![reply(200, body)]),
            );
            assert_eq!(
                run(port.get_published_menu("shift-record")),
                Err(AppsError::Unavailable("malformed published menu".into()))
            );
        }
        let good = r#"{"data":{"definition":{"id":"shift-record","companyId":"company","title":"Shift record","version":2,"state":"published","storage":{"collection":"ext_shift_records"},"fields":[{"name":"note","label":"Note","kind":"text","readAudience":["managers"],"exportAudience":["managers"],"extensionField":"shift.note"}]}}}"#;
        let port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(200, good)]),
        );
        assert!(
            run(port.get_published_menu("shift-record"))
                .expect("published menu")
                .is_some()
        );
    }

    #[test]
    fn submit_rejects_invalid_names_and_values_without_sending() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let mut bad_name = BTreeMap::new();
        bad_name.insert("Bad Name".to_owned(), Value::String("ok".to_owned()));
        let mut null_value = BTreeMap::new();
        null_value.insert("note".to_owned(), Value::Null);
        let mut float_value = BTreeMap::new();
        float_value.insert("hours".to_owned(), serde_json::json!(1.5));
        let mut nested_value = BTreeMap::new();
        nested_value.insert("note".to_owned(), serde_json::json!({"x": 1}));
        let mut long_value = BTreeMap::new();
        long_value.insert("note".to_owned(), Value::String("x".repeat(4001)));
        for values in [&bad_name, &null_value, &float_value, &nested_value, &long_value] {
            assert_eq!(
                run(port.submit_menu("shift-record", 2, values, "key-00000001")),
                Err(AppsError::Invalid("invalid submitted field".into()))
            );
        }
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn submit_rejects_malformed_receipt_values() {
        let bodies = [
            r#"{"data":{"menuId":"shift-record","companyId":"company","version":2,"collection":"ext_shift_records","values":[]}}"#,
            r#"{"data":{"menuId":"shift-record","companyId":"company","version":2,"collection":"ext_shift_records","values":{"note":{"x":1}}}}"#,
            r#"{"data":{"menuId":"shift-record","companyId":"company","version":2,"collection":"ext_shift_records","values":{"note":"ok"},"extensionValues":{"shift.note":"ok","shift.hours":4}}}"#,
            r#"{"data":{"menuId":"shift-record","companyId":"company","version":2,"collection":"ext_shift_records","values":{"note":"ok"},"extensionValues":{"Bad Key":"ok"}}}"#,
            r#"{"data":{"menuId":"shift-record","companyId":"company","version":2,"collection":"ext_shift_records","values":{"Bad Name":"ok"}}}"#,
            r#"{"data":{"menuId":"shift-record","companyId":"company","version":2,"collection":"ext_shift_records","values":{"note":"ok"}}}"#,
            r#"{"data":{"menuId":"shift-record","companyId":"company","version":2,"collection":"ext_shift_records"}}"#,
        ];
        for body in bodies {
            let port = HttpAppsPort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![],
                Stub::new(vec![reply(200, body)]),
            );
            let mut values = BTreeMap::new();
            values.insert("note".to_owned(), Value::String("ok".to_owned()));
            assert_eq!(
                run(port.submit_menu("shift-record", 2, &values, "key-00000001")),
                Err(AppsError::Unavailable(
                    "malformed submission receipt".into()
                ))
            );
        }
    }

    #[test]
    fn comments_page_parses_rows_cursor_and_parent() {
        let body = r#"{"data":{"items":[{"id":"c2","post_id":"post-1","body":"Second","author_id":"u2","author_name":"Bo","created_at":20,"author_kind":"person","parent_comment_id":"c1","parent_author_name":"Ada","mentions":[]},{"id":"c1","post_id":"post-1","body":"First","author_id":"u1","author_name":"Ada","created_at":10,"author_kind":"person","parent_comment_id":null,"parent_author_name":null,"mentions":[]}],"hasMore":true,"nextCursor":"10:c1"}}"#;
        let stub = Stub::new(vec![reply(200, body)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let page = run(port.list_post_comments("post-1", Some("30:c3"))).expect("comment page");
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].author_name, "Bo");
        assert_eq!(page.items[0].parent_author_name, Some("Ada".to_owned()));
        assert_eq!(page.items[0].parent_comment_id, Some("c1".to_owned()));
        assert_eq!(page.items[1].parent_author_name, None);
        assert_eq!(page.items[1].parent_comment_id, None);
        assert_eq!(page.next_cursor, Some("10:c1".to_owned()));
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/posts/post-1/comments?cursor=30%3Ac3"
        );
    }

    #[test]
    fn comments_reject_post_mismatch_and_bad_cursor() {
        let wrong = r#"{"data":{"items":[{"id":"c1","post_id":"other","body":"First","author_name":"Ada","created_at":10,"parent_author_name":null}],"hasMore":false,"nextCursor":null}}"#;
        let port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(200, wrong)]),
        );
        assert!(matches!(
            run(port.list_post_comments("post-1", None)),
            Err(AppsError::Unavailable(_))
        ));
        let bad = r#"{"data":{"items":[],"hasMore":true,"nextCursor":null}}"#;
        let port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(200, bad)]),
        );
        assert!(matches!(
            run(port.list_post_comments("post-1", None)),
            Err(AppsError::Unavailable(_))
        ));
    }

    #[test]
    fn publish_comment_posts_body_key_origin_and_checks_receipt() {
        let stub = Stub::new(vec![reply(
            201,
            r#"{"data":{"id":"comment-key-00000001","version":1,"status":"published"}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let done = run(port.publish_comment("post-1", "  Hello there  ", "key-00000001"))
            .expect("posted comment");
        assert_eq!(done.id, "comment-key-00000001");
        assert_eq!(done.version, 1);
        assert_eq!(done.status, "published");
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(logged[0].0, "POST");
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/posts/post-1/comments"
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "idempotency-key" && value == "key-00000001")
                .count(),
            1
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "origin" && value == "http://127.0.0.1:4100")
                .count(),
            1
        );
        let body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(body["body"], "Hello there");
        assert_eq!(body.get("parentCommentId"), None);
    }

    #[test]
    fn publish_post_posts_feed_body_audience_key_origin_and_checks_receipt() {
        let stub = Stub::new(vec![
            reply(
                200,
                r#"{"data":{"id":"post-1","version":1,"status":"published"}}"#,
            ),
            reply(
                200,
                r#"{"data":{"id":"post-1","kind":"post","author_name":"Ada","body":"Hello holding","audienceLabel":"Everyone in the company","commentCount":0,"appreciationCount":0,"appreciated":false,"followed":false,"created_at":10}}"#,
            ),
        ]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let done =
            run(port.publish_post("  Hello holding  ", PostAudience::Holding, "key-00000001"))
                .expect("posted post");
        assert_eq!(done.id, "post-1");
        assert_eq!(done.version, 1);
        assert_eq!(done.status, "published");
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 2);
        assert_eq!(logged[1].0, "GET");
        assert_eq!(
            logged[1].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/posts/post-1"
        );
        assert_eq!(logged[0].0, "POST");
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/feed"
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "idempotency-key" && value == "key-00000001")
                .count(),
            1
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "origin" && value == "http://127.0.0.1:4100")
                .count(),
            1
        );
        let body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(body["body"], "Hello holding");
        assert_eq!(body["audience"], "holding");
    }

    #[test]
    fn publish_post_rejects_blank_and_overlong_without_a_call() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.publish_post("   ", PostAudience::Branch, "key-00000001")),
            Err(AppsError::Invalid("post text is required".into()))
        );
        let long = "x".repeat(3001);
        assert_eq!(
            run(port.publish_post(&long, PostAudience::Branch, "key-00000001")),
            Err(AppsError::Invalid("post text is too long".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn p05_exit_next_map_publish_post_js_trim_matches_server() {
        assert_eq!(js_trim("\u{feff} a\u{feff}b \u{feff}"), "a\u{feff}b");
        assert_eq!(js_trim("\u{85}hi\u{85}"), "\u{85}hi\u{85}");
        assert_eq!(js_trim("\u{feff}\u{2003}"), "");
        let saved = "a\u{feff}b";
        let detail = format!(
            r#"{{"data":{{"id":"post-1","kind":"post","author_name":"Ada","body":"{saved}","audienceLabel":"Everyone in the company","commentCount":0,"appreciationCount":0,"appreciated":false,"followed":false,"created_at":10}}}}"#
        );
        let stub = Stub::new(vec![
            reply(
                200,
                r#"{"data":{"id":"post-1","version":1,"status":"published"}}"#,
            ),
            reply(200, &detail),
        ]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert!(
            run(port.publish_post(
                "\u{feff} a\u{feff}b \u{feff}",
                PostAudience::Holding,
                "key-00000001",
            ))
            .is_ok()
        );
        let logged = calls.lock().expect("calls lock");
        let body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(body["body"], saved);
        drop(logged);
        let blank_stub = Stub::new(vec![]);
        let blank_calls = blank_stub.calls.clone();
        let blank_port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], blank_stub);
        assert_eq!(
            run(blank_port.publish_post(
                "\u{feff}\u{2003}",
                PostAudience::Holding,
                "key-00000001",
            )),
            Err(AppsError::Invalid("post text is required".into()))
        );
        assert_eq!(blank_calls.lock().expect("calls lock").len(), 0);
        let nel_stub = Stub::new(vec![reply(
            201,
            r#"{"data":{"id":"comment-key-00000001","version":1,"status":"published"}}"#,
        )]);
        let nel_calls = nel_stub.calls.clone();
        let nel_port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], nel_stub);
        assert!(
            run(nel_port.publish_comment("post-1", "\u{85}hi\u{85}", "key-00000001")).is_ok()
        );
        let nel_logged = nel_calls.lock().expect("calls lock");
        let nel_body: Value = serde_json::from_str(&nel_logged[0].3).expect("json body");
        assert_eq!(nel_body["body"], "\u{85}hi\u{85}");
    }

    #[test]
    fn text_and_key_bounds_count_unicode_scalars() {
        assert!(bounded_text(&"\u{390}".repeat(120), 120));
        assert!(!bounded_text(&"\u{390}".repeat(121), 120));
        assert!(menu_id_ok(&"\u{390}".repeat(180)));
        assert!(!menu_id_ok(&"\u{390}".repeat(181)));
        assert!(key_ok("key-00000001"));
        assert!(key_ok("erpx-v1-abc"));
        assert!(key_ok(&"a".repeat(180)));
        assert!(!key_ok("short"));
        assert!(!key_ok("has space in key"));
        assert!(!key_ok(&"a".repeat(181)));
    }

    #[test]
    fn publish_post_counts_unicode_scalars() {
        let thai = "\u{390}".repeat(3000);
        let detail = format!(
            r#"{{"data":{{"id":"post-1","kind":"post","author_name":"Ada","body":"{thai}","audienceLabel":"Everyone in the company","commentCount":0,"appreciationCount":0,"appreciated":false,"followed":false,"created_at":10}}}}"#
        );
        let stub = Stub::new(vec![
            reply(
                201,
                r#"{"data":{"id":"post-1","version":1,"status":"published"}}"#,
            ),
            reply(200, &detail),
        ]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert!(run(port.publish_post(&thai, PostAudience::Holding, "key-00000001")).is_ok());
        let emoji = "\u{1f600}".repeat(3001);
        assert_eq!(
            run(port.publish_post(&emoji, PostAudience::Holding, "key-00000001")),
            Err(AppsError::Invalid("post text is too long".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 2);
    }

    #[test]
    fn publish_post_maps_audience_forbidden_without_success() {
        let stub = Stub::new(vec![reply(
            403,
            r#"{"error":{"code":"AUDIENCE_FORBIDDEN","message":"Your current role cannot share with the whole company."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.publish_post("Hello", PostAudience::Holding, "key-00000001")),
            Err(AppsError::Forbidden(
                "Your current role cannot share with the whole company.".into()
            ))
        );
    }

    #[test]
    fn forbidden_codes_map_to_forbidden_not_unauthorized() {
        for code in [
            "POST_AUTHOR_REQUIRED",
            "POST_MODERATOR_REQUIRED",
            "CALENDAR_COMPANY_FORBIDDEN",
        ] {
            assert_eq!(
                FetchError::Http {
                    status: 403,
                    code: Some(code.into()),
                    message: "denied".into(),
                }
                .into_error(),
                AppsError::Forbidden("denied".into())
            );
        }
        assert_eq!(
            FetchError::Http {
                status: 403,
                code: Some("UNKNOWN_CODE".into()),
                message: "denied".into(),
            }
            .into_error(),
            AppsError::Forbidden("denied".into())
        );
    }

    #[test]
    fn broadcast_scope_generic_403_and_401_are_distinct() {
        let scope = FetchError::Http {
            status: 403,
            code: Some("BROADCAST_SCOPE".into()),
            message: "Choose an audience inside your current scope.".into(),
        }
        .into_error();
        let generic = FetchError::Http {
            status: 403,
            code: Some("UNKNOWN_CODE".into()),
            message: "denied".into(),
        }
        .into_error();
        let unauthenticated = FetchError::Http {
            status: 401,
            code: Some("UNAUTHENTICATED".into()),
            message: "expired".into(),
        }
        .into_error();
        assert_eq!(
            scope,
            AppsError::BroadcastScope("Choose an audience inside your current scope.".into())
        );
        assert_eq!(generic, AppsError::Forbidden("denied".into()));
        assert_eq!(unauthenticated, AppsError::Unauthorized);
        assert_ne!(scope, generic);
        assert_ne!(scope, unauthenticated);
        assert_ne!(generic, unauthenticated);
        assert_eq!(scope.code(), Some("BROADCAST_SCOPE"));
        assert_eq!(generic.code(), None);
        assert_eq!(unauthenticated.code(), None);
        assert_eq!(
            scope.to_string(),
            "BROADCAST_SCOPE: Choose an audience inside your current scope."
        );
        assert!(scope.is_forbidden());
        assert!(generic.is_forbidden());
        assert!(!unauthenticated.is_forbidden());
    }

    #[test]
    fn publish_notice_maps_broadcast_scope_without_sign_in_collapse() {
        let stub = Stub::new(vec![reply(
            403,
            r#"{"error":{"code":"BROADCAST_SCOPE","message":"Choose an audience inside your current scope."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.publish_notice(
                "Road closure",
                "Gate B closed",
                NoticeAudience::Company,
                "company-1",
                "key-00000001",
            )),
            Err(AppsError::BroadcastScope(
                "Choose an audience inside your current scope.".into()
            ))
        );
    }

    #[test]
    fn publish_post_rejects_draft_receipt() {
        let stub = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"post-1","version":1,"status":"draft"}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.publish_post("Hello", PostAudience::Branch, "key-00000001")),
            Err(AppsError::Unavailable("malformed post receipt".into()))
        );
    }

    #[test]
    fn p05_exit_next_map_publish_post_failed_readback_is_unknown_outcome() {
        let ack = || {
            reply(
                200,
                r#"{"data":{"id":"post-1","version":1,"status":"published"}}"#,
            )
        };
        for second in [
            reply(500, r#"{"error":{"code":"INTERNAL","message":"down"}}"#),
            reply(
                404,
                r#"{"error":{"code":"POST_NOT_FOUND","message":"gone"}}"#,
            ),
            reply(
                403,
                r#"{"error":{"code":"AUDIENCE_FORBIDDEN","message":"denied"}}"#,
            ),
            reply(
                200,
                r#"{"data":{"id":"post-1","kind":"post","author_name":"Ada","body":"Other post","audienceLabel":"Everyone in the company","commentCount":0,"appreciationCount":0,"appreciated":false,"followed":false,"created_at":10}}"#,
            ),
            reply(
                200,
                r#"{"data":{"id":"post-2","kind":"post","author_name":"Ada","body":"Hello","audienceLabel":"Everyone in the company","commentCount":0,"appreciationCount":0,"appreciated":false,"followed":false,"created_at":10}}"#,
            ),
        ] {
            let stub = Stub::new(vec![ack(), second]);
            let calls = stub.calls.clone();
            let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
            assert_eq!(
                run(port.publish_post("Hello", PostAudience::Holding, "key-00000001")),
                Err(AppsError::Unavailable(
                    "saved post could not be verified; try again with the same reference"
                        .into()
                ))
            );
            let logged = calls.lock().expect("calls lock");
            assert_eq!(logged.len(), 2);
            assert_eq!(logged[0].0, "POST");
            assert_eq!(logged[1].0, "GET");
        }
    }

    #[test]
    fn save_post_draft_posts_company_audience_and_checks_draft_receipt() {
        let stub = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"draft-1","version":1,"status":"draft"}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let done = run(port.save_post_draft(
            "  Later update  ",
            PostAudience::Holding,
            "key-00000001",
        ))
        .expect("saved draft");
        assert_eq!(done.id, "draft-1");
        assert_eq!(done.version, 1);
        assert_eq!(done.status, "draft");
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(logged[0].0, "POST");
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/feed/drafts"
        );
        let body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(body["body"], "Later update");
        assert_eq!(body["audience"]["kind"], "company");
        assert!(body.get("expectedVersion").is_none());
    }

    #[test]
    fn save_post_draft_uses_branch_context_and_rejects_missing_branch() {
        let stub = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"draft-2","version":1,"status":"draft"}}"#,
        )]);
        let calls = stub.calls.clone();
        let ctx = Context::new("company", "assign", 3, 1, Some("branch-1".to_owned()), None)
            .expect("valid context");
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub).with_context(ctx);
        let done = run(port.save_post_draft("Branch note", PostAudience::Branch, "key-00000001"))
            .expect("saved branch draft");
        assert_eq!(done.id, "draft-2");
        let logged = calls.lock().expect("calls lock");
        let body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(body["audience"]["kind"], "branch");
        assert_eq!(body["audience"]["id"], "branch-1");
        drop(logged);
        let plain_stub = Stub::new(vec![]);
        let plain_calls = plain_stub.calls.clone();
        let plain = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], plain_stub);
        assert_eq!(
            run(plain.save_post_draft("Branch note", PostAudience::Branch, "key-00000001")),
            Err(AppsError::Invalid("branch audience is required".into()))
        );
        assert_eq!(plain_calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn save_post_draft_rejects_blank_overlong_and_published_receipt() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.save_post_draft("   ", PostAudience::Holding, "key-00000001")),
            Err(AppsError::Invalid("post text is required".into()))
        );
        let long = "x".repeat(3001);
        assert_eq!(
            run(port.save_post_draft(&long, PostAudience::Holding, "key-00000001")),
            Err(AppsError::Invalid("post text is too long".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
        let wrong = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"post-1","version":1,"status":"published"}}"#,
        )]);
        let wrong_port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], wrong);
        assert_eq!(
            run(wrong_port.save_post_draft("Hello", PostAudience::Holding, "key-00000001")),
            Err(AppsError::Unavailable("malformed draft receipt".into()))
        );
    }

    #[test]
    fn update_post_draft_posts_expected_version_and_checks_next_version() {
        let stub = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"draft-1","version":3,"status":"draft"}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let done = run(port.update_post_draft(
            "draft-1",
            2,
            "Revised update",
            PostAudience::Holding,
            "key-00000002",
        ))
        .expect("updated draft");
        assert_eq!(done.id, "draft-1");
        assert_eq!(done.version, 3);
        let logged = calls.lock().expect("calls lock");
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/feed/drafts/draft-1"
        );
        let body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(body["body"], "Revised update");
        assert_eq!(body["expectedVersion"], 2);
        drop(logged);
        let stale = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"other-draft","version":3,"status":"draft"}}"#,
        )]);
        let stale_port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stale);
        assert_eq!(
            run(stale_port.update_post_draft(
                "draft-1",
                2,
                "Revised update",
                PostAudience::Holding,
                "key-00000002",
            )),
            Err(AppsError::Unavailable("malformed draft receipt".into()))
        );
    }

    #[test]
    fn publish_post_draft_posts_version_and_checks_published_receipt() {
        let stub = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"post-9","version":1,"status":"published"}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let done = run(port.publish_post_draft("draft-1", 3, "key-00000003")).expect("published");
        assert_eq!(done.id, "post-9");
        assert_eq!(done.version, 1);
        assert_eq!(done.status, "published");
        let logged = calls.lock().expect("calls lock");
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/feed/drafts/draft-1/publish"
        );
        let body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(body["version"], 3);
        assert!(body.get("expectedVersion").is_none());
        drop(logged);
        let denied = Stub::new(vec![reply(
            403,
            r#"{"error":{"code":"AUDIENCE_FORBIDDEN","message":"The selected role cannot share with this audience."}}"#,
        )]);
        let denied_port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], denied);
        assert_eq!(
            run(denied_port.publish_post_draft("draft-1", 3, "key-00000003")),
            Err(AppsError::Forbidden(
                "The selected role cannot share with this audience.".into()
            ))
        );
    }

    #[test]
    fn list_milestones_reads_page_with_actual_context_headers() {
        let body = r#"{"data":{"milestones":[{"id":"m1","kind":"system","author_name":"Ada","body":"Ship it","audienceLabel":"Everyone in the company","commentCount":2,"created_at":1704153600000}],"sourceOnly":false}}"#;
        let stub = Stub::new(vec![reply(200, body), reply(200, body)]);
        let calls = stub.calls.clone();
        let ctx = Context::new("company", "assign", 3, 1, Some("branch-1".to_owned()), None)
            .expect("valid context");
        let port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("cookie".to_owned(), "session=abc".to_owned()),
                ("x-erpx-context-company".to_owned(), "stale".to_owned()),
            ],
            stub,
        )
        .with_context(ctx);
        let page = run(port.list_milestones(None)).expect("milestone page");
        assert_eq!(page.milestones.len(), 1);
        assert_eq!(page.milestones[0].id, "m1");
        assert_eq!(page.milestones[0].body, "Ship it");
        assert_eq!(page.milestones[0].comment_count, 2);
        assert_eq!(page.milestones[0].created_at, 1704153600000);
        assert!(!page.source_only);
        let tagged = run(port.list_milestones(Some("ops"))).expect("tagged page");
        assert_eq!(tagged.milestones.len(), 1);
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 2);
        assert_eq!(logged[0].0, "GET");
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/page?skipDay=1"
        );
        assert_eq!(
            logged[1].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/page?skipDay=1&tag=ops"
        );
        let companies: Vec<&str> = logged[0]
            .2
            .iter()
            .filter(|(name, _)| name == "x-erpx-context-company")
            .map(|(_, value)| value.as_str())
            .collect();
        assert_eq!(companies, vec!["company"]);
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "cookie" && value == "session=abc")
                .count(),
            1
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| {
                    name == "x-erpx-workspace-branch" && value == "branch-1"
                })
                .count(),
            1
        );
    }

    #[test]
    fn send_strips_stale_caller_authority_and_keeps_auth_headers() {
        fn stamped<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
            headers
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
                .collect()
        }
        fn forged() -> Vec<(String, String)> {
            vec![
                ("cookie".to_owned(), "session=abc".to_owned()),
                ("authorization".to_owned(), "Bearer token".to_owned()),
                ("x-erpx-context-company".to_owned(), "stale-co".to_owned()),
                ("X-ERPX-Context-Assignment".to_owned(), "stale-asg".to_owned()),
                ("x-erpx-context-revision".to_owned(), "999".to_owned()),
                (
                    "x-erpx-context-assignment-version".to_owned(),
                    "999".to_owned(),
                ),
                ("x-erpx-workspace-branch".to_owned(), "stale-branch".to_owned()),
                (
                    "x-erpx-workspace-department".to_owned(),
                    "stale-dept".to_owned(),
                ),
                ("x-erpx-context-branch".to_owned(), "stale-branch".to_owned()),
                (
                    "x-erpx-context-department".to_owned(),
                    "stale-dept".to_owned(),
                ),
                ("x-erpx-context-module".to_owned(), "crm".to_owned()),
                ("x-erpx-context-destination".to_owned(), "evil".to_owned()),
                ("x-erpx-context-proof".to_owned(), "forged".to_owned()),
                (
                    "x-erpx-context-permissions".to_owned(),
                    "admin".to_owned(),
                ),
                ("x-erpx-context-role".to_owned(), "owner".to_owned()),
                ("x-erpx-context-roles".to_owned(), "owner".to_owned()),
                ("x-erpx-requested-company".to_owned(), "stale-co".to_owned()),
                ("X-ERPX-Context-Record".to_owned(), "stale-record".to_owned()),
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
                ("x-erpx-context-user".to_owned(), "stale-user-2".to_owned()),
            ]
        }
        const STALE: [&str; 16] = [
            "x-erpx-context-company",
            "x-erpx-context-assignment",
            "x-erpx-context-revision",
            "x-erpx-context-assignment-version",
            "x-erpx-workspace-branch",
            "x-erpx-workspace-department",
            "x-erpx-context-branch",
            "x-erpx-context-department",
            "x-erpx-context-module",
            "x-erpx-context-destination",
            "x-erpx-context-proof",
            "x-erpx-context-permissions",
            "x-erpx-context-role",
            "x-erpx-context-roles",
            "x-erpx-requested-company",
            "x-erpx-context-record",
        ];
        let ctx = Context::new(
            "co-current",
            "asg-current",
            7,
            3,
            Some("bkk".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("valid context");
        let stub = Stub::new(vec![reply(200, &definition("published"))]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", forged(), stub)
            .with_context(ctx.clone())
            .with_context_user("u-current");
        run(port.get_published_menu("shift-record"))
            .expect("published menu")
            .expect("menu present");
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        let headers = &logged[0].2;
        assert_eq!(stamped(headers, "x-erpx-context-company"), vec!["co-current"]);
        assert_eq!(
            stamped(headers, "x-erpx-context-assignment"),
            vec!["asg-current"]
        );
        assert_eq!(stamped(headers, "x-erpx-context-revision"), vec!["7"]);
        assert_eq!(
            stamped(headers, "x-erpx-context-assignment-version"),
            vec!["3"]
        );
        assert_eq!(stamped(headers, "x-erpx-workspace-branch"), vec!["bkk"]);
        assert_eq!(stamped(headers, "x-erpx-workspace-department"), vec!["ops"]);
        assert_eq!(stamped(headers, "x-erpx-context-user"), vec!["u-current"]);
        for name in STALE {
            if matches!(
                name,
                "x-erpx-context-company"
                    | "x-erpx-context-assignment"
                    | "x-erpx-context-revision"
                    | "x-erpx-context-assignment-version"
                    | "x-erpx-workspace-branch"
                    | "x-erpx-workspace-department"
            ) {
                continue;
            }
            assert!(stamped(headers, name).is_empty(), "{name}");
        }
        assert_eq!(stamped(headers, "cookie"), vec!["session=abc"]);
        assert_eq!(stamped(headers, "authorization"), vec!["Bearer token"]);
        drop(logged);

        let stub = Stub::new(vec![reply(200, &definition("published"))]);
        let calls = stub.calls.clone();
        let bare = HttpAppsPort::new("http://127.0.0.1:4100", "acme", forged(), stub);
        run(bare.get_published_menu("shift-record"))
            .expect("published menu")
            .expect("menu present");
        let logged = calls.lock().expect("calls lock");
        let headers = &logged[0].2;
        for name in STALE {
            assert!(stamped(headers, name).is_empty(), "{name}");
        }
        assert!(stamped(headers, "x-erpx-context-user").is_empty());
        assert_eq!(stamped(headers, "cookie"), vec!["session=abc"]);
        drop(logged);

        let stub = Stub::new(vec![reply(
            201,
            r#"{"data":{"id":"comment-key-00000003","version":1,"status":"published"}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", forged(), stub)
            .with_context(ctx.clone())
            .with_context_user("u-current");
        run(port.publish_comment_reply("post-1", "c2", "Replying here", "key-00000003"))
            .expect("posted reply");
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        let headers = &logged[0].2;
        assert!(stamped(headers, "x-erpx-context-record").is_empty());
        assert_eq!(stamped(headers, "x-erpx-context-company"), vec!["co-current"]);
        assert_eq!(stamped(headers, "x-erpx-context-user"), vec!["u-current"]);
        for name in STALE {
            if matches!(
                name,
                "x-erpx-context-company"
                    | "x-erpx-context-assignment"
                    | "x-erpx-context-revision"
                    | "x-erpx-context-assignment-version"
                    | "x-erpx-workspace-branch"
                    | "x-erpx-workspace-department"
            ) {
                continue;
            }
            assert!(stamped(headers, name).is_empty(), "{name}");
        }
        drop(logged);

        let body = r#"{"data":{"milestones":[{"id":"m1","kind":"system","author_name":"Ada","body":"Ship it","audienceLabel":"Everyone in the company","commentCount":2,"created_at":1704153600000}],"sourceOnly":false}}"#;
        let stub = Stub::new(vec![reply(200, body)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", forged(), stub)
            .with_context(ctx)
            .with_context_user("u-current");
        run(port.list_milestones(None)).expect("milestone page");
        let logged = calls.lock().expect("calls lock");
        let headers = &logged[0].2;
        assert_eq!(stamped(headers, "x-erpx-context-company"), vec!["co-current"]);
        assert_eq!(stamped(headers, "x-erpx-context-user"), vec!["u-current"]);
        for name in STALE {
            if matches!(
                name,
                "x-erpx-context-company"
                    | "x-erpx-context-assignment"
                    | "x-erpx-context-revision"
                    | "x-erpx-context-assignment-version"
                    | "x-erpx-workspace-branch"
                    | "x-erpx-workspace-department"
            ) {
                continue;
            }
            assert!(stamped(headers, name).is_empty(), "{name}");
        }
        assert_eq!(stamped(headers, "cookie"), vec!["session=abc"]);
    }

    #[test]
    fn with_context_user_rejected_replacement_clears_prior_actor() {
        fn stamped<'a>(headers: &'a [(String, String)], name: &str) -> Vec<&'a str> {
            headers
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
                .collect()
        }
        let long = "x".repeat(257);
        for invalid in ["", "bad\u{1}user", long.as_str()] {
            let port = HttpAppsPort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![
                    ("authorization".to_owned(), "Bearer token".to_owned()),
                    ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
                ],
                Stub::new(vec![]),
            )
            .with_context_user("u-current")
            .with_context_user(invalid);
            let headers = port.send_headers();
            assert!(stamped(&headers, "x-erpx-context-user").is_empty());
            assert_eq!(stamped(&headers, "authorization"), vec!["Bearer token"]);
        }
        let ctx = Context::new("co-current", "asg-current", 7, 3, None, None)
            .expect("valid context");
        let valid = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]))
            .with_context(ctx.clone())
            .with_context_user("u-current");
        let preserved =
            HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]))
                .with_context_user("u-current")
                .with_context(ctx.clone());
        assert_eq!(preserved.scope_stamp(), valid.scope_stamp());
        assert_eq!(
            stamped(&preserved.send_headers(), "x-erpx-context-user"),
            vec!["u-current"]
        );
        let valid_stamp = valid.scope_stamp();
        let cleared = valid.with_context_user("");
        let anonymous =
            HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]))
                .with_context(ctx);
        assert_ne!(cleared.scope_stamp(), valid_stamp);
        assert_eq!(cleared.scope_stamp(), anonymous.scope_stamp());
        assert!(stamped(&cleared.send_headers(), "x-erpx-context-user").is_empty());
        assert_eq!(
            stamped(&cleared.send_headers(), "x-erpx-context-company"),
            vec!["co-current"]
        );
        let port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
            Stub::new(vec![]),
        )
        .with_context_user("u-current")
        .with_context_user("")
        .with_context_user("u-next");
        let headers = port.send_headers();
        assert_eq!(stamped(&headers, "x-erpx-context-user"), vec!["u-next"]);
    }

    #[test]
    fn list_milestones_maps_unauthorized_without_success() {
        let stub = Stub::new(vec![reply(
            401,
            r#"{"error":{"code":"UNAUTHORIZED","message":"no"}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.list_milestones(None)),
            Err(AppsError::Unauthorized)
        );
    }

    #[test]
    fn list_milestones_rejects_empty_slug_without_a_call() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "", vec![], stub);
        assert_eq!(
            run(port.list_milestones(None)),
            Err(AppsError::Invalid("holding slug is required".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn publish_reply_posts_parent_id_key_origin_and_checks_receipt() {
        let stub = Stub::new(vec![reply(
            201,
            r#"{"data":{"id":"comment-key-00000002","version":1,"status":"published"}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let done = run(port.publish_comment_reply(
            "post-1",
            "c2",
            "  Replying here  ",
            "key-00000002",
        ))
        .expect("posted reply");
        assert_eq!(done.id, "comment-key-00000002");
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/posts/post-1/comments"
        );
        let body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(body["body"], "Replying here");
        assert_eq!(body["parentCommentId"], "c2");
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "idempotency-key" && value == "key-00000002")
                .count(),
            1
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "origin" && value == "http://127.0.0.1:4100")
                .count(),
            1
        );
    }

    #[test]
    fn publish_reply_rejects_bad_parent_without_a_call() {
        for parent in ["", " ", "c\u{1}2"] {
            let stub = Stub::new(vec![]);
            let calls = stub.calls.clone();
            let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
            assert_eq!(
                run(port.publish_comment_reply("post-1", parent, "Reply", "key-00000003")),
                Err(AppsError::Invalid(
                    "a valid parent comment is required".into()
                ))
            );
            assert_eq!(calls.lock().expect("calls lock").len(), 0);
        }
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let long_parent = "x".repeat(181);
        assert!(matches!(
            run(port.publish_comment_reply(
                "post-1",
                &long_parent,
                "Reply",
                "key-00000003"
            )),
            Err(AppsError::Invalid(_))
        ));
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn publish_comment_rejects_empty_text_without_a_call() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.publish_comment("post-1", "   ", "key-00000001")),
            Err(AppsError::Invalid("comment text is required".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn comments_map_transport_denied_and_server_errors() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.list_post_comments("post-1", None)),
            Err(AppsError::Unavailable("no stub reply".into()))
        );
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(logged[0].0, "GET");
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/posts/post-1/comments"
        );
        drop(logged);

        let denied = Stub::new(vec![reply(
            401,
            r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], denied);
        assert_eq!(
            run(port.list_post_comments("post-1", None)),
            Err(AppsError::Unauthorized)
        );

        let missing = Stub::new(vec![reply(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], missing);
        assert_eq!(
            run(port.list_post_comments("post-1", None)),
            Err(AppsError::NotFound)
        );

        let down = Stub::new(vec![reply(
            503,
            r#"{"error":{"code":"COLLABORATION_UNAVAILABLE","message":"The Collaboration service is unavailable."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], down);
        assert_eq!(
            run(port.list_post_comments("post-1", None)),
            Err(AppsError::Unavailable(
                "The Collaboration service is unavailable.".into()
            ))
        );
    }

    #[test]
    fn menu_and_milestone_reads_map_transport_and_server_errors() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.get_published_menu("shift-record")),
            Err(AppsError::Unavailable("no stub reply".into()))
        );
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/agent/supplementary-menus/shift-record/published"
        );
        drop(logged);

        let port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![]),
        );
        assert_eq!(
            run(port.list_published_menus(None)),
            Err(AppsError::Unavailable("no stub reply".into()))
        );

        let port = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![]),
        );
        assert_eq!(
            run(port.list_milestones(None)),
            Err(AppsError::Unavailable("no stub reply".into()))
        );

        let missing = Stub::new(vec![reply(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], missing);
        assert_eq!(run(port.list_milestones(None)), Err(AppsError::NotFound));

        let gated = Stub::new(vec![reply(
            403,
            r#"{"error":{"code":"AUDIENCE_FORBIDDEN","message":"No access"}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], gated);
        assert_eq!(
            run(port.list_milestones(None)),
            Err(AppsError::Forbidden("No access".into()))
        );

        let denied = Stub::new(vec![reply(
            401,
            r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], denied);
        assert_eq!(
            run(port.get_published_menu("shift-record")),
            Err(AppsError::Unauthorized)
        );
    }

    #[test]
    fn publish_notice_posts_title_body_audience_key_origin_and_checks_receipt() {
        let stub = Stub::new(vec![reply(
            201,
            r#"{"data":{"id":"notice-1","recipientCount":42}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let done = run(port.publish_notice(
            "  Road closure  ",
            "  Gate B closed  ",
            NoticeAudience::Branch,
            "branch-1",
            "key-00000001",
        ))
        .expect("posted notice");
        assert_eq!(done.id, "notice-1");
        assert_eq!(done.recipient_count, 42);
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(logged[0].0, "POST");
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/inbox/notices"
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "idempotency-key" && value == "key-00000001")
                .count(),
            1
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "origin" && value == "http://127.0.0.1:4100")
                .count(),
            1
        );
        let body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(body["title"], "Road closure");
        assert_eq!(body["body"], "Gate B closed");
        assert_eq!(body["audience"]["kind"], "branch");
        assert_eq!(body["audience"]["id"], "branch-1");
        assert_eq!(body.get("recipients"), None);
    }

    #[test]
    fn publish_notice_rejects_blank_overlong_and_bad_audience_without_a_call() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.publish_notice(
                "   ",
                "Body",
                NoticeAudience::Company,
                "company-1",
                "key-00000001"
            )),
            Err(AppsError::Invalid("notice title is required".into()))
        );
        assert_eq!(
            run(port.publish_notice(
                "Title",
                "   ",
                NoticeAudience::Company,
                "company-1",
                "key-00000001"
            )),
            Err(AppsError::Invalid("notice body is required".into()))
        );
        let long_title = "x".repeat(161);
        assert_eq!(
            run(port.publish_notice(
                &long_title,
                "Body",
                NoticeAudience::Company,
                "company-1",
                "key-00000001"
            )),
            Err(AppsError::Invalid("notice title is too long".into()))
        );
        let emoji_title = "\u{1f600}".repeat(81);
        assert_eq!(
            run(port.publish_notice(
                &emoji_title,
                "Body",
                NoticeAudience::Company,
                "company-1",
                "key-00000001"
            )),
            Err(AppsError::Invalid("notice title is too long".into()))
        );
        let long_body = "x".repeat(5001);
        assert_eq!(
            run(port.publish_notice(
                "Title",
                &long_body,
                NoticeAudience::Company,
                "company-1",
                "key-00000001"
            )),
            Err(AppsError::Invalid("notice body is too long".into()))
        );
        assert_eq!(
            run(port.publish_notice(
                "Title",
                "Body",
                NoticeAudience::Branch,
                "",
                "key-00000001"
            )),
            Err(AppsError::Invalid("notice audience is required".into()))
        );
        assert_eq!(
            run(port.publish_notice(
                "Title",
                "Body",
                NoticeAudience::Branch,
                "branch-1",
                "short"
            )),
            Err(AppsError::Invalid("a valid posting key is required".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn publish_notice_maps_rate_limit_and_validation_without_success() {
        let limited = Stub::new(vec![reply(
            429,
            r#"{"error":{"code":"NOTICE_RATE_LIMIT","message":"Too many notices. Wait a moment and try again."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], limited);
        assert_eq!(
            run(port.publish_notice(
                "Title",
                "Body",
                NoticeAudience::Company,
                "company-1",
                "key-00000001"
            )),
            Err(AppsError::Conflict(
                "Too many notices. Wait a moment and try again.".into()
            ))
        );

        let invalid = Stub::new(vec![reply(
            422,
            r#"{"error":{"code":"VALIDATION_FAILED","message":"Provide a notice title."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], invalid);
        assert_eq!(
            run(port.publish_notice(
                "Title",
                "Body",
                NoticeAudience::Company,
                "company-1",
                "key-00000001"
            )),
            Err(AppsError::Invalid("Provide a notice title.".into()))
        );
    }

    #[test]
    fn publish_notice_rejects_malformed_receipt() {
        let stub = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"notice-1","recipientCount":-1}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.publish_notice(
                "Title",
                "Body",
                NoticeAudience::Company,
                "company-1",
                "key-00000001"
            )),
            Err(AppsError::Unavailable("malformed notice receipt".into()))
        );
    }

    #[test]
    fn inbox_people_parses_rows_and_request_shape() {
        let stub = Stub::new(vec![reply(
            200,
            r#"{"data":[{"id":"user-1","name":"Ada Lovelace","email":"ada@example.test"},{"id":"user-2","name":"Bo","email":null}]}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let people = run(port.list_inbox_people(Some(" ada "))).expect("inbox people");
        assert_eq!(people.len(), 2);
        assert_eq!(people[0].id, "user-1");
        assert_eq!(people[0].name, "Ada Lovelace");
        assert_eq!(people[0].email, "ada@example.test");
        assert_eq!(people[1].id, "user-2");
        assert_eq!(people[1].email, "");
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(logged[0].0, "GET");
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/inbox/people?q=ada"
        );
    }

    #[test]
    fn inbox_people_reject_malformed_payloads() {
        let stub = Stub::new(vec![reply(200, r#"{"data":{}}"#)]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.list_inbox_people(None)),
            Err(AppsError::Unavailable("missing people list".into()))
        );
        let stub = Stub::new(vec![reply(
            200,
            r#"{"data":[{"id":"user-1","name":"Ada","email":null},{"id":"user-1","name":"Ada Again","email":null}]}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.list_inbox_people(None)),
            Err(AppsError::Unavailable("malformed person row".into()))
        );
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.list_inbox_people(Some(&"x".repeat(161)))),
            Err(AppsError::Invalid(
                "inbox people search is too long".into()
            ))
        );
        assert!(calls.lock().expect("calls lock").is_empty());
    }

    #[test]
    fn publish_notice_to_recipients_posts_recipients_key_origin_and_checks_receipt() {
        let stub = Stub::new(vec![reply(
            201,
            r#"{"data":{"id":"notice-9","recipientCount":2}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let recipients = vec!["user-1".to_owned(), "user-2".to_owned()];
        let done = run(port.publish_notice_to_recipients(
            "  Road closure  ",
            "  Gate B closed  ",
            &recipients,
            "key-00000001",
        ))
        .expect("posted recipient notice");
        assert_eq!(done.id, "notice-9");
        assert_eq!(done.recipient_count, 2);
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(logged[0].0, "POST");
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/inbox/notices"
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "idempotency-key" && value == "key-00000001")
                .count(),
            1
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "origin" && value == "http://127.0.0.1:4100")
                .count(),
            1
        );
        let body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(body["title"], "Road closure");
        assert_eq!(body["body"], "Gate B closed");
        assert_eq!(body["recipients"], serde_json::json!(["user-1", "user-2"]));
        assert_eq!(body.get("audience"), None);
    }

    #[test]
    fn publish_notice_to_recipients_rejects_invalid_without_a_call() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let blank: Vec<String> = vec![];
        assert_eq!(
            run(port.publish_notice_to_recipients(
                "Title",
                "Body",
                &blank,
                "key-00000001"
            )),
            Err(AppsError::Invalid(
                "choose up to 100 named recipients".into()
            ))
        );
        let many: Vec<String> = (0..101).map(|index| format!("user-{index}")).collect();
        assert_eq!(
            run(port.publish_notice_to_recipients(
                "Title",
                "Body",
                &many,
                "key-00000001"
            )),
            Err(AppsError::Invalid(
                "choose up to 100 named recipients".into()
            ))
        );
        let empty_id = vec![String::new()];
        assert_eq!(
            run(port.publish_notice_to_recipients(
                "Title",
                "Body",
                &empty_id,
                "key-00000001"
            )),
            Err(AppsError::Invalid(
                "choose up to 100 named recipients".into()
            ))
        );
        let long_id = vec!["x".repeat(161)];
        assert_eq!(
            run(port.publish_notice_to_recipients(
                "Title",
                "Body",
                &long_id,
                "key-00000001"
            )),
            Err(AppsError::Invalid(
                "choose up to 100 named recipients".into()
            ))
        );
        let one = vec!["user-1".to_owned()];
        assert_eq!(
            run(port.publish_notice_to_recipients(
                "   ",
                "Body",
                &one,
                "key-00000001"
            )),
            Err(AppsError::Invalid("notice title is required".into()))
        );
        assert_eq!(
            run(port.publish_notice_to_recipients("Title", "Body", &one, "short")),
            Err(AppsError::Invalid(
                "a valid posting key is required".into()
            ))
        );
        assert!(calls.lock().expect("calls lock").is_empty());
    }

    #[test]
    fn publish_notice_to_recipients_rejects_malformed_receipt() {
        let stub = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"notice-9","recipientCount":-1}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let one = vec!["user-1".to_owned()];
        assert_eq!(
            run(port.publish_notice_to_recipients(
                "Title",
                "Body",
                &one,
                "key-00000001"
            )),
            Err(AppsError::Unavailable("malformed notice receipt".into()))
        );
    }

    #[test]
    fn set_reaction_posts_active_key_origin_and_checks_receipt() {
        let stub = Stub::new(vec![
            reply(
                200,
                r#"{"data":{"id":"post-1","version":3,"status":"active"}}"#,
            ),
            reply(
                200,
                r#"{"data":{"id":"post-1","version":4,"status":"inactive"}}"#,
            ),
        ]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let on = run(port.set_post_reaction("post-1", true, "key-00000001"))
            .expect("reaction on");
        assert_eq!(on.id, "post-1");
        assert_eq!(on.version, 3);
        assert_eq!(on.status, "active");
        let off = run(port.set_post_reaction("post-1", false, "key-00000002"))
            .expect("reaction off");
        assert_eq!(off.status, "inactive");
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 2);
        assert_eq!(logged[0].0, "POST");
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/feed/post-1/reactions"
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "idempotency-key" && value == "key-00000001")
                .count(),
            1
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "origin" && value == "http://127.0.0.1:4100")
                .count(),
            1
        );
        let on_body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(on_body["active"], true);
        let off_body: Value = serde_json::from_str(&logged[1].3).expect("json body");
        assert_eq!(off_body["active"], false);
    }

    #[test]
    fn set_follow_posts_active_key_origin_and_checks_receipt() {
        let stub = Stub::new(vec![
            reply(
                200,
                r#"{"data":{"id":"post-1","version":2,"status":"followed"}}"#,
            ),
            reply(
                200,
                r#"{"data":{"id":"post-1","version":3,"status":"unfollowed"}}"#,
            ),
        ]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let on = run(port.set_post_follow("post-1", true, "key-00000001")).expect("follow on");
        assert_eq!(on.status, "followed");
        let off = run(port.set_post_follow("post-1", false, "key-00000002"))
            .expect("follow off");
        assert_eq!(off.status, "unfollowed");
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 2);
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/feed/post-1/follows"
        );
        let on_body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(on_body["active"], true);
        let off_body: Value = serde_json::from_str(&logged[1].3).expect("json body");
        assert_eq!(off_body["active"], false);
    }

    #[test]
    fn set_post_state_rejects_bad_refs_without_a_call() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert!(matches!(
            run(port.set_post_reaction("", true, "key-00000001")),
            Err(AppsError::Invalid(_))
        ));
        assert!(matches!(
            run(port.set_post_follow("post-1", true, "short")),
            Err(AppsError::Invalid(_))
        ));
        assert!(calls.lock().expect("calls lock").is_empty());
    }

    #[test]
    fn set_post_state_maps_forbidden_and_malformed_receipts() {
        let denied = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(
                403,
                r#"{"error":{"code":"AUDIENCE_FORBIDDEN","message":"Your role cannot change this post."}}"#,
            )]),
        );
        assert_eq!(
            run(denied.set_post_reaction("post-1", true, "key-00000001")),
            Err(AppsError::Forbidden(
                "Your role cannot change this post.".into()
            ))
        );
        let wrong_status = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(
                200,
                r#"{"data":{"id":"post-1","version":3,"status":"inactive"}}"#,
            )]),
        );
        assert!(matches!(
            run(wrong_status.set_post_reaction("post-1", true, "key-00000001")),
            Err(AppsError::Unavailable(_))
        ));
        let wrong_id = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(
                200,
                r#"{"data":{"id":"post-2","version":3,"status":"followed"}}"#,
            )]),
        );
        assert!(matches!(
            run(wrong_id.set_post_follow("post-1", true, "key-00000001")),
            Err(AppsError::Unavailable(_))
        ));
    }

    #[test]
    fn notice_audiences_follow_context_scope() {
        let plain = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]));
        assert_eq!(plain.company_audience(), None);
        assert_eq!(plain.branch_audience(), None);
        assert_eq!(plain.department_audience(), None);

        let ctx = Context::new("company-1", "assign", 1, 1, None, None).expect("context");
        let company =
            HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]))
                .with_context(ctx);
        assert_eq!(company.company_audience(), Some("company-1".into()));
        assert_eq!(company.branch_audience(), None);
        assert_eq!(company.department_audience(), None);

        let ctx = Context::new(
            "company-1",
            "assign",
            1,
            1,
            Some("branch-1".into()),
            None,
        )
        .expect("context");
        let branch =
            HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]))
                .with_context(ctx);
        assert_eq!(branch.company_audience(), None);
        assert_eq!(branch.branch_audience(), Some("branch-1".into()));
        assert_eq!(branch.department_audience(), None);

        let ctx = Context::new(
            "company-1",
            "assign",
            1,
            1,
            Some("branch-1".into()),
            Some("dept-1".into()),
        )
        .expect("context");
        let dept = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], Stub::new(vec![]))
            .with_context(ctx);
        assert_eq!(dept.company_audience(), None);
        assert_eq!(dept.branch_audience(), None);
        assert_eq!(dept.department_audience(), Some("dept-1".into()));
    }

    #[test]
    fn notifications_page_parses_rows_cursor_and_request_shape() {
        let body = r#"{"data":{"items":[{"id":"n2","eventId":"e2","category":"work","message":"Gate B closed","href":null,"createdAt":200,"readAt":null,"archivedAt":null,"sourceType":"task","sourceId":"t2"},{"id":"n1","eventId":"e1","category":"notice","message":"Road closure","href":"/holdings/acme/home","createdAt":100,"readAt":150,"archivedAt":null,"sourceType":"notice","sourceId":"nt1"}],"hasMore":true,"nextCursor":"100:n1"}}"#;
        let stub = Stub::new(vec![reply(200, body)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let page = run(port.list_notifications(
            NotificationView::All,
            Some(NotificationCategory::Work),
            Some("  gate "),
            Some("200:n2"),
        ))
        .expect("notification page");
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].id, "n2");
        assert_eq!(page.items[0].message, "Gate B closed");
        assert_eq!(page.items[0].href, None);
        assert_eq!(page.items[0].read_at, None);
        assert_eq!(page.items[0].archived_at, None);
        assert_eq!(page.items[1].read_at, Some(150));
        assert_eq!(page.items[1].href, Some("/holdings/acme/home".to_owned()));
        assert_eq!(page.next_cursor, Some("100:n1".to_owned()));
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/inbox/notifications?view=all&limit=100&category=work&search=gate&cursor=200%3An2"
        );
    }

    #[test]
    fn notifications_reject_malformed_rows_cursors_and_dupes() {
        let cases = [
            r#"{"data":{"items":[{"id":"n1","eventId":"e1","category":"work","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"task","sourceId":"t1"}],"hasMore":false,"nextCursor":null}}"#,
            r#"{"data":{"items":[{"id":"n1","eventId":"e1","category":"work","message":"Row","createdAt":1,"readAt":"soon","archivedAt":null,"sourceType":"task","sourceId":"t1"}],"hasMore":false,"nextCursor":null}}"#,
            r#"{"data":{"items":[{"id":"n1","eventId":"e1","category":"work","message":"Row","createdAt":-1,"readAt":null,"archivedAt":null,"sourceType":"task","sourceId":"t1"}],"hasMore":false,"nextCursor":null}}"#,
            r#"{"data":{"items":[{"id":"n1","eventId":"e1","category":"other","message":"Row","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"task","sourceId":"t1"}],"hasMore":false,"nextCursor":null}}"#,
            r#"{"data":{"items":[{"id":"n1","eventId":"e1","category":"work","message":"Row","createdAt":1,"readAt":null,"archivedAt":null,"sourceType":"task","sourceId":"t1"},{"id":"n1","eventId":"e2","category":"work","message":"Again","createdAt":2,"readAt":null,"archivedAt":null,"sourceType":"task","sourceId":"t1"}],"hasMore":false,"nextCursor":null}}"#,
            r#"{"data":{"items":[],"hasMore":true,"nextCursor":null}}"#,
            r#"{"data":{"items":[]}}"#,
        ];
        for body in cases {
            let port = HttpAppsPort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![],
                Stub::new(vec![reply(200, body)]),
            );
            assert!(matches!(
                run(port.list_notifications(NotificationView::Unread, None, None, None)),
                Err(AppsError::Unavailable(_))
            ));
        }
    }

    #[test]
    fn notifications_map_errors_and_reject_bad_filters_without_a_call() {
        let denied = Stub::new(vec![reply(
            401,
            r#"{"error":{"code":"UNAUTHORIZED","message":"Sign in required."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], denied);
        assert_eq!(
            run(port.list_notifications(NotificationView::Unread, None, None, None)),
            Err(AppsError::Unauthorized)
        );
        let forbidden = Stub::new(vec![reply(
            403,
            r#"{"error":{"code":"AUDIENCE_FORBIDDEN","message":"Your current role cannot view these notifications."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], forbidden);
        assert_eq!(
            run(port.list_notifications(NotificationView::Unread, None, None, None)),
            Err(AppsError::Forbidden(
                "Your current role cannot view these notifications.".into()
            ))
        );
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.list_notifications(
                NotificationView::Unread,
                None,
                Some(&"x".repeat(181)),
                None
            )),
            Err(AppsError::Invalid("notification search is invalid".into()))
        );
        assert_eq!(
            run(port.list_notifications(
                NotificationView::Unread,
                None,
                Some("bad\u{1}term"),
                None
            )),
            Err(AppsError::Invalid("notification search is invalid".into()))
        );
        assert_eq!(
            run(port.list_notifications(
                NotificationView::Unread,
                None,
                None,
                Some(&"x".repeat(4_225))
            )),
            Err(AppsError::Invalid("notification cursor is invalid".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn inbox_summary_parses_counts_and_request_shape() {
        let stub = Stub::new(vec![reply(
            200,
            r#"{"data":{"unread":3,"categories":{"work":1,"calendar":1,"mention":0,"notice":1,"system":0}}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let summary = run(port.get_inbox_summary()).expect("inbox summary");
        assert_eq!(summary.unread, 3);
        assert_eq!(summary.work, 1);
        assert_eq!(summary.calendar, 1);
        assert_eq!(summary.mention, 0);
        assert_eq!(summary.notice, 1);
        assert_eq!(summary.system, 0);
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(logged[0].0, "GET");
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/inbox/summary"
        );
    }

    #[test]
    fn inbox_summary_rejects_malformed_payloads() {
        let cases = [
            r#"{"data":{"unread":-1,"categories":{"work":0,"calendar":0,"mention":0,"notice":0,"system":0}}}"#,
            r#"{"data":{"unread":9,"categories":{"work":1,"calendar":1,"mention":0,"notice":1,"system":0}}}"#,
            r#"{"data":{"unread":3,"categories":{"work":1,"calendar":1,"mention":0,"notice":1}}}"#,
            r#"{"data":{"unread":3}}"#,
            r#"{"data":{"unread":"3","categories":{"work":1,"calendar":1,"mention":0,"notice":1,"system":0}}}"#,
            r#"{"data":{"unread":3,"categories":{"work":1,"calendar":1,"mention":0,"notice":1,"system":-1}}}"#,
        ];
        for body in cases {
            let port = HttpAppsPort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![],
                Stub::new(vec![reply(200, body)]),
            );
            assert_eq!(
                run(port.get_inbox_summary()),
                Err(AppsError::Unavailable("malformed inbox summary".into()))
            );
        }
        let denied = Stub::new(vec![reply(
            401,
            r#"{"error":{"code":"UNAUTHORIZED","message":"Sign in required."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], denied);
        assert_eq!(
            run(port.get_inbox_summary()),
            Err(AppsError::Unauthorized)
        );
    }

    #[test]
    fn notification_state_posts_read_archive_key_origin_and_checks_receipt() {
        let stub = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"n1","readAt":111,"archivedAt":null}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let receipt = run(port.set_notification_state("n1", Some(true), None, "key-00000001"))
            .expect("read receipt");
        assert_eq!(receipt.id, "n1");
        assert_eq!(receipt.read_at, Some(111));
        assert_eq!(receipt.archived_at, None);
        let logged = calls.lock().expect("calls lock");
        assert_eq!(logged.len(), 1);
        assert_eq!(logged[0].0, "POST");
        assert_eq!(
            logged[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/inbox/notifications/n1/state"
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "idempotency-key" && value == "key-00000001")
                .count(),
            1
        );
        assert_eq!(
            logged[0]
                .2
                .iter()
                .filter(|(name, value)| name == "origin" && value == "http://127.0.0.1:4100")
                .count(),
            1
        );
        let body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(body["read"], true);
        assert_eq!(body.get("archived"), None);
        drop(logged);

        let stub = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"n1","readAt":null,"archivedAt":222}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let receipt = run(port.set_notification_state("n1", None, Some(true), "key-00000001"))
            .expect("archive receipt");
        assert_eq!(receipt.read_at, None);
        assert_eq!(receipt.archived_at, Some(222));
        let logged = calls.lock().expect("calls lock");
        let body: Value = serde_json::from_str(&logged[0].3).expect("json body");
        assert_eq!(body["archived"], true);
        assert_eq!(body.get("read"), None);
    }

    #[test]
    fn notification_state_rejects_empty_state_and_mismatched_receipt() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.set_notification_state("n1", None, None, "key-00000001")),
            Err(AppsError::Invalid("notification state is required".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 0);

        let wrong = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"n2","readAt":111,"archivedAt":null}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], wrong);
        assert_eq!(
            run(port.set_notification_state("n1", Some(true), None, "key-00000001")),
            Err(AppsError::Unavailable(
                "malformed notification receipt".into()
            ))
        );

        for (read, archived, body) in [
            (
                Some(true),
                None,
                r#"{"data":{"id":"n1","readAt":null,"archivedAt":null}}"#,
            ),
            (
                Some(true),
                None,
                r#"{"data":{"id":"n1","archivedAt":null}}"#,
            ),
            (
                Some(false),
                None,
                r#"{"data":{"id":"n1","readAt":111,"archivedAt":null}}"#,
            ),
            (
                None,
                Some(true),
                r#"{"data":{"id":"n1","readAt":111,"archivedAt":null}}"#,
            ),
        ] {
            let stub = Stub::new(vec![reply(200, body)]);
            let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
            assert_eq!(
                run(port.set_notification_state("n1", read, archived, "key-00000001")),
                Err(AppsError::Unavailable(
                    "malformed notification receipt".into()
                ))
            );
        }

        let forbidden = Stub::new(vec![reply(
            403,
            r#"{"error":{"code":"AUDIENCE_FORBIDDEN","message":"Your role cannot change this notification."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], forbidden);
        assert_eq!(
            run(port.set_notification_state("n1", Some(true), None, "key-00000001")),
            Err(AppsError::Forbidden(
                "Your role cannot change this notification.".into()
            ))
        );
    }
}

#[cfg(test)]
mod handbook_tests {
    use super::*;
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

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    const LIST_BODY: &str = r#"{"data":{"access":{"owner":false,"editor":true},"articles":[{"id":"hb1","page_key":"leave-policy","version":2,"archived":0,"revision":1,"title":"Leave policy","category":"policy","excerpt":"How leave works","published_at":100}],"previousCursor":null,"nextCursor":"c1","hasMore":true}}"#;

    const DETAIL_BODY: &str = r#"{"data":{"access":{"owner":true,"editor":true},"article":{"archived":0,"draft_revision":2,"id":"hb1","published_revision":1,"version":2},"history":[{"category":"policy","created_at":80,"created_by":"editor1","published_at":100,"published_by":"editor1","revision":1,"title":"Leave policy"}],"revision":{"body":"Leave body","category":"policy","created_at":90,"created_by":"editor1","published_at":null,"published_by":null,"revision":2,"title":"Leave policy"}}}"#;

    #[test]
    fn list_handbook_posts_query_editing_and_cursor_and_parses() {
        let stub = Stub::new(vec![reply(200, LIST_BODY)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let page = run(port.list_handbook(Some("leave"), true, Some("c0"))).expect("page");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "hb1");
        assert_eq!(page.items[0].category, HandbookCategory::Policy);
        assert_eq!(page.items[0].published_at, Some(100));
        assert!(page.editor);
        assert!(!page.owner);
        assert_eq!(page.next_cursor.as_deref(), Some("c1"));
        assert_eq!(page.previous_cursor, None);
        let calls = calls.lock().expect("calls lock");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/handbook?limit=100&edit=1&q=leave&cursor=c0"
        );
    }

    #[test]
    fn list_handbook_rejects_malformed_pages_without_partial_rows() {
        let bad_access = r#"{"data":{"access":{"owner":false},"articles":[],"previousCursor":null,"nextCursor":null,"hasMore":false}}"#;
        let stub = Stub::new(vec![reply(200, bad_access)]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.list_handbook(None, false, None)),
            Err(AppsError::Unavailable("malformed handbook access".into()))
        );

        let bad_category = LIST_BODY.replace("\"policy\"", "\"secret\"");
        let stub = Stub::new(vec![reply(200, &bad_category)]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.list_handbook(None, false, None)),
            Err(AppsError::Unavailable("malformed handbook row".into()))
        );

        let bad_cursor = LIST_BODY.replace("\"hasMore\":true", "\"hasMore\":false");
        let stub = Stub::new(vec![reply(200, &bad_cursor)]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.list_handbook(None, false, None)),
            Err(AppsError::Unavailable("malformed handbook page".into()))
        );
    }

    #[test]
    fn list_handbook_rejects_long_search_and_cursor_without_a_call() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let long_q = "q".repeat(101);
        assert_eq!(
            run(port.list_handbook(Some(&long_q), false, None)),
            Err(AppsError::Invalid("handbook search is invalid".into()))
        );
        let long_cursor = "c".repeat(4_225);
        assert_eq!(
            run(port.list_handbook(None, false, Some(&long_cursor))),
            Err(AppsError::Invalid("handbook cursor is invalid".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn get_handbook_article_parses_detail_and_code_aware_not_found() {
        let stub = Stub::new(vec![reply(200, DETAIL_BODY)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let detail = run(port.get_handbook_article("hb1", true, Some(2)))
            .expect("detail")
            .expect("article present");
        assert_eq!(detail.id, "hb1");
        assert_eq!(detail.version, 2);
        assert_eq!(detail.draft_revision, Some(2));
        assert_eq!(detail.published_revision, Some(1));
        assert!(detail.editor && detail.owner);
        assert_eq!(detail.revision.body, "Leave body");
        assert_eq!(detail.history.len(), 1);
        assert_eq!(detail.history[0].published_at, Some(100));
        let calls = calls.lock().expect("calls lock");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/handbook/hb1?edit=1&revision=2"
        );

        let missing = Stub::new(vec![reply(
            404,
            r#"{"error":{"code":"ARTICLE_NOT_FOUND","message":"Article revision not found."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], missing);
        assert_eq!(run(port.get_handbook_article("gone", false, None)), Ok(None));

        let generic = Stub::new(vec![reply(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], generic);
        assert_eq!(
            run(port.get_handbook_article("gone", false, None)),
            Err(AppsError::NotFound)
        );

        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.get_handbook_article("hb1", false, Some(0))),
            Err(AppsError::Invalid("handbook revision is invalid".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn get_handbook_article_published_read_omits_draft_revision() {
        let body = DETAIL_BODY.replace(r#""draft_revision":2,"#, "").replace(
            r#""published_at":null,"published_by":null,"revision":2"#,
            r#""published_at":100,"published_by":"editor1","revision":1"#,
        );
        let stub = Stub::new(vec![reply(200, &body)]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let detail = run(port.get_handbook_article("hb1", false, None))
            .expect("detail")
            .expect("article present");
        assert_eq!(detail.draft_revision, None);
        assert_eq!(detail.published_revision, Some(1));
        assert_eq!(detail.revision.revision, 1);
    }

    #[test]
    fn list_handbook_editors_parses_and_rejects_bad_version() {
        let body = r#"{"data":{"version":1,"editors":[{"user_id":"editor1","granted_at":50}]}}"#;
        let stub = Stub::new(vec![reply(200, body)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let editors = run(port.list_handbook_editors()).expect("editors");
        assert_eq!(editors.version, 1);
        assert_eq!(editors.editors[0].user_id, "editor1");
        assert_eq!(
            calls.lock().expect("calls lock")[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/handbook/editors"
        );

        let bad = Stub::new(vec![reply(
            200,
            r#"{"data":{"version":-1,"editors":[]}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], bad);
        assert_eq!(
            run(port.list_handbook_editors()),
            Err(AppsError::Unavailable("malformed handbook editors".into()))
        );
    }

    #[test]
    fn create_handbook_article_posts_origin_key_and_checks_receipt() {
        let stub = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"hb-new","revision":1,"status":"draft","version":1}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let receipt = run(port.create_handbook_article(
            "  Leave policy  ",
            HandbookCategory::Policy,
            "Leave body",
            "key-00000001",
        ))
        .expect("receipt");
        assert_eq!(receipt.id, "hb-new");
        assert_eq!(receipt.version, 1);
        assert_eq!(receipt.revision, 1);
        assert_eq!(receipt.status, "draft");
        let calls = calls.lock().expect("calls lock");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/handbook"
        );
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-00000001"));
        assert_eq!(header(&calls[0].2, "origin"), Some("http://127.0.0.1:4100"));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(
            sent,
            serde_json::json!({"title": "Leave policy", "category": "policy", "body": "Leave body"})
        );
    }

    #[test]
    fn create_handbook_article_rejects_invalid_without_a_call_and_maps_forbidden() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.create_handbook_article(
                "   ",
                HandbookCategory::Policy,
                "Body",
                "key-00000001",
            )),
            Err(AppsError::Invalid("handbook title is required".into()))
        );
        assert_eq!(
            run(port.create_handbook_article(
                "Title",
                HandbookCategory::Policy,
                "   ",
                "key-00000001",
            )),
            Err(AppsError::Invalid("handbook body is required".into()))
        );
        assert_eq!(
            run(port.create_handbook_article(
                "Title",
                HandbookCategory::Policy,
                "Body",
                "bad key",
            )),
            Err(AppsError::Invalid("a valid posting key is required".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 0);

        let forbidden = Stub::new(vec![reply(
            403,
            r#"{"error":{"code":"HANDBOOK_EDITOR_REQUIRED","message":"An owner-appointed handbook editor is required."}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], forbidden);
        assert_eq!(
            run(port.create_handbook_article(
                "Title",
                HandbookCategory::Policy,
                "Body",
                "key-00000001",
            )),
            Err(AppsError::Forbidden(
                "An owner-appointed handbook editor is required.".into()
            ))
        );

        let wrong = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"hb-new","revision":1,"status":"published","version":1}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], wrong);
        assert_eq!(
            run(port.create_handbook_article(
                "Title",
                HandbookCategory::Policy,
                "Body",
                "key-00000001",
            )),
            Err(AppsError::Unavailable("malformed handbook receipt".into()))
        );
    }

    #[test]
    fn update_handbook_article_sends_expected_version_and_checks_receipt() {
        let stub = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"hb1","revision":3,"status":"draft","version":3}}"#,
        )]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let receipt = run(port.update_handbook_article(
            "hb1",
            2,
            "Leave policy",
            HandbookCategory::Procedure,
            "New body",
            "key-00000002",
        ))
        .expect("receipt");
        assert_eq!(receipt.version, 3);
        assert_eq!(receipt.revision, 3);
        let calls = calls.lock().expect("calls lock");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/handbook/hb1"
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(
            sent,
            serde_json::json!({"title": "Leave policy", "category": "procedure", "body": "New body", "expectedVersion": 2})
        );

        let stale = Stub::new(vec![reply(
            409,
            r#"{"error":{"code":"VERSION_CONFLICT","message":"conflict"}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stale);
        assert_eq!(
            run(port.update_handbook_article(
                "hb1",
                2,
                "Leave policy",
                HandbookCategory::Procedure,
                "New body",
                "key-00000002",
            )),
            Err(AppsError::Conflict("conflict".into()))
        );

        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.update_handbook_article(
                "hb1",
                0,
                "Leave policy",
                HandbookCategory::Procedure,
                "New body",
                "key-00000002",
            )),
            Err(AppsError::Invalid("handbook version is required".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn set_handbook_action_checks_status_and_revision_receipts() {
        let stub = Stub::new(vec![
            reply(
                200,
                r#"{"data":{"id":"hb1","revision":2,"status":"published","version":3}}"#,
            ),
            reply(
                200,
                r#"{"data":{"id":"hb1","revision":0,"status":"archived","version":4}}"#,
            ),
            reply(
                200,
                r#"{"data":{"id":"hb1","revision":0,"status":"restored","version":5}}"#,
            ),
        ]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let published = run(port.set_handbook_action(
            "hb1",
            HandbookAction::Publish,
            2,
            "key-00000003",
        ))
        .expect("published");
        assert_eq!(published.status, "published");
        assert_eq!(published.version, 3);
        let archived = run(port.set_handbook_action(
            "hb1",
            HandbookAction::Archive,
            3,
            "key-00000004",
        ))
        .expect("archived");
        assert_eq!(archived.revision, 0);
        let restored = run(port.set_handbook_action(
            "hb1",
            HandbookAction::Restore,
            4,
            "key-00000005",
        ))
        .expect("restored");
        assert_eq!(restored.status, "restored");
        let calls = calls.lock().expect("calls lock");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/handbook/hb1/actions"
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(
            sent,
            serde_json::json!({"action": "publish", "expectedVersion": 2})
        );

        let wrong = Stub::new(vec![reply(
            200,
            r#"{"data":{"id":"hb1","revision":9,"status":"archived","version":3}}"#,
        )]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], wrong);
        assert_eq!(
            run(port.set_handbook_action(
                "hb1",
                HandbookAction::Archive,
                2,
                "key-00000006",
            )),
            Err(AppsError::Unavailable("malformed handbook receipt".into()))
        );
    }

    #[test]
    fn set_handbook_editor_checks_zero_and_next_versions() {
        let stub = Stub::new(vec![
            reply(
                200,
                r#"{"data":{"id":"editor2","revision":0,"status":"active","version":1}}"#,
            ),
            reply(
                200,
                r#"{"data":{"id":"editor2","revision":0,"status":"inactive","version":2}}"#,
            ),
        ]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let added = run(port.set_handbook_editor("editor2", true, 0, "key-00000007"))
            .expect("added");
        assert_eq!(added.version, 1);
        assert_eq!(added.status, "active");
        let removed = run(port.set_handbook_editor("editor2", false, 1, "key-00000008"))
            .expect("removed");
        assert_eq!(removed.version, 2);
        assert_eq!(removed.status, "inactive");
        let calls = calls.lock().expect("calls lock");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/handbook/editors"
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(
            sent,
            serde_json::json!({"userId": "editor2", "active": true, "expectedVersion": 0})
        );

        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.set_handbook_editor("", true, 0, "key-00000009")),
            Err(AppsError::Invalid("handbook editor is required".into()))
        );
        assert_eq!(
            run(port.set_handbook_editor("editor2", true, -1, "key-00000009")),
            Err(AppsError::Invalid("handbook version is required".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn handbook_writes_replay_identically_under_the_same_key() {
        let receipt = r#"{"data":{"id":"hb-new","revision":1,"status":"draft","version":1}}"#;
        let stub = Stub::new(vec![reply(200, receipt), reply(200, receipt)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let first = run(port.create_handbook_article(
            "Leave policy",
            HandbookCategory::Policy,
            "Leave body",
            "key-00000010",
        ))
        .expect("first");
        let second = run(port.create_handbook_article(
            "Leave policy",
            HandbookCategory::Policy,
            "Leave body",
            "key-00000010",
        ))
        .expect("second");
        assert_eq!(first, second);
        let calls = calls.lock().expect("calls lock");
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].1, calls[1].1);
        assert_eq!(calls[0].3, calls[1].3);
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            header(&calls[1].2, "idempotency-key")
        );
    }

    #[test]
    fn handbook_create_rejects_empty_slug_without_a_call() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "", vec![], stub);
        assert_eq!(
            run(port.create_handbook_article(
                "Title",
                HandbookCategory::Policy,
                "Body",
                "key-00000011",
            )),
            Err(AppsError::Invalid("holding slug is required".into()))
        );
        assert_eq!(HANDBOOK_MAX_VERSION, 9_007_199_254_740_991);
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    const APPT_ITEM: &str = r#"{"id":"appt-1","source":"appointments","sourceId":"appt-1","kind":"appointment","title":"Planning","description":"Weekly sync","allDay":false,"startDate":null,"endDate":null,"startsAt":1790000000000,"endsAt":1790003600000,"timezone":"Asia/Bangkok","departmentId":null,"branchId":"branch-1","participants":[{"id":"person-1","name":"Ada"}],"owner":"user-1","status":"scheduled","version":3,"permittedActions":["appointment.reschedule","appointment.cancelled","appointment.completed","appointment.no_show","appointment.respond","appointment.reminder.set"],"warnings":[],"history":[{"action":"appointment.save","actor":"user-1","at":100}],"myResponse":"pending","occurrenceId":null,"seriesId":"series-1","details":{"location":"Room A","meetingUrl":"","guests":[],"private":true,"organizerPersonId":"person-1","attendees":[{"userId":"user-1","name":"Ada","attendance":"organizer","response":"accepted"}]}}"#;

    const ANN_ITEM: &str = r#"{"id":"ann-1","source":"announcements","sourceId":"ann-1","kind":"announcement","title":"Holiday","allDay":true,"startDate":"2026-12-24","endDate":"2026-12-26","startsAt":null,"endsAt":null,"timezone":"Asia/Bangkok","departmentId":null,"branchId":null,"participants":[],"owner":"user-1","status":"published","version":2,"permittedActions":["announcement.save","announcement.reschedule","announcement.withdrawn"],"warnings":[],"history":[]}"#;

    fn cal_page_body(item: &str) -> String {
        let mut body = String::from(
            "{\"data\":{\"query\":{},\"from\":\"2026-12-01\",\"to\":\"2026-12-08\",\"items\":[",
        );
        body.push_str(item);
        body.push_str(
            "],\"nextCursor\":5,\"sources\":[{\"source\":\"appointments\",\"status\":\"ready\"}],\"coverage\":{\"shifts\":0,\"assigned\":0,\"open\":0,\"warnings\":1,\"partial\":false},\"selfPersonId\":\"person-1\",\"canManageRoster\":true,\"canSchedule\":true,\"canAnnounce\":false,\"teamDefault\":false}}",
        );
        body
    }

    fn cal_receipt_body(id: &str, version: i64, status: &str) -> String {
        format!(r#"{{"data":{{"id":"{id}","version":{version},"status":"{status}","warnings":[]}}}}"#)
    }

    fn cal_timed_draft() -> CalAppointmentDraft {
        CalAppointmentDraft {
            organizer_person_id: Some("person-1".to_owned()),
            participant_ids: vec!["person-1".to_owned()],
            attendees: Some(vec![CalAttendeeInput {
                user_id: "user-9".to_owned(),
                attendance: CalAttendance::Optional,
            }]),
            title: "  Planning  ".to_owned(),
            description: "Weekly sync".to_owned(),
            start_local: Some("2026-12-02T09:00".to_owned()),
            end_local: Some("2026-12-02T10:00".to_owned()),
            all_day: false,
            start_date: None,
            end_date: None,
            recurrence: Some(CalRecurrence {
                frequency: "weekly".to_owned(),
                interval_count: 1,
                weekdays: vec![1, 3],
                end_kind: "count".to_owned(),
                occurrence_count: Some(4),
                until_date: None,
            }),
            timezone: "Asia/Bangkok".to_owned(),
            location: "Room A".to_owned(),
            meeting_url: "https://meet.example.test/abc".to_owned(),
            private: false,
            guests: vec![CalGuest {
                name: "Guest One".to_owned(),
                email: "guest@example.test".to_owned(),
                phone: String::new(),
            }],
        }
    }

    #[test]
    fn list_appointments_parses_page_and_posts_query() {
        let stub = Stub::new(vec![reply(200, &cal_page_body(APPT_ITEM))]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let query = CalQuery {
            date: Some("2026-12-01".to_owned()),
            mode: Some(CalMode::Mine),
            search: "plan".to_owned(),
            cursor: 5,
            limit: 50,
            ..CalQuery::default()
        };
        let page = run(port.list_appointments(&query)).expect("page");
        assert_eq!(page.items.len(), 1);
        let item = &page.items[0];
        assert_eq!(item.id, "appt-1");
        assert_eq!(item.kind, "appointment");
        assert_eq!(item.version, 3);
        assert_eq!(item.my_response.as_deref(), Some("pending"));
        assert_eq!(item.details.as_ref().expect("details").location.as_deref(), Some("Room A"));
        assert_eq!(item.details.as_ref().expect("details").attendees[0].attendance, "organizer");
        assert_eq!(page.next_cursor, Some(5));
        assert!(page.can_schedule);
        assert!(!page.can_announce);
        assert_eq!(page.self_person_id.as_deref(), Some("person-1"));
        let calls = calls.lock().expect("calls lock");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.starts_with("http://127.0.0.1:4100/api/v1/holdings/acme/calendar/appointments?"));
        assert!(calls[0].1.contains("date=2026-12-01"));
        assert!(calls[0].1.contains("view=week"));
        assert!(calls[0].1.contains("mode=mine"));
        assert!(calls[0].1.contains("search=plan"));
        assert!(calls[0].1.contains("cursor=5"));
        assert!(calls[0].1.contains("limit=50"));
    }

    #[test]
    fn list_appointments_rejects_malformed_pages() {
        let variants = [
            cal_page_body(&APPT_ITEM.replace("\"appointment\"", "\"announcement\"")),
            cal_page_body(&format!("{APPT_ITEM},{APPT_ITEM}")),
            cal_page_body(APPT_ITEM).replace("\"nextCursor\":5", "\"nextCursor\":10001"),
            cal_page_body(APPT_ITEM).replace("\"canSchedule\":true,", ""),
            cal_page_body(APPT_ITEM).replace("\"ready\"", "\"broken\""),
            cal_page_body(APPT_ITEM).replace("\"version\":3", "\"version\":0"),
            cal_page_body(APPT_ITEM).replace("\"from\":\"2026-12-01\"", "\"from\":\"2026-02-30\""),
        ];
        for body in variants {
            let stub = Stub::new(vec![reply(200, &body)]);
            let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
            assert!(
                matches!(
                    run(port.list_appointments(&CalQuery::default())),
                    Err(AppsError::Unavailable(_))
                ),
                "body: {body}"
            );
        }
    }

    #[test]
    fn list_appointments_accepts_redacted_zero_version_busy_rows() {
        let mut redacted = APPT_ITEM
            .replace("\"version\":3", "\"version\":0")
            .replace(
                "\"permittedActions\":[\"appointment.reschedule\",\"appointment.cancelled\",\"appointment.completed\",\"appointment.no_show\",\"appointment.respond\",\"appointment.reminder.set\"]",
                "\"permittedActions\":[]",
            );
        redacted.pop();
        redacted.push_str(",\"redacted\":true}");
        let stub = Stub::new(vec![reply(200, &cal_page_body(&redacted))]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let page = run(port.list_appointments(&CalQuery::default())).expect("redacted page");
        assert_eq!(page.items.len(), 1);
        assert!(page.items[0].redacted);
        assert_eq!(page.items[0].version, 0);
        assert!(page.items[0].permitted_actions.is_empty());

        let acted = redacted.replace(
            "\"permittedActions\":[]",
            "\"permittedActions\":[\"appointment.save\"]",
        );
        let stub = Stub::new(vec![reply(200, &cal_page_body(&acted))]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert!(matches!(
            run(port.list_appointments(&CalQuery::default())),
            Err(AppsError::Unavailable(_))
        ));
    }

    #[test]
    fn list_calendar_rejects_invalid_queries_without_a_call() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let queries = [
            CalQuery { date: Some("2026-02-30".to_owned()), ..CalQuery::default() },
            CalQuery { person: Some("bad person".to_owned()), ..CalQuery::default() },
            CalQuery { limit: 0, ..CalQuery::default() },
            CalQuery { cursor: 10_001, ..CalQuery::default() },
            CalQuery { search: "x".repeat(101), ..CalQuery::default() },
            CalQuery { timezone: "Bad Zone!".to_owned(), ..CalQuery::default() },
        ];
        for query in &queries {
            assert!(
                matches!(run(port.list_appointments(query)), Err(AppsError::Invalid(_))),
                "query: {query:?}"
            );
            assert!(
                matches!(run(port.list_announcements(query)), Err(AppsError::Invalid(_))),
                "query: {query:?}"
            );
        }
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn list_announcements_and_published_parse() {
        let page_body = cal_page_body(ANN_ITEM).replace("\"source\":\"appointments\"", "\"source\":\"announcements\"");
        let stub = Stub::new(vec![reply(200, &page_body)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let page = run(port.list_announcements(&CalQuery::default())).expect("page");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].kind, "announcement");
        assert_eq!(page.items[0].status, "published");
        assert_eq!(page.items[0].start_date.as_deref(), Some("2026-12-24"));
        let calls = calls.lock().expect("calls lock");
        assert!(calls[0].1.contains("/calendar/announcements?"));

        let pub_body = format!(
            r#"{{"data":{{"items":[{ANN_ITEM}],"sources":[{{"source":"announcements","status":"ready"}}]}}}}"#
        );
        let stub = Stub::new(vec![reply(200, &pub_body)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let published = run(port.list_published_announcements()).expect("published");
        assert_eq!(published.items.len(), 1);
        assert_eq!(published.items[0].id, "ann-1");
        assert_eq!(published.sources.len(), 1);
        let calls = calls.lock().expect("calls lock");
        assert!(calls[0].1.ends_with("/calendar/announcements?published=true"));
    }

    #[test]
    fn list_hierarchy_parses_and_rejects_bad_pages() {
        let body = r#"{"data":{"nodes":[{"id":"node-1","parentId":null,"name":"Acme","kind":"company","branchId":null,"inScope":true}],"people":[{"id":"person-1","name":"Ada","userId":"user-1","departmentId":"dept-1","branchId":null,"managerId":null,"status":"active"}],"nextCursor":null,"selfPersonId":"person-1"}}"#;
        let stub = Stub::new(vec![reply(200, body)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let page = run(port.list_calendar_hierarchy(0, "ada", 200)).expect("hierarchy");
        assert_eq!(page.nodes.len(), 1);
        assert_eq!(page.nodes[0].name, "Acme");
        assert_eq!(page.people.len(), 1);
        assert_eq!(page.people[0].user_id.as_deref(), Some("user-1"));
        assert_eq!(page.next_cursor, None);
        let calls = calls.lock().expect("calls lock");
        assert!(calls[0].1.contains("/calendar/hierarchy?cursor=0&limit=200&search=ada"));

        let dupe = body.replace("\"status\":\"active\"", "\"status\":\"active\"},{\"id\":\"person-1\",\"name\":\"Ada\",\"userId\":null,\"departmentId\":null,\"branchId\":null,\"managerId\":null,\"status\":\"active\"");
        let stub = Stub::new(vec![reply(200, &dupe)]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert!(matches!(
            run(port.list_calendar_hierarchy(0, "", 200)),
            Err(AppsError::Unavailable(_))
        ));

        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert!(matches!(
            run(port.list_calendar_hierarchy(0, "", 0)),
            Err(AppsError::Invalid(_))
        ));
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn create_announcement_posts_action_key_origin_and_receipt() {
        let stub = Stub::new(vec![reply(200, &cal_receipt_body("calendar-key-0001", 1, "draft"))]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let receipt = run(port.create_announcement(
            "branch-1",
            "  Holiday notice  ",
            "  Closed on Friday. ",
            "2026-12-24",
            "2026-12-26",
            "key-00000020",
        ))
        .expect("receipt");
        assert_eq!(receipt.id, "calendar-key-0001");
        assert_eq!(receipt.version, 1);
        assert_eq!(receipt.status, "draft");
        let calls = calls.lock().expect("calls lock");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0].1.ends_with("/calendar/announcements"));
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-00000020"));
        assert_eq!(header(&calls[0].2, "origin"), Some("http://127.0.0.1:4100"));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "announcement.save");
        assert_eq!(sent["audienceId"], "branch-1");
        assert_eq!(sent["title"], "Holiday notice");
        assert_eq!(sent["content"], "Closed on Friday.");
        assert_eq!(sent["startDate"], "2026-12-24");
        assert!(sent.get("id").is_none());
        assert!(sent.get("expectedVersion").is_none());
    }

    #[test]
    fn announcement_writes_reject_invalid_without_a_call() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let long = "x".repeat(5001);
        assert!(matches!(
            run(port.create_announcement("branch-1", "  ", "Body", "2026-12-24", "2026-12-26", "key-00000021")),
            Err(AppsError::Invalid(_))
        ));
        assert!(matches!(
            run(port.create_announcement("branch-1", "Title", &long, "2026-12-24", "2026-12-26", "key-00000021")),
            Err(AppsError::Invalid(_))
        ));
        assert!(matches!(
            run(port.create_announcement("bad id", "Title", "Body", "2026-12-24", "2026-12-26", "key-00000021")),
            Err(AppsError::Invalid(_))
        ));
        assert!(matches!(
            run(port.create_announcement("branch-1", "Title", "Body", "2026-12-26", "2026-12-24", "key-00000021")),
            Err(AppsError::Invalid(_))
        ));
        assert!(matches!(
            run(port.set_announcement_status("ann-1", 2, CalAnnouncementStatus::Draft, "key-00000021")),
            Err(AppsError::Invalid(_))
        ));
        assert!(matches!(
            run(port.reschedule_announcement("ann-1", 2, CalAnnouncementStatus::Withdrawn, "2026-12-24", "2026-12-26", "key-00000021")),
            Err(AppsError::Invalid(_))
        ));
        assert!(matches!(
            run(port.set_announcement_status("ann-1", 0, CalAnnouncementStatus::Published, "key-00000021")),
            Err(AppsError::Invalid(_))
        ));
        assert!(matches!(
            run(port.create_announcement("branch-1", "Title", "Body", "2026-12-24", "2026-12-26", "short")),
            Err(AppsError::Invalid(_))
        ));
        assert_eq!(calls.lock().expect("calls lock").len(), 0);

        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "", vec![], stub);
        assert_eq!(
            run(port.create_announcement("branch-1", "Title", "Body", "2026-12-24", "2026-12-26", "key-00000021")),
            Err(AppsError::Invalid("holding slug is required".into()))
        );
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn announcement_writes_check_receipts_and_map_errors() {
        let stub = Stub::new(vec![reply(200, &cal_receipt_body("ann-1", 4, "published"))]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let receipt = run(port.update_announcement(
            "ann-1",
            3,
            CalAnnouncementStatus::Published,
            "branch-1",
            "Title",
            "Body",
            "2026-12-24",
            "2026-12-26",
            "key-00000022",
        ))
        .expect("receipt");
        assert_eq!(receipt.version, 4);
        assert_eq!(receipt.status, "published");

        let stub = Stub::new(vec![reply(200, &cal_receipt_body("ann-1", 5, "published"))]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.update_announcement(
                "ann-1",
                3,
                CalAnnouncementStatus::Published,
                "branch-1",
                "Title",
                "Body",
                "2026-12-24",
                "2026-12-26",
                "key-00000022",
            )),
            Err(AppsError::Unavailable("malformed calendar receipt".into()))
        );

        let stub = Stub::new(vec![reply(200, &cal_receipt_body("ann-1", 4, "draft"))]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.set_announcement_status("ann-1", 3, CalAnnouncementStatus::Published, "key-00000022")),
            Err(AppsError::Unavailable("malformed calendar receipt".into()))
        );

        let conflict = r#"{"error":{"code":"VERSION_CONFLICT","message":"changed"}}"#;
        let stub = Stub::new(vec![reply(409, conflict)]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.set_announcement_status("ann-1", 3, CalAnnouncementStatus::Withdrawn, "key-00000022")),
            Err(AppsError::Conflict("changed".into()))
        );

        let denied = r#"{"error":{"code":"PERMISSION_REQUIRED","message":"no role"}}"#;
        let stub = Stub::new(vec![reply(403, denied)]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.create_announcement("branch-1", "Title", "Body", "2026-12-24", "2026-12-26", "key-00000022")),
            Err(AppsError::Forbidden("no role".into()))
        );
    }

    #[test]
    fn create_appointment_posts_timed_body_and_checks_receipt() {
        let warned = r#"{"data":{"id":"calendar-key-0001","version":1,"status":"scheduled","warnings":["An attendee is unavailable during this time."]}}"#;
        let stub = Stub::new(vec![reply(200, warned)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let draft = cal_timed_draft();
        let receipt = run(port.create_appointment(&draft, "key-00000030")).expect("receipt");
        assert_eq!(receipt.version, 1);
        assert_eq!(receipt.status, "scheduled");
        assert_eq!(receipt.warnings.len(), 1);
        let calls = calls.lock().expect("calls lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].1.ends_with("/calendar/appointments"));
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-00000030"));
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["action"], "appointment.save");
        assert_eq!(sent["title"], "Planning");
        assert_eq!(sent["startLocal"], "2026-12-02T09:00");
        assert_eq!(sent["endLocal"], "2026-12-02T10:00");
        assert_eq!(sent["allDay"], false);
        assert_eq!(sent["timezone"], "Asia/Bangkok");
        assert_eq!(sent["organizerPersonId"], "person-1");
        assert_eq!(sent["participantIds"][0], "person-1");
        assert_eq!(sent["attendees"][0]["userId"], "user-9");
        assert_eq!(sent["attendees"][0]["attendance"], "optional");
        assert_eq!(sent["guests"][0]["email"], "guest@example.test");
        assert_eq!(sent["recurrence"]["frequency"], "weekly");
        assert_eq!(sent["recurrence"]["occurrenceCount"], 4);
        assert!(sent.get("id").is_none());
        assert!(sent.get("expectedVersion").is_none());
        assert!(sent.get("startDate").is_none());
    }

    #[test]
    fn appointment_save_rejects_invalid_without_a_call() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let mut bad = cal_timed_draft();
        bad.title = "  ".to_owned();
        assert!(matches!(run(port.create_appointment(&bad, "key-00000031")), Err(AppsError::Invalid(_))));

        let mut bad = cal_timed_draft();
        bad.end_local = Some("2026-12-02T09:00".to_owned());
        assert!(matches!(run(port.create_appointment(&bad, "key-00000031")), Err(AppsError::Invalid(_))));

        let mut bad = cal_timed_draft();
        bad.start_local = Some("2026-12-02 09:00".to_owned());
        assert!(matches!(run(port.create_appointment(&bad, "key-00000031")), Err(AppsError::Invalid(_))));

        let mut bad = cal_timed_draft();
        bad.timezone = "Bad Zone!".to_owned();
        assert!(matches!(run(port.create_appointment(&bad, "key-00000031")), Err(AppsError::Invalid(_))));

        let mut bad = cal_timed_draft();
        bad.meeting_url = "ftp://meet.example.test/abc".to_owned();
        assert!(matches!(run(port.create_appointment(&bad, "key-00000031")), Err(AppsError::Invalid(_))));

        let mut bad = cal_timed_draft();
        bad.guests[0].email = "a@@b".to_owned();
        assert!(matches!(run(port.create_appointment(&bad, "key-00000031")), Err(AppsError::Invalid(_))));

        let mut bad = cal_timed_draft();
        bad.participant_ids = (0..101).map(|index| format!("person-{index}")).collect();
        assert!(matches!(run(port.create_appointment(&bad, "key-00000031")), Err(AppsError::Invalid(_))));

        let mut bad = cal_timed_draft();
        bad.attendees = Some(vec![CalAttendeeInput {
            user_id: "user-9".to_owned(),
            attendance: CalAttendance::Organizer,
        }]);
        assert!(matches!(run(port.create_appointment(&bad, "key-00000031")), Err(AppsError::Invalid(_))));

        let mut bad = cal_timed_draft();
        bad.recurrence.as_mut().expect("recurrence").occurrence_count = None;
        assert!(matches!(run(port.create_appointment(&bad, "key-00000031")), Err(AppsError::Invalid(_))));

        let mut bad = cal_timed_draft();
        bad.all_day = true;
        bad.start_date = Some("2026-12-02".to_owned());
        bad.end_date = Some("2026-12-02".to_owned());
        assert!(matches!(run(port.create_appointment(&bad, "key-00000031")), Err(AppsError::Invalid(_))));

        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn create_appointment_all_day_posts_dates() {
        let stub = Stub::new(vec![reply(200, &cal_receipt_body("calendar-key-0002", 1, "scheduled"))]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let mut draft = cal_timed_draft();
        draft.all_day = true;
        draft.start_local = None;
        draft.end_local = None;
        draft.start_date = Some("2026-12-02".to_owned());
        draft.end_date = Some("2026-12-04".to_owned());
        draft.recurrence = None;
        draft.attendees = None;
        let receipt = run(port.create_appointment(&draft, "key-00000032")).expect("receipt");
        assert_eq!(receipt.status, "scheduled");
        let calls = calls.lock().expect("calls lock");
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent json");
        assert_eq!(sent["allDay"], true);
        assert_eq!(sent["startDate"], "2026-12-02");
        assert_eq!(sent["endDate"], "2026-12-04");
        assert!(sent.get("startLocal").is_none());
        assert!(sent.get("recurrence").is_none());
        assert!(sent.get("attendees").is_none());
    }

    #[test]
    fn appointment_update_reschedule_status_respond_reminder_round_trip() {
        let stub = Stub::new(vec![
            reply(200, &cal_receipt_body("appt-1", 4, "scheduled")),
            reply(200, &cal_receipt_body("appt-1", 5, "scheduled")),
            reply(200, &cal_receipt_body("appt-1", 6, "cancelled")),
            reply(200, &cal_receipt_body("appt-1", 7, "scheduled")),
            reply(200, &cal_receipt_body("appt-1", 8, "scheduled")),
            reply(200, &cal_receipt_body("appt-1", 9, "scheduled")),
        ]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let draft = cal_timed_draft();
        let updated = run(port.update_appointment("appt-1", 3, &draft, "key-00000040")).expect("update");
        assert_eq!(updated.version, 4);
        let moved = run(port.reschedule_appointment(
            "appt-1",
            4,
            "scheduled",
            "2026-12-03T09:00",
            "2026-12-03T10:00",
            "Asia/Bangkok",
            Some("2026-12-02T09:00"),
            Some(CalScope::Single),
            "key-00000041",
        ))
        .expect("reschedule");
        assert_eq!(moved.version, 5);
        let cancelled = run(port.set_appointment_status(
            "appt-1",
            5,
            CalAppointmentStatus::Cancelled,
            None,
            None,
            "key-00000042",
        ))
        .expect("status");
        assert_eq!(cancelled.status, "cancelled");
        let scoped_back = run(port.set_appointment_status(
            "appt-1",
            6,
            CalAppointmentStatus::Cancelled,
            Some("2026-12-02T09:00"),
            Some(CalScope::Future),
            "key-00000043",
        ))
        .expect("scoped status wrongly rejected");
        assert_eq!(scoped_back.status, "scheduled");
        let responded = run(port.respond_appointment(
            "appt-1",
            7,
            CalResponse::Tentative,
            Some("2026-12-02T09:00"),
            CalScope::Single,
            "key-00000044",
        ))
        .expect("respond");
        assert_eq!(responded.version, 8);
        let reminded = run(port.set_appointment_reminder("appt-1", 8, None, "key-00000045")).expect("reminder");
        assert_eq!(reminded.version, 9);

        let calls = calls.lock().expect("calls lock");
        assert_eq!(calls.len(), 6);
        let sent: Vec<Value> = calls
            .iter()
            .map(|call| serde_json::from_str(&call.3).expect("sent json"))
            .collect();
        assert_eq!(sent[0]["action"], "appointment.save");
        assert_eq!(sent[0]["id"], "appt-1");
        assert_eq!(sent[0]["expectedVersion"], 3);
        assert_eq!(sent[1]["action"], "appointment.reschedule");
        assert_eq!(sent[1]["scope"], "single");
        assert_eq!(sent[1]["occurrenceId"], "2026-12-02T09:00");
        assert_eq!(sent[2]["action"], "appointment.status");
        assert_eq!(sent[2]["status"], "cancelled");
        assert!(sent[2].get("scope").is_none());
        assert_eq!(sent[3]["scope"], "future");
        assert_eq!(sent[4]["action"], "appointment.respond");
        assert_eq!(sent[4]["response"], "tentative");
        assert_eq!(sent[5]["action"], "appointment.reminder.set");
        assert_eq!(sent[5]["minutes"], Value::Null);
    }

    #[test]
    fn appointment_actions_reject_invalid_and_map_errors() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert!(matches!(
            run(port.respond_appointment("appt-1", 3, CalResponse::Accepted, None, CalScope::Future, "key-00000050")),
            Err(AppsError::Invalid(_))
        ));
        assert!(matches!(
            run(port.set_appointment_reminder("appt-1", 3, Some(10081), "key-00000050")),
            Err(AppsError::Invalid(_))
        ));
        assert!(matches!(
            run(port.reschedule_appointment("appt-1", 3, "bogus", "2026-12-03T09:00", "2026-12-03T10:00", "Asia/Bangkok", None, None, "key-00000050")),
            Err(AppsError::Invalid(_))
        ));
        assert!(matches!(
            run(port.set_appointment_status("appt-1", 3, CalAppointmentStatus::Cancelled, Some("2026-12-02"), None, "key-00000050")),
            Err(AppsError::Invalid(_))
        ));
        assert_eq!(calls.lock().expect("calls lock").len(), 0);

        let denied = r#"{"error":{"code":"CALENDAR_FORBIDDEN","message":"not your scope"}}"#;
        let stub = Stub::new(vec![reply(403, denied)]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.respond_appointment("appt-1", 3, CalResponse::Accepted, None, CalScope::Series, "key-00000050")),
            Err(AppsError::Forbidden("not your scope".into()))
        );

        let stub = Stub::new(vec![reply(200, &cal_receipt_body("appt-1", 99, "scheduled"))]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.set_appointment_reminder("appt-1", 3, Some(15), "key-00000050")),
            Err(AppsError::Unavailable("malformed calendar receipt".into()))
        );
    }

    #[test]
    fn appointment_create_replays_identically_under_the_same_key() {
        let body = cal_receipt_body("calendar-key-0003", 1, "scheduled");
        let stub = Stub::new(vec![reply(200, &body), reply(200, &body)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let draft = cal_timed_draft();
        let first = run(port.create_appointment(&draft, "key-00000060")).expect("first");
        let second = run(port.create_appointment(&draft, "key-00000060")).expect("second");
        assert_eq!(first, second);
        let calls = calls.lock().expect("calls lock");
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].1, calls[1].1);
        assert_eq!(calls[0].3, calls[1].3);
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            header(&calls[1].2, "idempotency-key")
        );
    }
}

#[cfg(test)]
mod plan_port_tests {
    use super::*;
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

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn work_json() -> &'static str {
        r#"{"type":"staff_task","id":"task-1","variant":"record","title":"Prepare meeting room","detail":"Check supplies","href":"/staff-tasks/task-1","status":"ready","queue":"todo","dueAt":null,"updatedAt":100,"nextAction":"Open"}"#
    }

    fn plan_body() -> String {
        format!(
            r#"{{"data":{{"date":"2026-09-26","ownerKey":"[\"company\",\"user\"]","version":1,"items":[{{"type":"staff_task","id":"task-1","variant":"record","startMinute":540,"plannedMinutes":60,"sourceUpdatedAt":100,"work":{}}}],"choices":[{}],"hiddenCount":1,"sourcesUnavailable":false}}}}"#,
            work_json(),
            work_json()
        )
    }

    fn save_item() -> PlanSaveItem {
        PlanSaveItem {
            item_type: "staff_task".to_owned(),
            id: "task-1".to_owned(),
            variant: PlanVariant::Record,
            start_minute: Some(540),
            planned_minutes: Some(60),
            source_updated_at: 100,
        }
    }

    #[test]
    fn daily_plan_read_parses_items_choices_and_counts() {
        let stub = Stub::new(vec![reply(200, &plan_body())]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let view = run(port.get_daily_plan("2026-09-26")).expect("plan");
        assert_eq!(view.version, 1);
        assert_eq!(view.hidden_count, 1);
        assert!(!view.sources_unavailable);
        assert_eq!(view.items.len(), 1);
        assert_eq!(view.items[0].start_minute, Some(540));
        assert_eq!(view.items[0].work.title, "Prepare meeting room");
        assert_eq!(view.items[0].work.next_action.as_deref(), Some("Open"));
        assert_eq!(view.choices.len(), 1);
        let calls = calls.lock().expect("calls lock");
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.ends_with("/daily-plan?date=2026-09-26"));
    }

    #[test]
    fn daily_plan_read_rejects_malformed_and_bad_dates_without_partial_rows() {
        let wrong_date = plan_body().replace("2026-09-26", "2026-09-27");
        let stub = Stub::new(vec![reply(200, &wrong_date)]);
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert_eq!(
            run(port.get_daily_plan("2026-09-26")),
            Err(AppsError::Unavailable("malformed daily plan".into()))
        );
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        assert!(matches!(
            run(port.get_daily_plan("2026-02-29")),
            Err(AppsError::Invalid(_))
        ));
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn daily_plan_save_posts_expected_version_and_checks_receipt() {
        let body = r#"{"data":{"date":"2026-09-26","version":2}}"#;
        let stub = Stub::new(vec![reply(200, body), reply(200, body)]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let items = vec![save_item()];
        let first = run(port.save_daily_plan("2026-09-26", 1, &items, "key-00000001"))
            .expect("saved");
        assert_eq!(
            first,
            PlanReceipt {
                date: "2026-09-26".to_owned(),
                version: 2,
            }
        );
        let second = run(port.save_daily_plan("2026-09-26", 1, &items, "key-00000001"))
            .expect("replay");
        assert_eq!(first, second);
        let calls = calls.lock().expect("calls lock");
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0].1.ends_with("/daily-plan"));
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-00000001"));
        assert!(calls[0].3.contains(r#""expectedVersion":1"#));
        assert!(calls[0].3.contains(r#""startMinute":540"#));
        assert_eq!(calls[0].3, calls[1].3);
    }

    #[test]
    fn daily_plan_save_rejects_invalid_locally_without_a_call() {
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub);
        let mut dup = save_item();
        dup.id = "task-1".to_owned();
        assert!(matches!(
            run(port.save_daily_plan("2026-09-26", 1, &[save_item(), dup], "key-00000001")),
            Err(AppsError::Invalid(_))
        ));
        let mut untimed = save_item();
        untimed.planned_minutes = None;
        assert!(matches!(
            run(port.save_daily_plan("2026-09-26", 1, &[untimed], "key-00000001")),
            Err(AppsError::Invalid(_))
        ));
        let mut overflow = save_item();
        overflow.start_minute = Some(1430);
        assert!(matches!(
            run(port.save_daily_plan("2026-09-26", 1, &[overflow], "key-00000001")),
            Err(AppsError::Invalid(_))
        ));
        assert!(matches!(
            run(port.save_daily_plan("2026-09-26", 1, &[save_item()], "short")),
            Err(AppsError::Invalid(_))
        ));
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn daily_plan_errors_map_forbidden_conflict_and_malformed_receipts() {
        let denied = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(
                403,
                r#"{"error":{"code":"PLAN_ITEM_UNAVAILABLE","message":"A planned work item is no longer available to you."}}"#,
            )]),
        );
        assert_eq!(
            run(denied.save_daily_plan("2026-09-26", 1, &[save_item()], "key-00000001")),
            Err(AppsError::Forbidden(
                "A planned work item is no longer available to you.".into()
            ))
        );
        let conflict = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(
                409,
                r#"{"error":{"code":"DAILY_PLAN_VERSION_CONFLICT","message":"The daily plan changed. Reload it before saving."}}"#,
            )]),
        );
        assert!(matches!(
            run(conflict.save_daily_plan("2026-09-26", 1, &[save_item()], "key-00000001")),
            Err(AppsError::Conflict(_))
        ));
        let malformed = HttpAppsPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Stub::new(vec![reply(
                200,
                r#"{"data":{"date":"2026-09-26","version":9}}"#,
            )]),
        );
        assert_eq!(
            run(malformed.save_daily_plan("2026-09-26", 1, &[save_item()], "key-00000001")),
            Err(AppsError::Unavailable(
                "malformed daily plan receipt".into()
            ))
        );
    }
}

#[cfg(test)]
mod executive_port_tests {
    use super::*;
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

    fn port(stub: Stub) -> HttpAppsPort<Stub> {
        HttpAppsPort::new("http://127.0.0.1:4100", "acme", vec![], stub)
    }

    const LIBRARY_BODY: &str = r#"{"data":{"canCreate":true,"reports":[{"id":"report-1","title":"Owner title","description":"Quarterly sales","theme":"pulse","version":4,"updatedAt":123,"owner":true,"shared":false,"widgets":2}],"catalog":[{"id":"invoiced-sales","available":true}],"coverage":{"coverage":"holding"},"eligible":true,"accessSetup":[{"id":"p1","name":"Prim","level":1,"ready":true}]}}"#;

    const VIEW_BODY: &str = r#"{"data":{"id":"report-1","definitionVersion":1,"owner":true,"canEdit":true,"canShare":true,"version":4,"definition":{"title":"Owner title","description":"Quarterly sales","theme":"pulse","accent":"blue","density":"comfortable","navigation":"tabs","appearance":{"font":"inter","corners":"round","surface":"card"},"widgets":[{"id":"w1","title":"Sales","metric":"invoiced-sales","kind":"chart","width":"half","section":"main","description":"Invoiced sales"},{"id":"w2","title":"Stock","metric":"available-stock","kind":"chart","breakdown":"warehouse","comparePeriod":"previous-period","width":"half","section":"main","description":"Available stock"}]},"filters":{"from":"2026-01-01","to":"2026-12-31","currency":"THB"},"lockedFilters":false,"updatedAt":123,"shares":[{"id":"share-1","recipientId":"viewer-1","name":"Viewer One","role":"viewer","mode":"viewer","widgetIds":["w1"],"expiresAt":null,"version":2}],"revisions":[{"version":3,"createdAt":900}]}}"#;

    const DATA_BODY: &str = r#"{"data":{"metrics":{"invoiced-sales":{"total":1500}},"comparisons":{"w2":{"metric":"available-stock"}},"documents":{"w3":{"title":"People"}},"updatedAt":456,"version":4,"shareVersion":0,"mode":"owner"}}"#;

    #[test]
    fn list_executive_reports_parses_library_and_url() {
        let stub = Stub::new(vec![reply(200, LIBRARY_BODY)]);
        let calls = stub.calls.clone();
        let library = run(port(stub).list_executive_reports()).expect("library");
        assert!(library.can_create);
        assert!(library.eligible);
        assert_eq!(library.reports.len(), 1);
        assert_eq!(library.reports[0].title, "Owner title");
        assert_eq!(library.reports[0].widgets, 2);
        assert_eq!(library.catalog.len(), 1);
        assert_eq!(library.access_setup[0].name, "Prim");
        let calls = calls.lock().expect("calls lock");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/executive"
        );
    }

    #[test]
    fn list_executive_reports_rejects_malformed_without_partial_rows() {
        let missing = r#"{"data":{"canCreate":true,"eligible":true}}"#;
        assert!(matches!(
            run(port(Stub::new(vec![reply(200, missing)])).list_executive_reports()),
            Err(AppsError::Unavailable(_))
        ));
        let bad_row = LIBRARY_BODY.replace("\"widgets\":2", "\"widgets\":\"two\"");
        assert!(matches!(
            run(port(Stub::new(vec![reply(200, &bad_row)])).list_executive_reports()),
            Err(AppsError::Unavailable(_))
        ));
        let dupe = LIBRARY_BODY.replace(
            "\"shared\":false,\"widgets\":2}]",
            "\"shared\":false,\"widgets\":2},{\"id\":\"report-1\",\"title\":\"Again\",\"description\":\"\",\"theme\":\"pulse\",\"version\":1,\"updatedAt\":1,\"owner\":false,\"shared\":true,\"widgets\":0}]",
        );
        assert!(matches!(
            run(port(Stub::new(vec![reply(200, &dupe)])).list_executive_reports()),
            Err(AppsError::Unavailable(_))
        ));
        assert_eq!(
            run(port(Stub::new(vec![reply(
                403,
                r#"{"error":{"code":"FORBIDDEN","message":"no"}}"#
            )]))
            .list_executive_reports()),
            Err(AppsError::Forbidden("no".to_owned()))
        );
    }

    #[test]
    fn get_executive_report_parses_view_and_code_aware_not_found() {
        let stub = Stub::new(vec![reply(200, VIEW_BODY)]);
        let calls = stub.calls.clone();
        let report = run(port(stub).get_executive_report("report-1"))
            .expect("view")
            .expect("present");
        assert!(report.owner);
        assert!(report.can_share);
        assert_eq!(report.definition.widgets.len(), 2);
        assert_eq!(
            report.definition.widgets[1].breakdown.as_deref(),
            Some("warehouse")
        );
        assert_eq!(
            report.definition.appearance.as_ref().map(|a| a.font.as_str()),
            Some("inter")
        );
        assert_eq!(report.shares[0].widget_ids, vec!["w1".to_owned()]);
        assert_eq!(report.shares[0].expires_at, None);
        assert_eq!(report.revisions[0].version, 3);
        let calls = calls.lock().expect("calls lock");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/executive/report-1"
        );
        drop(calls);
        let absent = Stub::new(vec![reply(
            404,
            r#"{"error":{"code":"REPORT_NOT_FOUND","message":"This report is unavailable or has not been shared with you."}}"#,
        )]);
        assert_eq!(
            run(port(absent).get_executive_report("gone")),
            Ok(None)
        );
        let generic = Stub::new(vec![reply(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        )]);
        assert_eq!(
            run(port(generic).get_executive_report("gone")),
            Err(AppsError::NotFound)
        );
        let wrong_id = VIEW_BODY.replace("\"id\":\"report-1\"", "\"id\":\"other\"");
        assert!(matches!(
            run(port(Stub::new(vec![reply(200, &wrong_id)])).get_executive_report("report-1")),
            Err(AppsError::Unavailable(_))
        ));
    }

    #[test]
    fn get_executive_report_rejects_bad_definition_without_a_call_on_blank_id() {
        let bad_widget = VIEW_BODY.replace("\"width\":\"half\"", "\"width\":3");
        assert!(matches!(
            run(port(Stub::new(vec![reply(200, &bad_widget)])).get_executive_report("report-1")),
            Err(AppsError::Unavailable(_))
        ));
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        assert!(matches!(
            run(port(stub).get_executive_report("")),
            Err(AppsError::Invalid(_))
        ));
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
    }

    #[test]
    fn get_executive_data_parses_maps_and_sends_filters() {
        let stub = Stub::new(vec![reply(200, DATA_BODY)]);
        let calls = stub.calls.clone();
        let filters = ExecutiveFilters {
            from: "2026-01-01".to_owned(),
            to: "2026-01-31".to_owned(),
            currency: "THB".to_owned(),
        };
        let data = run(port(stub).get_executive_data("report-1", Some(&filters)))
            .expect("data");
        assert_eq!(data.mode, "owner");
        assert_eq!(data.version, 4);
        assert_eq!(data.share_version, 0);
        assert_eq!(data.metrics.len(), 1);
        assert!(data.documents.contains_key("w3"));
        let calls = calls.lock().expect("calls lock");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/executive/report-1/data?from=2026-01-01&to=2026-01-31&currency=THB"
        );
        drop(calls);
        let plain = run(
            port(Stub::new(vec![reply(200, DATA_BODY)])).get_executive_data("report-1", None),
        )
        .expect("stored data");
        assert_eq!(plain.updated_at, 456);
    }

    #[test]
    fn get_executive_data_validates_filters_without_a_call() {
        for filters in [
            ExecutiveFilters {
                from: "2026-01-01".to_owned(),
                to: "2027-01-03".to_owned(),
                currency: "THB".to_owned(),
            },
            ExecutiveFilters {
                from: "2026-01-01".to_owned(),
                to: "2026-01-31".to_owned(),
                currency: "thb".to_owned(),
            },
            ExecutiveFilters {
                from: "2026-02-30".to_owned(),
                to: "2026-03-31".to_owned(),
                currency: "THB".to_owned(),
            },
            ExecutiveFilters {
                from: "2026-12-31".to_owned(),
                to: "2026-01-01".to_owned(),
                currency: "THB".to_owned(),
            },
        ] {
            let stub = Stub::new(vec![]);
            let calls = stub.calls.clone();
            assert!(matches!(
                run(port(stub).get_executive_data("report-1", Some(&filters))),
                Err(AppsError::Invalid(_))
            ));
            assert_eq!(calls.lock().expect("calls lock").len(), 0);
        }
    }

    #[test]
    fn get_executive_data_maps_conflict_and_denied() {
        let conflict = Stub::new(vec![reply(
            409,
            r#"{"error":{"code":"REPORT_CHANGED","message":"Report access or design changed. Refresh to continue."}}"#,
        )]);
        assert!(matches!(
            run(port(conflict).get_executive_data("report-1", None)),
            Err(AppsError::Conflict(_))
        ));
        let denied = Stub::new(vec![reply(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"no"}}"#,
        )]);
        assert_eq!(
            run(port(denied).get_executive_data("report-1", None)),
            Err(AppsError::Forbidden("no".to_owned()))
        );
        let down = Stub::new(vec![]);
        assert!(matches!(
            run(port(down).get_executive_data("report-1", None)),
            Err(AppsError::Unavailable(_))
        ));
    }

    fn downtime_query() -> ExecutiveDowntimeQuery {
        ExecutiveDowntimeQuery {
            filters: ExecutiveFilters {
                from: "2026-01-01".to_owned(),
                to: "2026-01-31".to_owned(),
                currency: "THB".to_owned(),
            },
            query: "Pump".to_owned(),
            cursor: None,
            limit: 25,
        }
    }

    const DOWNTIME_SEARCH_BODY: &str = r#"{"data":{"provider":"maintenance-downtime-work-orders","metric":"asset-downtime","fields":["title","status","asset_code","asset_name","downtime_started_at","downtime_ended_at","version"],"items":[{"id":"work-1","title":"Fix pump","status":"completed","asset_code":"AST-1","asset_name":"Pump","downtime_started_at":1000,"downtime_ended_at":4600,"version":3,"href":"/maintenance/work-1","label":"Fix pump","summary":"AST-1 · Pump · completed"}],"hasMore":false,"nextCursor":null,"queryHash":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"}}"#;

    const DOWNTIME_READ_BODY: &str = r#"{"data":{"provider":"maintenance-downtime-work-orders","metric":"asset-downtime","fields":["title","status","asset_code","asset_name","downtime_started_at","downtime_ended_at","version"],"record":{"id":"work-1","title":"Fix pump","status":"completed","asset_code":"AST-1","asset_name":"Pump","downtime_started_at":1000,"downtime_ended_at":4600,"duration_ms":"3600","version":3,"href":"/maintenance/work-1"},"queryHash":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"}}"#;

    #[test]
    fn downtime_search_parses_and_sends_report_scoped_url() {
        let stub = Stub::new(vec![reply(200, DOWNTIME_SEARCH_BODY)]);
        let calls = stub.calls.clone();
        let page = run(port(stub).search_executive_downtime("report-1", &downtime_query()))
            .expect("downtime page");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "work-1");
        assert_eq!(page.items[0].downtime_ended_at, 4600);
        assert!(!page.has_more);
        assert_eq!(page.next_cursor, None);
        let calls = calls.lock().expect("calls lock");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/executive/report-1/evidence?metric=asset-downtime&from=2026-01-01&to=2026-01-31&currency=THB&query=Pump&limit=25"
        );
    }

    #[test]
    fn downtime_search_rejects_wrong_provider_and_bad_cursor_without_partial_items() {
        let wrong = DOWNTIME_SEARCH_BODY.replace(
            "maintenance-downtime-work-orders",
            "field-service-orders",
        );
        assert!(matches!(
            run(port(Stub::new(vec![reply(200, &wrong)]))
                .search_executive_downtime("report-1", &downtime_query())),
            Err(AppsError::Unavailable(_))
        ));
        let bad_cursor = DOWNTIME_SEARCH_BODY.replace(
            "\"hasMore\":false,\"nextCursor\":null",
            "\"hasMore\":true,\"nextCursor\":null",
        );
        assert!(matches!(
            run(port(Stub::new(vec![reply(200, &bad_cursor)]))
                .search_executive_downtime("report-1", &downtime_query())),
            Err(AppsError::Unavailable(_))
        ));
        let extra = DOWNTIME_SEARCH_BODY.replace(
            "\"label\":\"Fix pump\"",
            "\"label\":\"Fix pump\",\"completion_evidence\":\"secret\"",
        );
        assert!(matches!(
            run(port(Stub::new(vec![reply(200, &extra)]))
                .search_executive_downtime("report-1", &downtime_query())),
            Err(AppsError::Unavailable(_))
        ));
    }

    #[test]
    fn downtime_read_parses_detail_and_sends_record_url() {
        let stub = Stub::new(vec![reply(200, DOWNTIME_READ_BODY)]);
        let calls = stub.calls.clone();
        let query = downtime_query();
        let record = run(port(stub).read_executive_downtime(
            "report-1",
            "work-1",
            &query.filters,
        ))
        .expect("downtime record");
        assert_eq!(record.id, "work-1");
        assert_eq!(record.duration_ms, "3600");
        assert_eq!(record.href, "/maintenance/work-1");
        let calls = calls.lock().expect("calls lock");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/executive/report-1/evidence/asset-downtime/work-1?from=2026-01-01&to=2026-01-31&currency=THB"
        );
    }

    #[test]
    fn downtime_validates_before_send_and_maps_forbidden() {
        let mut bad = downtime_query();
        bad.limit = 51;
        let stub = Stub::new(vec![]);
        let calls = stub.calls.clone();
        assert!(matches!(
            run(port(stub).search_executive_downtime("report-1", &bad)),
            Err(AppsError::Invalid(_))
        ));
        assert_eq!(calls.lock().expect("calls lock").len(), 0);
        let denied = Stub::new(vec![reply(
            403,
            r#"{"error":{"code":"EVIDENCE_FORBIDDEN","message":"no"}}"#,
        )]);
        assert_eq!(
            run(port(denied).search_executive_downtime("report-1", &downtime_query())),
            Err(AppsError::Forbidden("no".to_owned()))
        );
    }

}
