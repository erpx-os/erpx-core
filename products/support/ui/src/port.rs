use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::{Context, ContextIdentity, Transport, TransportResponse};
use erpx_client::legal_wire::scoped_headers;
use erpx_client::wire::{
    command_key, data_envelope, error_code, error_message, escape, public_headers,
    valid_command_key,
};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ticket {
    pub id: String,
    pub title: String,
    pub issue: String,
    pub status: String,
    pub due_date: String,
    pub owner_id: String,
    pub owner_name: String,
    pub customer_name: String,
    pub order_number: String,
    pub resolution: String,
    pub source_kind: String,
    pub version: i64,
    pub managed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Incident {
    pub id: String,
    pub title: String,
    pub impact: String,
    pub severity: String,
    pub status: String,
    pub owner_id: String,
    pub due_date: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketPage {
    pub items: Vec<Ticket>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncidentPage {
    pub items: Vec<Incident>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderSource {
    pub id: String,
    pub number: String,
    pub version: i64,
    pub customer_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketWorkspace {
    pub items: Vec<Ticket>,
    pub can_create: bool,
    pub can_create_order: bool,
    pub own_reports_only: bool,
    pub sources: Vec<OrderSource>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recipient {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContactNote {
    pub id: String,
    pub version: i64,
    pub channel: String,
    pub occurred_at: i64,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketEvent {
    pub id: String,
    pub ticket_id: String,
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub owner_id: Option<String>,
    pub due_date: Option<String>,
    pub status: String,
    pub created_at: i64,
    pub has_evidence: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketDetail {
    pub ticket: Ticket,
    pub can_work: bool,
    pub can_manage: bool,
    pub can_report: bool,
    pub can_confirm: bool,
    pub can_reopen: bool,
    pub has_sla_clock: bool,
    pub sla_policies: Vec<SlaPolicyChoice>,
    pub recipients: Vec<Recipient>,
    pub notes: Vec<ContactNote>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketIncidentLink {
    pub id: String,
    pub title: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketClock {
    pub state: String,
    pub due_at: Option<i64>,
    pub breached_at: Option<i64>,
    pub timezone: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketContext {
    pub incidents: Vec<TicketIncidentLink>,
    pub clock: Option<TicketClock>,
    pub now: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceLink {
    pub kind: String,
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldSupportRead {
    pub id: String,
    pub title: String,
    pub issue: String,
    pub status: String,
    pub source_kind: String,
    pub version: i64,
    pub managed: bool,
    pub history: Vec<TicketEvent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlaPolicyChoice {
    pub id: String,
    pub name: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlaAttach {
    pub expected_version: i64,
    pub policy_id: String,
    pub policy_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlaResult {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlaCalendar {
    pub timezone: String,
    pub weekdays: Vec<i64>,
    pub opens_at_minute: i64,
    pub closes_at_minute: i64,
    pub holidays: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlaPolicySpec {
    pub target_minutes: i64,
    pub pause_while_waiting: bool,
    pub calendar: SlaCalendar,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlaPolicyRecord {
    pub id: String,
    pub name: String,
    pub version: i64,
    pub status: String,
    pub created_by: String,
    pub can_approve: bool,
    pub spec: SlaPolicySpec,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlaAlert {
    pub id: String,
    pub ticket_id: String,
    pub title: String,
    pub breached_at: i64,
    pub version: i64,
    pub acknowledged_by: String,
    pub reason: String,
    pub recipients: i64,
    pub can_ack: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlaClockItem {
    pub id: String,
    pub title: String,
    pub status: String,
    pub owner_id: String,
    pub policy_id: String,
    pub policy_version: i64,
    pub clock_state: String,
    pub due_at: Option<i64>,
    pub breached_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlaWorkspace {
    pub can_manage: bool,
    pub can_create: bool,
    pub now: i64,
    pub policies: Vec<SlaPolicyRecord>,
    pub alerts: Vec<SlaAlert>,
    pub items: Vec<SlaClockItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateSlaPolicy {
    pub name: String,
    pub reason: String,
    pub spec: SlaPolicySpec,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlaPolicyChangeInput {
    Approve {
        expected_version: i64,
        reason: String,
    },
    Retire {
        expected_version: i64,
        reason: String,
    },
}

impl SlaPolicyChangeInput {
    pub fn action(&self) -> &'static str {
        match self {
            Self::Approve { .. } => "approve",
            Self::Retire { .. } => "retire",
        }
    }

    pub fn expected_version(&self) -> i64 {
        match self {
            Self::Approve { expected_version, .. } | Self::Retire { expected_version, .. } => {
                *expected_version
            }
        }
    }

    pub fn reason(&self) -> &str {
        match self {
            Self::Approve { reason, .. } | Self::Retire { reason, .. } => reason,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlaAcknowledge {
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlaPolicyDetail {
    pub id: String,
    pub name: String,
    pub status: String,
    pub version: i64,
    pub created_by: String,
    pub approved_by: String,
    pub approved_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    pub spec: SlaPolicySpec,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlaPolicyWorkItem {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: String,
    pub can_act: bool,
    pub responsible_queue: String,
    pub next_action: String,
    pub blocker: String,
    pub relationships: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceItem {
    pub id: String,
    pub original_name: String,
    pub media_type: String,
    pub bytes: i64,
    pub checksum_sha256: String,
    pub created_at: i64,
    pub created_by: String,
    pub revoked_at: Option<i64>,
    pub legal_hold: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceWorkspace {
    pub items: Vec<EvidenceItem>,
    pub can_change: bool,
    pub can_share: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindEvidence {
    pub expected_version: i64,
    pub attachment_set_ids: Vec<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RevokeEvidence {
    pub expected_version: i64,
    pub attachment_id: String,
    pub reason: String,
}

pub const EVIDENCE_MAX_BYTES: i64 = 10 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceUploadFile {
    pub name: String,
    pub media_type: String,
    pub bytes: std::sync::Arc<Vec<u8>>,
}

impl EvidenceUploadFile {
    pub fn len_bytes(&self) -> i64 {
        self.bytes.len() as i64
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvidencePurpose {
    Internal,
    CustomerShareable,
}

impl EvidencePurpose {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Internal => "internal_evidence",
            Self::CustomerShareable => "customer_shareable",
        }
    }

    pub fn component_ref(&self) -> &'static str {
        match self {
            Self::Internal => "support-evidence:internal_evidence",
            Self::CustomerShareable => "support-evidence:customer_shareable",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key.trim() {
            "internal_evidence" => Some(Self::Internal),
            "customer_shareable" => Some(Self::CustomerShareable),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceSetLink {
    pub id: String,
    pub source_id: Option<String>,
    pub filename: String,
    pub media_type: String,
    pub bytes: Option<i64>,
    pub source_state: Option<String>,
    pub link_state: String,
    pub preview_available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceSet {
    pub id: String,
    pub target_type: String,
    pub target_id: String,
    pub component_kind: String,
    pub component_ref: Option<String>,
    pub purpose_key: String,
    pub expected_target_version: i64,
    pub required_count: i64,
    pub max_files: i64,
    pub state: String,
    pub links: Vec<EvidenceSetLink>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceReservation {
    pub upload_intent_id: String,
    pub attachment_link_id: String,
    pub expires_at: i64,
    pub replay: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceCompletion {
    pub upload_intent_id: String,
    pub attachment_link_id: String,
    pub attachment_set_id: String,
    pub source_id: String,
    pub state: String,
    pub status: String,
    pub replay: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceScan {
    pub source_id: String,
    pub state: String,
}

pub trait BytesTransport: Send + Sync {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<TransportResponse, String>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalTicket {
    pub id: String,
    pub version: i64,
    pub title: String,
    pub status: String,
    pub source_kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalResponse {
    pub id: String,
    pub version: i64,
    pub message: String,
    pub published_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalBinding {
    pub id: String,
    pub ticket_id: String,
    pub ticket_version: i64,
    pub customer_name: String,
    pub email: String,
    pub subject: String,
    pub summary: String,
    pub expires_at: i64,
    pub status: String,
    pub version: i64,
    pub can_approve: bool,
    pub can_reject: bool,
    pub can_revoke: bool,
    pub can_respond: bool,
    pub response: Option<PortalResponse>,
    pub acknowledged_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalWorkspace {
    pub schema_available: bool,
    pub available: bool,
    pub can_prepare: bool,
    pub ticket: Option<PortalTicket>,
    pub bindings: Vec<PortalBinding>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomerPortalFile {
    pub link_id: String,
    pub label: String,
    pub preview_available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomerPortalItem {
    pub id: String,
    pub ticket_id: String,
    pub subject: String,
    pub summary: String,
    pub customer_name: String,
    pub version: i64,
    pub expires_at: i64,
    pub response: Option<PortalResponse>,
    pub acknowledged_at: Option<i64>,
    pub shared_files: Vec<CustomerPortalFile>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomerPortalWorkspace {
    pub schema_available: bool,
    pub context_key: String,
    pub items: Vec<CustomerPortalItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalAcknowledge {
    pub expected_binding_version: i64,
    pub response_id: String,
    pub response_version: i64,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalAcknowledgementResult {
    pub id: String,
    pub binding_id: String,
    pub response_id: String,
    pub response_version: i64,
    pub status: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreatePortalBinding {
    pub ticket_id: String,
    pub ticket_version: i64,
    pub customer_name: String,
    pub email: String,
    pub subject: String,
    pub summary: String,
    pub expires_at: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortalDecisionInput {
    Approve {
        expected_version: i64,
        reason: String,
    },
    Reject {
        expected_version: i64,
        reason: String,
    },
    Revoke {
        expected_version: i64,
        reason: String,
    },
}

impl PortalDecisionInput {
    pub fn action(&self) -> &'static str {
        match self {
            Self::Approve { .. } => "approve",
            Self::Reject { .. } => "reject",
            Self::Revoke { .. } => "revoke",
        }
    }

    pub fn expected_version(&self) -> i64 {
        match self {
            Self::Approve { expected_version, .. }
            | Self::Reject { expected_version, .. }
            | Self::Revoke { expected_version, .. } => *expected_version,
        }
    }

    pub fn reason(&self) -> &str {
        match self {
            Self::Approve { reason, .. }
            | Self::Reject { reason, .. }
            | Self::Revoke { reason, .. } => reason,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalRespond {
    pub expected_binding_version: i64,
    pub expected_response_version: i64,
    pub message: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncidentTicketSource {
    pub id: String,
    pub title: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncidentWorkspace {
    pub items: Vec<Incident>,
    pub tickets: Vec<IncidentTicketSource>,
    pub can_manage: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncidentLink {
    pub id: String,
    pub title: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncidentCandidate {
    pub id: String,
    pub title: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncidentEvent {
    pub id: String,
    pub incident_id: String,
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub created_at: i64,
    pub has_evidence: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncidentDetail {
    pub incident: Incident,
    pub root_cause: String,
    pub mitigation: String,
    pub mitigated_by: String,
    pub links: Vec<IncidentLink>,
    pub recipients: Vec<Recipient>,
    pub candidates: Vec<IncidentCandidate>,
    pub can_manage: bool,
    pub can_work: bool,
    pub can_review: bool,
    pub can_reopen: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateIncident {
    pub ticket_id: String,
    pub ticket_version: i64,
    pub title: String,
    pub impact: String,
    pub severity: String,
    pub owner_id: String,
    pub due_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IncidentChangeInput {
    Start {
        expected_version: i64,
        reason: String,
    },
    Update {
        expected_version: i64,
        reason: String,
    },
    Mitigate {
        expected_version: i64,
        reason: String,
        root_cause: String,
        mitigation: String,
    },
    Reject {
        expected_version: i64,
        reason: String,
    },
    Close {
        expected_version: i64,
        reason: String,
    },
    Reopen {
        expected_version: i64,
        reason: String,
    },
    Cancel {
        expected_version: i64,
        reason: String,
    },
    Reassign {
        expected_version: i64,
        reason: String,
        owner_id: String,
        due_date: String,
    },
    Link {
        expected_version: i64,
        reason: String,
        ticket_id: String,
        ticket_version: i64,
    },
    Unlink {
        expected_version: i64,
        reason: String,
        ticket_id: String,
    },
}

impl IncidentChangeInput {
    pub fn action(&self) -> &'static str {
        match self {
            Self::Start { .. } => "start",
            Self::Update { .. } => "update",
            Self::Mitigate { .. } => "mitigate",
            Self::Reject { .. } => "reject",
            Self::Close { .. } => "close",
            Self::Reopen { .. } => "reopen",
            Self::Cancel { .. } => "cancel",
            Self::Reassign { .. } => "reassign",
            Self::Link { .. } => "link",
            Self::Unlink { .. } => "unlink",
        }
    }

    pub fn expected_version(&self) -> i64 {
        match self {
            Self::Start {
                expected_version, ..
            }
            | Self::Update {
                expected_version, ..
            }
            | Self::Mitigate {
                expected_version, ..
            }
            | Self::Reject {
                expected_version, ..
            }
            | Self::Close {
                expected_version, ..
            }
            | Self::Reopen {
                expected_version, ..
            }
            | Self::Cancel {
                expected_version, ..
            }
            | Self::Reassign {
                expected_version, ..
            }
            | Self::Link {
                expected_version, ..
            }
            | Self::Unlink {
                expected_version, ..
            } => *expected_version,
        }
    }

    pub fn reason(&self) -> &str {
        match self {
            Self::Start { reason, .. }
            | Self::Update { reason, .. }
            | Self::Mitigate { reason, .. }
            | Self::Reject { reason, .. }
            | Self::Close { reason, .. }
            | Self::Reopen { reason, .. }
            | Self::Cancel { reason, .. }
            | Self::Reassign { reason, .. }
            | Self::Link { reason, .. }
            | Self::Unlink { reason, .. } => reason,
        }
    }
}


#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupportSession {
    pub id: String,
    pub ticket_id: String,
    pub ticket_version: i64,
    pub title: String,
    pub order_number: String,
    pub customer_name: String,
    pub requested_for: String,
    pub requested_for_name: String,
    pub reason: String,
    pub status: String,
    pub effective_status: String,
    pub created_by: String,
    pub reviewed_by: String,
    pub expires_at: i64,
    pub version: i64,
    pub can_review: bool,
    pub can_manage: bool,
    pub can_approve: bool,
    pub can_issue_capability: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionTicketSource {
    pub id: String,
    pub title: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionWorkspace {
    pub actor_id: String,
    pub items: Vec<SupportSession>,
    pub tickets: Vec<SessionTicketSource>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionCapability {
    pub id: String,
    pub code: String,
    pub status: String,
    pub reason: String,
    pub issued_by: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionHistoryEvent {
    pub id: String,
    pub version: i64,
    pub action: String,
    pub reason: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionDetail {
    pub session: SupportSession,
    pub capabilities: Vec<SessionCapability>,
    pub history: Vec<SessionHistoryEvent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionReviewEvent {
    pub id: String,
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub status: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionCapabilityEvent {
    pub id: String,
    pub capability_id: String,
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub status: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionReview {
    pub history: Vec<SessionReviewEvent>,
    pub capability_history: Vec<SessionCapabilityEvent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionContextEvidence {
    pub id: String,
    pub original_name: String,
    pub media_type: String,
    pub bytes: i64,
    pub checksum_sha256: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionContext {
    pub session_id: String,
    pub expires_at: i64,
    pub ticket_id: String,
    pub title: String,
    pub ticket_status: String,
    pub order_id: String,
    pub order_number: String,
    pub order_kind: String,
    pub order_state: String,
    pub due_date: String,
    pub currency_code: String,
    pub evidence: Vec<SessionContextEvidence>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateSession {
    pub ticket_id: String,
    pub ticket_version: i64,
    pub requested_for: String,
    pub expires_at: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionChangeInput {
    Approve {
        expected_version: i64,
        reason: String,
    },
    Reject {
        expected_version: i64,
        reason: String,
    },
    Revoke {
        expected_version: i64,
        reason: String,
    },
    IssueCapability {
        expected_version: i64,
        reason: String,
        code: String,
    },
    RevokeCapability {
        expected_version: i64,
        reason: String,
        capability_id: String,
        expected_capability_version: i64,
    },
}

impl SessionChangeInput {
    pub fn action(&self) -> &'static str {
        match self {
            Self::Approve { .. } => "approve",
            Self::Reject { .. } => "reject",
            Self::Revoke { .. } => "revoke",
            Self::IssueCapability { .. } => "issue-capability",
            Self::RevokeCapability { .. } => "revoke-capability",
        }
    }

    pub fn expected_version(&self) -> i64 {
        match self {
            Self::Approve { expected_version, .. }
            | Self::Reject { expected_version, .. }
            | Self::Revoke { expected_version, .. }
            | Self::IssueCapability { expected_version, .. }
            | Self::RevokeCapability { expected_version, .. } => *expected_version,
        }
    }

    pub fn reason(&self) -> &str {
        match self {
            Self::Approve { reason, .. }
            | Self::Reject { reason, .. }
            | Self::Revoke { reason, .. }
            | Self::IssueCapability { reason, .. }
            | Self::RevokeCapability { reason, .. } => reason,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceTeamMemberChoice {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceTeamNodeChoice {
    pub id: String,
    pub kind: String,
    pub display_name: String,
    pub branch_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceTeamCategoryChoice {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamHandler {
    pub user_id: String,
    pub responsibility: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamCoverageRow {
    pub category: String,
    pub scope_kind: String,
    pub scope_node_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceTeam {
    pub id: String,
    pub name: String,
    pub active: bool,
    pub version: i64,
    pub members: Vec<TeamHandler>,
    pub coverage: Vec<TeamCoverageRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceTeamSummary {
    pub id: String,
    pub name: String,
    pub active: bool,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceTeamRevision {
    pub version: i64,
    pub actor_id: String,
    pub created_at: i64,
    pub members: i64,
    pub coverage: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceTeamOptions {
    pub owner: bool,
    pub categories: Vec<ServiceTeamCategoryChoice>,
    pub nodes: Vec<ServiceTeamNodeChoice>,
    pub members: Vec<ServiceTeamMemberChoice>,
    pub teams: Vec<ServiceTeam>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceTeamInput {
    pub name: String,
    pub active: bool,
    pub expected_version: i64,
    pub members: Vec<TeamHandler>,
    pub coverage: Vec<TeamCoverageRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceTeamPreview {
    pub previous_version: i64,
    pub new_version: i64,
    pub warnings: Vec<String>,
    pub effect: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CreateTicket {
    General {
        title: String,
        issue: String,
    },
    Order {
        order_id: String,
        source_version: i64,
        title: String,
        issue: String,
        owner_id: String,
        due_date: String,
    },
    Source {
        kind: String,
        id: String,
        version: i64,
        title: String,
        issue: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeskRequestNode {
    pub id: String,
    pub kind: String,
    pub display_name: String,
    pub branch_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeskRequestOptions {
    pub nodes: Vec<DeskRequestNode>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeskRequestItem {
    pub description: String,
    pub quantity: String,
    pub unit: String,
    pub estimated_cost: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateDeskRequest {
    pub kind: String,
    pub category: String,
    pub title: String,
    pub description: String,
    pub location: String,
    pub impact: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub needed_date: String,
    pub currency: String,
    pub items: Vec<DeskRequestItem>,
    pub parent_request_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeskRequestResult {
    pub id: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeskRequestParent {
    pub id: String,
    pub kind: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeskHandler {
    pub user_id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeskRequestDetail {
    pub id: String,
    pub kind: String,
    pub state: String,
    pub version: i64,
    pub title: String,
    pub actions: Vec<String>,
    pub handlers: Vec<DeskHandler>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TicketChangeInput {
    Start {
        expected_version: i64,
        reason: String,
    },
    WaitCustomer {
        expected_version: i64,
        reason: String,
    },
    Resume {
        expected_version: i64,
        reason: String,
    },
    Resolve {
        expected_version: i64,
        reason: String,
    },
    RejectResolution {
        expected_version: i64,
        reason: String,
    },
    Reopen {
        expected_version: i64,
        reason: String,
    },
    Cancel {
        expected_version: i64,
        reason: String,
    },
    Triage {
        expected_version: i64,
        reason: String,
        owner_id: String,
        due_date: String,
    },
    Reassign {
        expected_version: i64,
        reason: String,
        owner_id: String,
        due_date: String,
    },
    Confirm {
        expected_version: i64,
        reason: String,
        note_id: String,
        note_version: i64,
    },
    ConfirmGeneral {
        expected_version: i64,
        reason: String,
    },
    EditReport {
        expected_version: i64,
        title: String,
        issue: String,
        reason: String,
    },
    WithdrawReport {
        expected_version: i64,
        reason: String,
    },
    AddInformation {
        expected_version: i64,
        reason: String,
    },
}

impl TicketChangeInput {
    pub fn action(&self) -> &'static str {
        match self {
            Self::Start { .. } => "start",
            Self::WaitCustomer { .. } => "wait-customer",
            Self::Resume { .. } => "resume",
            Self::Resolve { .. } => "resolve",
            Self::RejectResolution { .. } => "reject-resolution",
            Self::Reopen { .. } => "reopen",
            Self::Cancel { .. } => "cancel",
            Self::Triage { .. } => "triage",
            Self::Reassign { .. } => "reassign",
            Self::Confirm { .. } => "confirm",
            Self::ConfirmGeneral { .. } => "confirm-general",
            Self::EditReport { .. } => "edit-report",
            Self::WithdrawReport { .. } => "withdraw-report",
            Self::AddInformation { .. } => "add-information",
        }
    }

    pub fn expected_version(&self) -> i64 {
        match self {
            Self::Start {
                expected_version, ..
            }
            | Self::WaitCustomer {
                expected_version, ..
            }
            | Self::Resume {
                expected_version, ..
            }
            | Self::Resolve {
                expected_version, ..
            }
            | Self::RejectResolution {
                expected_version, ..
            }
            | Self::Reopen {
                expected_version, ..
            }
            | Self::Cancel {
                expected_version, ..
            }
            | Self::Triage {
                expected_version, ..
            }
            | Self::Reassign {
                expected_version, ..
            }
            | Self::Confirm {
                expected_version, ..
            }
            | Self::ConfirmGeneral {
                expected_version, ..
            }
            | Self::EditReport {
                expected_version, ..
            }
            | Self::WithdrawReport {
                expected_version, ..
            }
            | Self::AddInformation {
                expected_version, ..
            } => *expected_version,
        }
    }

    pub fn reason(&self) -> &str {
        match self {
            Self::Start { reason, .. }
            | Self::WaitCustomer { reason, .. }
            | Self::Resume { reason, .. }
            | Self::Resolve { reason, .. }
            | Self::RejectResolution { reason, .. }
            | Self::Reopen { reason, .. }
            | Self::Cancel { reason, .. }
            | Self::Triage { reason, .. }
            | Self::Reassign { reason, .. }
            | Self::Confirm { reason, .. }
            | Self::ConfirmGeneral { reason, .. }
            | Self::EditReport { reason, .. }
            | Self::WithdrawReport { reason, .. }
            | Self::AddInformation { reason, .. } => reason,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SupportError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
    Denied(String),
    Conflict(String),
}

impl fmt::Display for SupportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SupportError::Unauthorized => write!(f, "unauthorized"),
            SupportError::NotFound => write!(f, "not found"),
            SupportError::Unavailable(message) => write!(f, "unavailable: {message}"),
            SupportError::Invalid(message) => write!(f, "invalid request: {message}"),
            SupportError::Denied(message) => write!(f, "denied: {message}"),
            SupportError::Conflict(message) => write!(f, "conflict: {message}"),
        }
    }
}

impl std::error::Error for SupportError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, SupportError>> + Send + 'a>>;

pub trait SupportPort: Send + Sync {
    fn scope_stamp(&self) -> String {
        String::new()
    }

    fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage>;
    fn get_ticket<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Ticket>>;
    fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage>;
    fn get_incident<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Incident>>;
    fn ticket_workspace<'a>(&'a self) -> Fut<'a, TicketWorkspace> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "ticket workspace is unavailable in this port".into(),
            ))
        })
    }
    fn get_ticket_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<TicketDetail>> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "ticket detail is unavailable in this port".into(),
            ))
        })
    }
    fn ticket_history<'a>(&'a self, _id: &'a str) -> Fut<'a, Vec<TicketEvent>> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "ticket event history is unavailable in this port".into(),
            ))
        })
    }
    fn ticket_context<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<TicketContext>> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "ticket context is unavailable in this port".into(),
            ))
        })
    }
    fn ticket_source_link<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<SourceLink>> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "linked source record is unavailable in this port".into(),
            ))
        })
    }
    fn get_field_support<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<FieldSupportRead>> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "field support readback is unavailable in this port".into(),
            ))
        })
    }
    fn list_order_recipients<'a>(&'a self, _order_id: &'a str) -> Fut<'a, Vec<Recipient>> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "order recipients are unavailable in this port".into(),
            ))
        })
    }
    fn create_ticket<'a>(&'a self, _input: &'a CreateTicket) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "ticket creation is unavailable in this port".into(),
            ))
        })
    }
    fn create_ticket_with_key<'a>(
        &'a self,
        _input: &'a CreateTicket,
        key: &'a str,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            Err(SupportError::Unavailable(
                "ticket creation with a held key is unavailable in this port".into(),
            ))
        })
    }
    fn change_ticket<'a>(
        &'a self,
        _id: &'a str,
        _change: &'a TicketChangeInput,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "ticket changes are unavailable in this port".into(),
            ))
        })
    }
    fn incident_workspace<'a>(&'a self) -> Fut<'a, IncidentWorkspace> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "incident workspace is unavailable in this port".into(),
            ))
        })
    }
    fn get_incident_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<IncidentDetail>> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "incident detail is unavailable in this port".into(),
            ))
        })
    }
    fn incident_history<'a>(&'a self, _id: &'a str) -> Fut<'a, Vec<IncidentEvent>> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "incident event history is unavailable in this port".into(),
            ))
        })
    }
    fn create_incident<'a>(&'a self, _input: &'a CreateIncident) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "incident creation is unavailable in this port".into(),
            ))
        })
    }
    fn create_incident_with_key<'a>(
        &'a self,
        _input: &'a CreateIncident,
        key: &'a str,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            Err(SupportError::Unavailable(
                "incident creation with a held key is unavailable in this port".into(),
            ))
        })
    }
    fn change_incident<'a>(
        &'a self,
        _id: &'a str,
        _change: &'a IncidentChangeInput,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "incident changes are unavailable in this port".into(),
            ))
        })
    }
    fn session_workspace<'a>(&'a self) -> Fut<'a, SessionWorkspace> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "support sessions are unavailable in this port".into(),
            ))
        })
    }
    fn get_session_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<SessionDetail>> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "support session detail is unavailable in this port".into(),
            ))
        })
    }
    fn get_session_review<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<SessionReview>> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "support session review is unavailable in this port".into(),
            ))
        })
    }
    fn get_session_context<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<SessionContext>> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "support session context is unavailable in this port".into(),
            ))
        })
    }
    fn create_session_with_key<'a>(
        &'a self,
        _input: &'a CreateSession,
        key: &'a str,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            Err(SupportError::Unavailable(
                "session requests with a held key are unavailable in this port".into(),
            ))
        })
    }
    fn change_session_with_key<'a>(
        &'a self,
        _id: &'a str,
        _change: &'a SessionChangeInput,
        key: &'a str,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            Err(SupportError::Unavailable(
                "session changes with a held key are unavailable in this port".into(),
            ))
        })
    }
    fn attach_sla_with_key<'a>(
        &'a self,
        _ticket_id: &'a str,
        _input: &'a SlaAttach,
        key: &'a str,
    ) -> Fut<'a, SlaResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            Err(SupportError::Unavailable(
                "SLA attachment with a held key is unavailable in this port".into(),
            ))
        })
    }
    fn sla_workspace<'a>(&'a self) -> Fut<'a, SlaWorkspace> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "SLA workspace is unavailable in this port".into(),
            ))
        })
    }
    fn get_sla_policy<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<SlaPolicyDetail>> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "SLA policy detail is unavailable in this port".into(),
            ))
        })
    }
    fn sla_policy_work<'a>(&'a self) -> Fut<'a, Vec<SlaPolicyWorkItem>> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "SLA policy work is unavailable in this port".into(),
            ))
        })
    }
    fn create_sla_policy_with_key<'a>(
        &'a self,
        _input: &'a CreateSlaPolicy,
        key: &'a str,
    ) -> Fut<'a, SlaResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            Err(SupportError::Unavailable(
                "SLA policy creation with a held key is unavailable in this port".into(),
            ))
        })
    }
    fn change_sla_policy_with_key<'a>(
        &'a self,
        _id: &'a str,
        _change: &'a SlaPolicyChangeInput,
        key: &'a str,
    ) -> Fut<'a, SlaResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            Err(SupportError::Unavailable(
                "SLA policy changes with a held key are unavailable in this port".into(),
            ))
        })
    }
    fn acknowledge_sla_with_key<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a SlaAcknowledge,
        key: &'a str,
    ) -> Fut<'a, SlaResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            Err(SupportError::Unavailable(
                "SLA acknowledgements with a held key are unavailable in this port".into(),
            ))
        })
    }
    fn evidence_workspace<'a>(&'a self, _ticket_id: &'a str) -> Fut<'a, EvidenceWorkspace> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "evidence is unavailable in this port".into(),
            ))
        })
    }
    fn bind_evidence_with_key<'a>(
        &'a self,
        _ticket_id: &'a str,
        _input: &'a BindEvidence,
        key: &'a str,
    ) -> Fut<'a, SlaResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            Err(SupportError::Unavailable(
                "evidence binding with a held key is unavailable in this port".into(),
            ))
        })
    }
    fn revoke_evidence_with_key<'a>(
        &'a self,
        _ticket_id: &'a str,
        _input: &'a RevokeEvidence,
        key: &'a str,
    ) -> Fut<'a, SlaResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            Err(SupportError::Unavailable(
                "evidence withdrawal with a held key is unavailable in this port".into(),
            ))
        })
    }
    fn portal_workspace<'a>(&'a self, _ticket_id: Option<&'a str>) -> Fut<'a, PortalWorkspace> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "customer access is unavailable in this port".into(),
            ))
        })
    }
    fn get_portal_binding<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<PortalWorkspace>> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "customer access detail is unavailable in this port".into(),
            ))
        })
    }
    fn prepare_portal_with_key<'a>(
        &'a self,
        _input: &'a CreatePortalBinding,
        key: &'a str,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            Err(SupportError::Unavailable(
                "customer access requests with a held key are unavailable in this port".into(),
            ))
        })
    }
    fn decide_portal_with_key<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a PortalDecisionInput,
        key: &'a str,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            Err(SupportError::Unavailable(
                "customer access decisions with a held key are unavailable in this port".into(),
            ))
        })
    }
    fn respond_portal_with_key<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a PortalRespond,
        key: &'a str,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            Err(SupportError::Unavailable(
                "customer responses with a held key are unavailable in this port".into(),
            ))
        })
    }
    fn customer_portal_workspace<'a>(&'a self) -> Fut<'a, CustomerPortalWorkspace> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "customer portal is unavailable in this port".into(),
            ))
        })
    }
    fn acknowledge_customer_portal_with_key<'a>(
        &'a self,
        _binding_id: &'a str,
        _input: &'a PortalAcknowledge,
        key: &'a str,
    ) -> Fut<'a, PortalAcknowledgementResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            Err(SupportError::Unavailable(
                "customer acknowledgements with a held key are unavailable in this port".into(),
            ))
        })
    }
    fn create_evidence_set_with_key<'a>(
        &'a self,
        _ticket_id: &'a str,
        _purpose: &'a EvidencePurpose,
        _expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, EvidenceSet> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            Err(SupportError::Unavailable(
                "evidence file sets with a held key are unavailable in this port".into(),
            ))
        })
    }
    fn reserve_evidence_file_with_key<'a>(
        &'a self,
        _set_id: &'a str,
        _filename: &'a str,
        _media_type: &'a str,
        _bytes_len: i64,
        key: &'a str,
    ) -> Fut<'a, EvidenceReservation> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            Err(SupportError::Unavailable(
                "evidence file reservations with a held key are unavailable in this port".into(),
            ))
        })
    }
    fn upload_evidence_file<'a>(
        &'a self,
        _set_id: &'a str,
        _reservation: &'a EvidenceReservation,
        _media_type: &'a str,
        _bytes: &'a [u8],
    ) -> Fut<'a, EvidenceCompletion> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "evidence file uploads are unavailable in this port".into(),
            ))
        })
    }
    fn scan_evidence_upload_with_key<'a>(
        &'a self,
        _upload_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, EvidenceScan> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            Err(SupportError::Unavailable(
                "evidence file scans with a held key are unavailable in this port".into(),
            ))
        })
    }
    fn evidence_upload_available(&self) -> bool {
        false
    }
    fn evidence_download_url(&self, _item: &EvidenceItem) -> Option<String> {
        None
    }
    fn service_team_options<'a>(&'a self) -> Fut<'a, ServiceTeamOptions> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "service team options are unavailable in this port".into(),
            ))
        })
    }
    fn list_service_teams<'a>(&'a self) -> Fut<'a, Vec<ServiceTeamSummary>> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "service team list is unavailable in this port".into(),
            ))
        })
    }
    fn preview_service_team<'a>(
        &'a self,
        _id: Option<&'a str>,
        _input: &'a ServiceTeamInput,
    ) -> Fut<'a, ServiceTeamPreview> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "service team preview is unavailable in this port".into(),
            ))
        })
    }
    fn save_service_team_with_key<'a>(
        &'a self,
        _id: Option<&'a str>,
        _input: &'a ServiceTeamInput,
        key: &'a str,
    ) -> Fut<'a, SlaResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            Err(SupportError::Unavailable(
                "service team saves with a held key are unavailable in this port".into(),
            ))
        })
    }
    fn service_team_revisions<'a>(
        &'a self,
        _team_id: &'a str,
    ) -> Fut<'a, Option<Vec<ServiceTeamRevision>>> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "service team revisions are unavailable in this port".into(),
            ))
        })
    }
    fn desk_request_options<'a>(&'a self) -> Fut<'a, DeskRequestOptions> {
        Box::pin(async move {
            let teams = self.service_team_options().await?;
            Ok(DeskRequestOptions {
                nodes: teams
                    .nodes
                    .into_iter()
                    .map(|node| DeskRequestNode {
                        id: node.id,
                        kind: node.kind,
                        display_name: node.display_name,
                        branch_id: if node.branch_id.is_empty() {
                            None
                        } else {
                            Some(node.branch_id)
                        },
                    })
                    .collect(),
                branch_id: None,
                department_id: None,
                currency: String::new(),
            })
        })
    }
    fn get_desk_request_parent<'a>(
        &'a self,
        _id: &'a str,
    ) -> Fut<'a, Option<DeskRequestParent>> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "desk request parents are unavailable in this port".into(),
            ))
        })
    }
    fn create_desk_request_with_key<'a>(
        &'a self,
        _input: &'a CreateDeskRequest,
        key: &'a str,
    ) -> Fut<'a, DeskRequestResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            Err(SupportError::Unavailable(
                "desk requests with a held key are unavailable in this port".into(),
            ))
        })
    }
    fn get_desk_request_detail<'a>(
        &'a self,
        _id: &'a str,
    ) -> Fut<'a, Option<DeskRequestDetail>> {
        Box::pin(async move {
            Err(SupportError::Unavailable(
                "desk request detail is unavailable in this port".into(),
            ))
        })
    }
    fn act_desk_request_with_key<'a>(
        &'a self,
        _id: &'a str,
        _action: &'a str,
        _expected_version: i64,
        _note: &'a str,
        _assignee_user_id: &'a str,
        _purchase_order_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, DeskRequestResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            Err(SupportError::Unavailable(
                "desk request actions with a held key are unavailable in this port".into(),
            ))
        })
    }
}

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

const STALE_HEADERS: [&str; 6] = [
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
    "x-erpx-context-role",
    "x-erpx-context-roles",
    "x-erpx-requested-company",
];

pub struct HttpSupportPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    context_user: Option<String>,
    transport: T,
    upload_transport: Option<std::sync::Arc<dyn BytesTransport>>,
}

impl<T: Transport> HttpSupportPort<T> {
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
        }
    }

    pub fn with_upload_transport(
        mut self,
        transport: std::sync::Arc<dyn BytesTransport>,
    ) -> Self {
        self.upload_transport = Some(transport);
        self
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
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

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut out = scoped_headers(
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
            "{}/api/v1/holdings/{}/support{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn staging_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/support-attachments{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn teams_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/service-teams{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn requests_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/requests{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn intake_url(&self) -> String {
        format!(
            "{}/api/v1/holdings/{}/work/intake?kind=service_request",
            self.base,
            escape(&self.slug)
        )
    }

    fn customer_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/customer-portal/{}{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn field_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/field-service{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn customer_headers(&self) -> Vec<(String, String)> {
        let mut blocked = CTX_HEADERS.to_vec();
        blocked.extend(STALE_HEADERS);
        blocked.push("x-erpx-context-user");
        public_headers(&self.headers, &blocked)
    }

    fn send(&self, suffix: &str) -> Result<TransportResponse, FetchError> {
        self.send_at(&self.url(suffix))
    }

    fn send_at(&self, url: &str) -> Result<TransportResponse, FetchError> {
        if self.slug.is_empty() {
            return Err(FetchError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(url, &self.send_headers())
            .map_err(FetchError::Transport)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body)
                .unwrap_or_else(|| format!("http {status}")),
        })
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, SupportError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn get_at(&self, url: &str) -> Result<TransportResponse, SupportError> {
        self.send_at(url).map_err(FetchError::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, SupportError> {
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

    fn get_opt_at(
        &self,
        url: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, SupportError> {
        match self.send_at(url) {
            Ok(reply) => Ok(Some(reply)),
            Err(FetchError::Http {
                status: 404,
                code: Some(code),
                ..
            }) if not_found_codes.contains(&code.as_str()) => Ok(None),
            Err(error) => Err(error.into_error()),
        }
    }

    fn post(
        &self,
        suffix: &str,
        body: &str,
        key: &str,
    ) -> Result<TransportResponse, SupportError> {
        self.post_at(&self.url(suffix), body, Some(key))
    }

    fn post_at(
        &self,
        url: &str,
        body: &str,
        key: Option<&str>,
    ) -> Result<TransportResponse, SupportError> {
        if self.slug.is_empty() {
            return Err(SupportError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("content-type")
                && !name.eq_ignore_ascii_case("idempotency-key")
        });
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        if let Some(key) = key {
            headers.push(("idempotency-key".to_owned(), key.to_owned()));
        }
        let reply = self
            .transport
            .post(url, &headers, body)
            .map_err(SupportError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let message =
            error_message(&reply.body).unwrap_or_else(|| format!("http {}", reply.status));
        let code = error_code(&reply.body);
        Err(status_error(reply.status, code.as_deref(), message))
    }

    fn get_customer_at(&self, url: &str) -> Result<TransportResponse, SupportError> {
        if self.slug.is_empty() {
            return Err(SupportError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(url, &self.customer_headers())
            .map_err(SupportError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let message =
            error_message(&reply.body).unwrap_or_else(|| format!("http {}", reply.status));
        let code = error_code(&reply.body);
        Err(status_error(reply.status, code.as_deref(), message))
    }

    fn post_customer_at(
        &self,
        url: &str,
        body: &str,
        key: &str,
    ) -> Result<TransportResponse, SupportError> {
        if self.slug.is_empty() {
            return Err(SupportError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.customer_headers();
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("content-type")
                && !name.eq_ignore_ascii_case("idempotency-key")
        });
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(url, &headers, body)
            .map_err(SupportError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let message =
            error_message(&reply.body).unwrap_or_else(|| format!("http {}", reply.status));
        let code = error_code(&reply.body);
        Err(status_error(reply.status, code.as_deref(), message))
    }

    fn put_bytes_at(
        &self,
        url: &str,
        media_type: &str,
        body: &[u8],
    ) -> Result<TransportResponse, SupportError> {
        if self.slug.is_empty() {
            return Err(SupportError::Invalid("holding slug is required".into()));
        }
        let Some(transport) = &self.upload_transport else {
            return Err(SupportError::Unavailable(
                "Evidence uploads are not available in this workspace.".into(),
            ));
        };
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("content-type")
                && !name.eq_ignore_ascii_case("idempotency-key")
        });
        headers.push(("content-type".to_owned(), media_type.to_owned()));
        let reply = transport
            .put_bytes(url, &headers, body)
            .map_err(SupportError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let message =
            error_message(&reply.body).unwrap_or_else(|| format!("http {}", reply.status));
        let code = error_code(&reply.body);
        Err(status_error(reply.status, code.as_deref(), message))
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

fn auth_expired(code: Option<&str>) -> bool {
    matches!(
        code,
        Some("UNAUTHENTICATED" | "AUTH_REQUIRED" | "SESSION_EXPIRED" | "SESSION_REVOKED")
    )
}

fn status_error(status: u16, code: Option<&str>, message: String) -> SupportError {
    if auth_expired(code) {
        return SupportError::Unauthorized;
    }
    match status {
        401 => SupportError::Unauthorized,
        403 => SupportError::Denied(message),
        404 => SupportError::NotFound,
        409 => SupportError::Conflict(message),
        400 | 422 => SupportError::Invalid(message),
        _ => SupportError::Unavailable(message),
    }
}

impl FetchError {
    fn into_error(self) -> SupportError {
        match self {
            FetchError::Transport(message) => SupportError::Unavailable(message),
            FetchError::Invalid(message) => SupportError::Invalid(message),
            FetchError::Http {
                status,
                code,
                message,
            } => status_error(status, code.as_deref(), message),
        }
    }
}

fn malformed(kind: &str) -> SupportError {
    SupportError::Unavailable(format!("malformed {kind} row in Support response"))
}

fn req_text(row: &Value, key: &str, kind: &str) -> Result<String, SupportError> {
    row.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| malformed(kind))
}

fn opt_text(row: &Value, key: &str, kind: &str) -> Result<String, SupportError> {
    match row.get(key) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(value)) => Ok(value.clone()),
        Some(_) => Err(malformed(kind)),
    }
}

fn req_num(row: &Value, key: &str, kind: &str) -> Result<i64, SupportError> {
    row.get(key)
        .and_then(Value::as_i64)
        .ok_or_else(|| malformed(kind))
}

fn ticket_of(row: &Value) -> Result<Ticket, SupportError> {
    let id = req_text(row, "id", "ticket")?;
    if id.is_empty() {
        return Err(malformed("ticket"));
    }
    let source_kind = req_text(row, "source_kind", "ticket")?;
    if !matches!(
        source_kind.as_str(),
        "general" | "sales_order" | "pos_sale" | "pms_record" | "asset" | "field_service"
    ) {
        return Err(malformed("ticket"));
    }
    Ok(Ticket {
        id,
        title: req_text(row, "title", "ticket")?,
        issue: opt_text(row, "issue", "ticket")?,
        status: req_text(row, "status", "ticket")?,
        due_date: opt_text(row, "due_date", "ticket")?,
        owner_id: opt_text(row, "owner_id", "ticket")?,
        owner_name: opt_text(row, "owner_name", "ticket")?,
        customer_name: opt_text(row, "customer_name", "ticket")?,
        order_number: opt_text(row, "order_number", "ticket")?,
        resolution: opt_text(row, "resolution", "ticket")?,
        managed: source_kind == "field_service",
        source_kind,
        version: req_num(row, "version", "ticket")?,
    })
}

fn incident_of(row: &Value) -> Result<Incident, SupportError> {
    let id = req_text(row, "id", "incident")?;
    if id.is_empty() {
        return Err(malformed("incident"));
    }
    Ok(Incident {
        id,
        title: req_text(row, "title", "incident")?,
        impact: req_text(row, "impact", "incident")?,
        severity: req_text(row, "severity", "incident")?,
        status: req_text(row, "status", "incident")?,
        owner_id: req_text(row, "owner_id", "incident")?,
        due_date: req_text(row, "due_date", "incident")?,
        version: req_num(row, "version", "incident")?,
    })
}

fn data_of(body: &str) -> Result<Value, SupportError> {
    data_envelope(body).map_err(SupportError::Unavailable)
}

fn items_of(data: &Value) -> Result<&Vec<Value>, SupportError> {
    data.get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| SupportError::Unavailable("missing items in Support response".into()))
}

fn row_of<'a>(data: &'a Value, kind: &str) -> Result<&'a Value, SupportError> {
    data.get("row")
        .filter(|value| value.is_object())
        .ok_or_else(|| {
            SupportError::Unavailable(format!("missing {kind} row in Support response"))
        })
}

fn rows_of<'a>(data: &'a Value, key: &str, kind: &str) -> Result<&'a [Value], SupportError> {
    match data.get(key) {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Array(rows)) => Ok(rows),
        Some(_) => Err(malformed(kind)),
    }
}

fn by_id(id: &str) -> String {
    format!("?id={}", escape(id))
}

fn bool_of(row: &Value, key: &str, kind: &str) -> Result<bool, SupportError> {
    match row.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => Err(malformed(kind)),
    }
}

fn order_source_of(row: &Value) -> Result<OrderSource, SupportError> {
    let id = req_text(row, "id", "order source")?;
    if id.is_empty() {
        return Err(malformed("order source"));
    }
    Ok(OrderSource {
        id,
        number: req_text(row, "number", "order source")?,
        version: req_num(row, "version", "order source")?,
        customer_name: opt_text(row, "customer_name", "order source")?,
    })
}

fn recipient_of(row: &Value) -> Result<Recipient, SupportError> {
    let id = req_text(row, "id", "recipient")?;
    if id.is_empty() {
        return Err(malformed("recipient"));
    }
    Ok(Recipient {
        id,
        name: req_text(row, "name", "recipient")?,
    })
}

fn note_of(row: &Value) -> Result<ContactNote, SupportError> {
    let id = req_text(row, "id", "contact note")?;
    if id.is_empty() {
        return Err(malformed("contact note"));
    }
    Ok(ContactNote {
        id,
        version: req_num(row, "version", "contact note")?,
        channel: opt_text(row, "channel", "contact note")?,
        occurred_at: opt_num(row, "occurred_at", "contact note")?.unwrap_or_default(),
        body: opt_text(row, "body", "contact note")?,
    })
}

fn opt_field(row: &Value, key: &str, kind: &str) -> Result<Option<String>, SupportError> {
    match row.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(malformed(kind)),
    }
}

fn has_evidence(row: &Value, kind: &str) -> Result<bool, SupportError> {
    match row.get("evidence_json") {
        None => Err(malformed(kind)),
        Some(Value::Null) => Ok(false),
        Some(_) => Ok(true),
    }
}

fn history_id(id: &str, kind: &str) -> Result<(), SupportError> {
    if id.is_empty() || id.chars().count() > 200 || id.chars().any(char::is_control) {
        return Err(invalid(&format!("{kind} id is invalid")));
    }
    Ok(())
}

fn ticket_event_of(row: &Value) -> Result<TicketEvent, SupportError> {
    let id = req_text(row, "id", "ticket event")?;
    let ticket_id = req_text(row, "ticket_id", "ticket event")?;
    let action = req_text(row, "action", "ticket event")?;
    let version = req_num(row, "version", "ticket event")?;
    if id.is_empty() || ticket_id.is_empty() || action.is_empty() || version < 1 {
        return Err(malformed("ticket event"));
    }
    Ok(TicketEvent {
        id,
        ticket_id,
        version,
        action,
        actor_id: req_text(row, "actor_id", "ticket event")?,
        reason: req_text(row, "reason", "ticket event")?,
        owner_id: opt_field(row, "owner_id", "ticket event")?,
        due_date: opt_field(row, "due_date", "ticket event")?,
        status: req_text(row, "status", "ticket event")?,
        created_at: req_num(row, "created_at", "ticket event")?,
        has_evidence: has_evidence(row, "ticket event")?,
    })
}

fn ticket_events_of(data: &Value, want_id: &str) -> Result<Vec<TicketEvent>, SupportError> {
    let rows = data.as_array().ok_or_else(|| {
        SupportError::Unavailable("missing ticket events in Support response".into())
    })?;
    let mut events = Vec::with_capacity(rows.len());
    for row in rows {
        let event = ticket_event_of(row)?;
        if event.ticket_id != want_id {
            return Err(malformed("ticket event"));
        }
        events.push(event);
    }
    Ok(events)
}

fn result_of(data: &Value) -> Result<TicketResult, SupportError> {
    let id = req_text(data, "id", "ticket result")?;
    if id.is_empty() {
        return Err(malformed("ticket result"));
    }
    Ok(TicketResult {
        id,
        status: req_text(data, "status", "ticket result")?,
        version: req_num(data, "version", "ticket result")?,
    })
}

fn result_bound(
    data: &Value,
    id: Option<&str>,
    version: i64,
) -> Result<TicketResult, SupportError> {
    let result = result_of(data)?;
    if result.version != version || id.is_some_and(|want| result.id != want) {
        return Err(malformed("ticket result"));
    }
    Ok(result)
}

fn bounded(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&value.trim().chars().count())
}

use erpx_client::now_ms;

fn valid_date(value: &str) -> bool {
    let bytes = value.trim().as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digit = |index: usize| -> Option<i64> {
        let byte = *bytes.get(index)?;
        byte.is_ascii_digit().then_some(i64::from(byte - b'0'))
    };
    let pair = |index: usize| -> Option<i64> { Some(digit(index)? * 10 + digit(index + 1)?) };
    let year = match (digit(0), digit(1), digit(2), digit(3)) {
        (Some(a), Some(b), Some(c), Some(d)) => a * 1000 + b * 100 + c * 10 + d,
        _ => return false,
    };
    let (Some(month), Some(day)) = (pair(5), pair(8)) else {
        return false;
    };
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => return false,
    };
    day >= 1 && day <= max_day
}

fn version_ok(value: i64) -> bool {
    (1..=9_007_199_254_740_991).contains(&value)
}

fn invalid(message: &str) -> SupportError {
    SupportError::Invalid(message.to_owned())
}

fn validate_create(input: &CreateTicket) -> Result<(), SupportError> {
    match input {
        CreateTicket::General { title, issue } => {
            if !bounded(title, 3, 160) {
                return Err(invalid("Use an issue title of at least 3 characters."));
            }
            if !bounded(issue, 3, 4_000) {
                return Err(invalid("Describe the issue in at least 3 characters."));
            }
        }
        CreateTicket::Order {
            order_id,
            source_version,
            title,
            issue,
            owner_id,
            due_date,
        } => {
            if !bounded(order_id, 1, 200) {
                return Err(invalid("Choose a current order source."));
            }
            if !version_ok(*source_version) {
                return Err(invalid("Choose a current order source."));
            }
            if !bounded(title, 3, 160) {
                return Err(invalid("Use an issue title of at least 3 characters."));
            }
            if !bounded(issue, 3, 4_000) {
                return Err(invalid("Describe the issue in at least 3 characters."));
            }
            if !bounded(owner_id, 1, 200) {
                return Err(invalid("Choose an eligible support colleague."));
            }
            if !valid_date(due_date) {
                return Err(invalid("Choose a follow-up due date."));
            }
        }
        CreateTicket::Source {
            kind,
            id,
            version,
            title,
            issue,
        } => {
            if !matches!(kind.as_str(), "pos_sale" | "pms_record" | "asset") {
                return Err(invalid("Choose a supported source record."));
            }
            if !bounded(id, 1, 200) {
                return Err(invalid("Choose a supported source record."));
            }
            if !version_ok(*version) {
                return Err(invalid("Choose the current record version."));
            }
            if !bounded(title, 3, 160) {
                return Err(invalid("Use an issue title of at least 3 characters."));
            }
            if !bounded(issue, 3, 4_000) {
                return Err(invalid("Describe the issue in at least 3 characters."));
            }
        }
    }
    Ok(())
}

fn validate_change(change: &TicketChangeInput) -> Result<(), SupportError> {
    if !version_ok(change.expected_version()) {
        return Err(invalid("Reload the ticket before recording the change."));
    }
    if !bounded(change.reason(), 3, 4_000) {
        return Err(invalid(
            "Add evidence or a reason of at least 3 characters.",
        ));
    }
    let need_owner_date = |owner_id: &str, due_date: &str| -> Result<(), SupportError> {
        if !bounded(owner_id, 1, 200) {
            return Err(invalid("Choose an eligible support colleague."));
        }
        if !valid_date(due_date) {
            return Err(invalid("Choose a follow-up due date."));
        }
        Ok(())
    };
    match change {
        TicketChangeInput::Triage {
            owner_id, due_date, ..
        }
        | TicketChangeInput::Reassign {
            owner_id, due_date, ..
        } => need_owner_date(owner_id, due_date)?,
        TicketChangeInput::Confirm {
            note_id,
            note_version,
            ..
        } => {
            if !bounded(note_id, 1, 200) || !version_ok(*note_version) {
                return Err(invalid("Choose the recorded customer contact evidence."));
            }
        }
        TicketChangeInput::EditReport { title, issue, .. } => {
            if !bounded(title, 3, 160) {
                return Err(invalid("Use an issue title of at least 3 characters."));
            }
            if !bounded(issue, 3, 4_000) {
                return Err(invalid("Describe the issue in at least 3 characters."));
            }
        }
        _ => {}
    }
    Ok(())
}

fn mint_create_key(tag: &str) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let key = format!("support-{tag}-{nonce}");
    valid_command_key(&key).then_some(key)
}

fn entropy_unavailable() -> SupportError {
    SupportError::Unavailable(
        "secure request key is unavailable; reload the page, then try again".into(),
    )
}

fn create_body(input: &CreateTicket) -> Result<String, SupportError> {
    validate_create(input)?;
    let value = match input {
        CreateTicket::General { title, issue } => serde_json::json!({
            "kind": "general",
            "title": title.trim(),
            "issue": issue.trim(),
        }),
        CreateTicket::Order {
            order_id,
            source_version,
            title,
            issue,
            owner_id,
            due_date,
        } => serde_json::json!({
            "orderId": order_id.trim(),
            "sourceVersion": source_version,
            "title": title.trim(),
            "issue": issue.trim(),
            "ownerId": owner_id.trim(),
            "dueDate": due_date.trim(),
        }),
        CreateTicket::Source {
            kind,
            id,
            version,
            title,
            issue,
        } => serde_json::json!({
            "kind": "source",
            "source": {
                "kind": kind.trim(),
                "id": id.trim(),
                "version": version,
            },
            "title": title.trim(),
            "issue": issue.trim(),
        }),
    };
    Ok(value.to_string())
}

fn desk_quantity_ok(value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    !whole.is_empty()
        && whole.chars().count() <= 9
        && whole.bytes().all(|b| b.is_ascii_digit())
        && fraction.is_none_or(|f| {
            !f.is_empty() && f.chars().count() <= 3 && f.bytes().all(|b| b.is_ascii_digit())
        })
}

fn desk_cost_ok(value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    !whole.is_empty()
        && whole.chars().count() <= 12
        && whole.bytes().all(|b| b.is_ascii_digit())
        && fraction.is_none_or(|f| {
            !f.is_empty() && f.chars().count() <= 2 && f.bytes().all(|b| b.is_ascii_digit())
        })
}

fn desk_date_ok(value: &str) -> bool {
    let chars: Vec<char> = value.chars().collect();
    chars.len() == 10
        && chars[4] == '-'
        && chars[7] == '-'
        && chars
            .iter()
            .enumerate()
            .all(|(index, c)| matches!(index, 4 | 7) || c.is_ascii_digit())
        && {
            let month: u32 = value[5..7].parse().unwrap_or(0);
            let day: u32 = value[8..10].parse().unwrap_or(0);
            (1..=12).contains(&month) && (1..=31).contains(&day)
        }
}

fn desk_request_body(input: &CreateDeskRequest) -> Result<String, SupportError> {
    if !matches!(input.kind.trim(), "service" | "equipment" | "purchase") {
        return Err(invalid("Choose a request type."));
    }
    if !matches!(
        input.category.trim(),
        "it" | "engineering"
            | "maintenance"
            | "facilities"
            | "housekeeping"
            | "people"
            | "finance"
            | "purchasing"
            | "operations"
            | "sales"
    ) {
        return Err(invalid("Choose a request category."));
    }
    if !matches!(input.impact.trim(), "normal" | "urgent" | "critical") {
        return Err(invalid("Choose a request impact."));
    }
    if !bounded(&input.title, 0, 200) {
        return Err(invalid("Shorten the request title."));
    }
    if !bounded(&input.description, 0, 10_000) {
        return Err(invalid("Shorten the request description."));
    }
    if !bounded(&input.location, 0, 300) {
        return Err(invalid("Shorten the request location."));
    }
    let needed_date = input.needed_date.trim();
    if !needed_date.is_empty() && !desk_date_ok(needed_date) {
        return Err(invalid("Provide a valid needed date."));
    }
    let currency = input.currency.trim();
    if !currency.is_empty()
        && (currency.chars().count() != 3
            || !currency.bytes().all(|byte| byte.is_ascii_uppercase()))
    {
        return Err(invalid("Use a three-letter currency."));
    }
    if input.items.len() > 20 {
        return Err(invalid("Use at most 20 items."));
    }
    if let Some(branch_id) = &input.branch_id
        && (branch_id.is_empty() || !bounded(branch_id, 1, 200))
    {
        return Err(invalid("Provide a valid request reference."));
    }
    if let Some(department_id) = &input.department_id
        && (department_id.is_empty() || !bounded(department_id, 1, 200))
    {
        return Err(invalid("Provide a valid request reference."));
    }
    if let Some(parent_request_id) = &input.parent_request_id
        && (parent_request_id.is_empty() || !bounded(parent_request_id, 1, 180))
    {
        return Err(invalid("Provide a valid request reference."));
    }
    let mut items = Vec::with_capacity(input.items.len());
    for item in &input.items {
        if !bounded(&item.description, 0, 500) {
            return Err(invalid("Shorten an item description."));
        }
        let unit = item.unit.trim();
        if unit.is_empty() || unit.chars().count() > 30 {
            return Err(invalid("Use a valid item unit."));
        }
        if !desk_quantity_ok(item.quantity.trim()) {
            return Err(invalid("Use a valid item quantity."));
        }
        if !desk_cost_ok(item.estimated_cost.trim()) {
            return Err(invalid("Use a valid estimated cost."));
        }
        items.push(serde_json::json!({
            "description": item.description.trim(),
            "quantity": item.quantity.trim(),
            "unit": unit,
            "estimatedCost": item.estimated_cost.trim(),
        }));
    }
    let mut value = serde_json::json!({
        "kind": input.kind.trim(),
        "category": input.category.trim(),
        "title": input.title.trim(),
        "description": input.description.trim(),
        "location": input.location.trim(),
        "impact": input.impact.trim(),
        "neededDate": needed_date,
        "currency": currency,
        "items": items,
        "expectedVersion": 1,
    });
    if let Some(branch_id) = &input.branch_id {
        value["branchId"] = serde_json::json!(branch_id.trim());
    }
    if let Some(department_id) = &input.department_id {
        value["departmentId"] = serde_json::json!(department_id.trim());
    }
    if let Some(parent_request_id) = &input.parent_request_id {
        value["parentRequestId"] = serde_json::json!(parent_request_id.trim());
    }
    Ok(value.to_string())
}

fn desk_request_result_of(data: &Value) -> Result<DeskRequestResult, SupportError> {
    let id = req_text(data, "id", "desk request result")?;
    if id.is_empty() {
        return Err(malformed("desk request result"));
    }
    let version = req_num(data, "version", "desk request result")?;
    if version < 1 {
        return Err(malformed("desk request result"));
    }
    Ok(DeskRequestResult {
        id,
        state: req_text(data, "state", "desk request result")?,
        version,
    })
}

fn desk_request_options_of(data: &Value) -> Result<DeskRequestOptions, SupportError> {
    let options = data
        .get("options")
        .filter(|value| value.is_object())
        .ok_or_else(|| malformed("desk request options"))?;
    let mut nodes = Vec::new();
    match options.get("nodes") {
        None | Some(Value::Null) => {}
        Some(Value::Array(rows)) => {
            for row in rows {
                let id = req_text(row, "id", "desk request node")?;
                if id.is_empty() {
                    return Err(malformed("desk request node"));
                }
                let branch_id = opt_text(row, "branch_id", "desk request node")?;
                nodes.push(DeskRequestNode {
                    id,
                    kind: req_text(row, "kind", "desk request node")?,
                    display_name: req_text(row, "display_name", "desk request node")?,
                    branch_id: if branch_id.is_empty() {
                        None
                    } else {
                        Some(branch_id)
                    },
                });
            }
        }
        Some(_) => return Err(malformed("desk request options")),
    }
    Ok(DeskRequestOptions {
        nodes,
        branch_id: opt_field(options, "branchId", "desk request options")?
            .filter(|value| !value.is_empty()),
        department_id: opt_field(options, "departmentId", "desk request options")?
            .filter(|value| !value.is_empty()),
        currency: opt_text(options, "currency", "desk request options")?,
    })
}

fn desk_request_parent_of(
    data: &Value,
    want_id: &str,
) -> Result<Option<DeskRequestParent>, SupportError> {
    let Some(row) = data.get("request").filter(|value| value.is_object()) else {
        return Ok(None);
    };
    let id = req_text(row, "id", "desk request parent")?;
    if id.is_empty() || id != want_id {
        return Err(malformed("desk request parent"));
    }
    Ok(Some(DeskRequestParent {
        id,
        kind: req_text(row, "kind", "desk request parent")?,
        branch_id: opt_field(row, "branch_id", "desk request parent")?,
        department_id: opt_field(row, "department_id", "desk request parent")?,
    }))
}

fn desk_request_detail_of(
    data: &Value,
    want_id: &str,
) -> Result<Option<DeskRequestDetail>, SupportError> {
    let Some(row) = data.get("request").filter(|value| value.is_object()) else {
        return Err(malformed("desk request detail"));
    };
    let id = req_text(row, "id", "desk request detail")?;
    if id.is_empty() || id != want_id {
        return Err(malformed("desk request detail"));
    }
    let version = req_num(row, "version", "desk request detail")?;
    if version < 1 {
        return Err(malformed("desk request detail"));
    }
    let Some(rows) = data.get("actions").and_then(Value::as_array) else {
        return Err(malformed("desk request detail"));
    };
    let kind = req_text(row, "kind", "desk request detail")?;
    let state = req_text(row, "state", "desk request detail")?;
    let title = req_text(row, "title", "desk request detail")?;
    if kind.trim().is_empty() || state.trim().is_empty() || title.trim().is_empty() {
        return Err(malformed("desk request detail"));
    }
    let mut actions = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(action) = row.as_str().map(str::trim).filter(|value| !value.is_empty()) else {
            return Err(malformed("desk request detail"));
        };
        if !actions.iter().any(|listed: &String| listed == action) {
            actions.push(action.to_owned());
        }
    }
    let handlers = match data.get("handlers") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(rows)) => {
            let mut handlers = Vec::with_capacity(rows.len());
            for row in rows {
                let user_id = req_text(row, "user_id", "desk request handler")?;
                let name = req_text(row, "name", "desk request handler")?;
                if user_id.trim().is_empty() || name.trim().is_empty() {
                    return Err(malformed("desk request handler"));
                }
                if !handlers
                    .iter()
                    .any(|listed: &DeskHandler| listed.user_id == user_id)
                {
                    handlers.push(DeskHandler { user_id, name });
                }
            }
            handlers
        }
        Some(_) => return Err(malformed("desk request detail")),
    };
    Ok(Some(DeskRequestDetail {
        id,
        kind,
        state,
        version,
        title,
        actions,
        handlers,
    }))
}

fn desk_request_action_body(
    action: &str,
    expected_version: i64,
    note: &str,
    assignee_user_id: &str,
    purchase_order_id: &str,
) -> Result<String, SupportError> {
    let action = action.trim();
    if action.is_empty()
        || action.chars().count() > 100
        || action.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(invalid("Choose an available request action."));
    }
    if expected_version < 1 {
        return Err(invalid("Reload the request before acting."));
    }
    if !bounded(note, 0, 1_000) {
        return Err(invalid("Shorten the action note."));
    }
    if action == "resolve" && !bounded(note, 2, 1_000) {
        return Err(invalid(
            "Add a resolution note of at least 2 characters.",
        ));
    }
    if action == "reject" && !bounded(note, 2, 1_000) {
        return Err(invalid(
            "Add a rejection note of at least 2 characters.",
        ));
    }
    let assignee = assignee_user_id.trim();
    if action == "assign" && !bounded(assignee, 1, 160) {
        return Err(invalid("Choose a handler for this request."));
    }
    let mut value = serde_json::json!({
        "action": action,
        "expectedVersion": expected_version,
        "note": note.trim(),
    });
    if action == "assign" {
        value["assigneeUserId"] = Value::String(assignee.to_owned());
    }
    if action == "link-order" {
        let order = purchase_order_id.trim();
        if order.is_empty()
            || order.chars().count() > 180
            || order.chars().any(char::is_control)
        {
            return Err(invalid("Choose a purchase order."));
        }
        value["purchaseOrderId"] = serde_json::json!(order);
    }
    Ok(value.to_string())
}

fn change_body(id: &str, change: &TicketChangeInput) -> Result<String, SupportError> {
    validate_change(change)?;
    let mut value = serde_json::json!({
        "id": id,
        "action": change.action(),
        "expectedVersion": change.expected_version(),
        "reason": change.reason().trim(),
    });
    match change {
        TicketChangeInput::Triage {
            owner_id, due_date, ..
        }
        | TicketChangeInput::Reassign {
            owner_id, due_date, ..
        } => {
            value["ownerId"] = serde_json::json!(owner_id.trim());
            value["dueDate"] = serde_json::json!(due_date.trim());
        }
        TicketChangeInput::Confirm {
            note_id,
            note_version,
            ..
        } => {
            value["noteId"] = serde_json::json!(note_id.trim());
            value["noteVersion"] = serde_json::json!(note_version);
        }
        TicketChangeInput::EditReport { title, issue, .. } => {
            value["title"] = serde_json::json!(title.trim());
            value["issue"] = serde_json::json!(issue.trim());
        }
        _ => {}
    }
    Ok(value.to_string())
}

fn workspace_of(data: &Value) -> Result<TicketWorkspace, SupportError> {
    let rows = items_of(data)?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(ticket_of(row)?);
    }
    let sources = match data.get("sources") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(rows)) => {
            let mut sources = Vec::with_capacity(rows.len());
            for row in rows {
                sources.push(order_source_of(row)?);
            }
            sources
        }
        Some(_) => return Err(malformed("ticket workspace")),
    };
    Ok(TicketWorkspace {
        items,
        can_create: bool_of(data, "canCreate", "ticket workspace")?,
        can_create_order: bool_of(data, "canCreateOrder", "ticket workspace")?,
        own_reports_only: bool_of(data, "ownReportsOnly", "ticket workspace")?,
        sources,
    })
}

fn detail_of(data: &Value, want_id: &str) -> Result<TicketDetail, SupportError> {
    let mut ticket = ticket_of(row_of(data, "ticket")?)?;
    if ticket.id != want_id {
        return Err(malformed("ticket"));
    }
    ticket.managed = data
        .get("managedInFieldService")
        .and_then(Value::as_bool)
        .ok_or_else(|| malformed("ticket"))?;
    let recipients = rows_of(data, "recipients", "ticket")?
        .iter()
        .map(recipient_of)
        .collect::<Result<Vec<_>, _>>()?;
    let notes = rows_of(data, "notes", "ticket")?
        .iter()
        .map(note_of)
        .collect::<Result<Vec<_>, _>>()?;
    let sla_policies = rows_of(data, "slaPolicies", "ticket")?
        .iter()
        .map(sla_policy_of)
        .collect::<Result<Vec<_>, _>>()?;
    let has_sla_clock = match data.get("slaClock") {
        None | Some(Value::Null) => false,
        Some(Value::Object(_)) => true,
        Some(_) => return Err(malformed("ticket")),
    };
    Ok(TicketDetail {
        ticket,
        can_work: bool_of(data, "canWork", "ticket")?,
        can_manage: bool_of(data, "canManage", "ticket")?,
        can_report: bool_of(data, "canReport", "ticket")?,
        can_confirm: bool_of(data, "canConfirm", "ticket")?,
        can_reopen: bool_of(data, "canReopen", "ticket")?,
        has_sla_clock,
        sla_policies,
        recipients,
        notes,
    })
}

fn opt_num(row: &Value, key: &str, kind: &str) -> Result<Option<i64>, SupportError> {
    match row.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(value)) => value
            .as_i64()
            .map(Some)
            .ok_or_else(|| malformed(kind)),
        Some(_) => Err(malformed(kind)),
    }
}

fn ticket_incident_link_of(row: &Value) -> Result<TicketIncidentLink, SupportError> {
    let id = req_text(row, "id", "ticket incident")?;
    if id.is_empty() {
        return Err(malformed("ticket incident"));
    }
    Ok(TicketIncidentLink {
        id,
        title: req_text(row, "title", "ticket incident")?,
        status: req_text(row, "status", "ticket incident")?,
    })
}

fn ticket_clock_of(row: &Value) -> Result<TicketClock, SupportError> {
    let state = req_text(row, "state", "ticket clock")?;
    if !matches!(state.as_str(), "running" | "paused" | "stopped") {
        return Err(malformed("ticket clock"));
    }
    let snapshot = row
        .get("snapshot")
        .and_then(Value::as_object)
        .ok_or_else(|| malformed("ticket clock"))?;
    let calendar = snapshot
        .get("calendar")
        .and_then(Value::as_object)
        .ok_or_else(|| malformed("ticket clock"))?;
    let timezone = calendar
        .get("timezone")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| malformed("ticket clock"))?
        .to_owned();
    Ok(TicketClock {
        state,
        due_at: opt_num(row, "dueAt", "ticket clock")?,
        breached_at: opt_num(row, "breachedAt", "ticket clock")?,
        timezone,
    })
}

fn ticket_context_of(data: &Value, want_id: &str) -> Result<TicketContext, SupportError> {
    let row = row_of(data, "ticket context")?;
    let id = req_text(row, "id", "ticket context")?;
    if id.is_empty() || id != want_id {
        return Err(malformed("ticket context"));
    }
    let now = req_num(data, "now", "ticket context")?;
    let mut incidents = Vec::new();
    match data.get("incidents") {
        None | Some(Value::Null) => {}
        Some(Value::Array(rows)) => {
            for row in rows {
                incidents.push(ticket_incident_link_of(row)?);
            }
        }
        Some(_) => return Err(malformed("ticket context")),
    }
    let clock = match data.get("slaClock") {
        None | Some(Value::Null) => None,
        Some(value) => Some(ticket_clock_of(value)?),
    };
    Ok(TicketContext {
        incidents,
        clock,
        now,
    })
}

fn source_link_of_value(value: &Value) -> Result<Option<SourceLink>, SupportError> {
    let kind = req_text(value, "kind", "linked source record")?;
    if !matches!(kind.as_str(), "pos_sale" | "pms_record" | "asset") {
        return Err(malformed("linked source record"));
    }
    let id = req_text(value, "id", "linked source record")?;
    if id.is_empty() || id.chars().count() > 200 || id.chars().any(char::is_control) {
        return Err(malformed("linked source record"));
    }
    let version = req_num(value, "version", "linked source record")?;
    if version <= 0 {
        return Err(malformed("linked source record"));
    }
    Ok(Some(SourceLink { kind, id, version }))
}

fn source_link_of(row: &Value) -> Result<Option<SourceLink>, SupportError> {
    match row.get("source_record_json") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => {
            let parsed: Value = serde_json::from_str(text)
                .map_err(|_| malformed("linked source record"))?;
            source_link_of_value(&parsed)
        }
        Some(value @ Value::Object(_)) => source_link_of_value(value),
        Some(_) => Err(malformed("linked source record")),
    }
}

fn field_support_of(
    data: &Value,
    want_id: &str,
    company: Option<&str>,
) -> Result<FieldSupportRead, SupportError> {
    let row = data
        .get("row")
        .filter(|value| value.is_object())
        .ok_or_else(|| malformed("field support ticket"))?;
    let id = req_text(row, "id", "field support ticket")?;
    if id.is_empty() || id != want_id {
        return Err(malformed("field support ticket"));
    }
    let company_id = req_text(row, "company_id", "field support ticket")?;
    if company_id.is_empty() || company.is_some_and(|want| want != company_id) {
        return Err(malformed("field support ticket"));
    }
    let source_kind = req_text(row, "source_kind", "field support ticket")?;
    if !matches!(
        source_kind.as_str(),
        "field_service" | "sales_order" | "general" | "pos_sale" | "pms_record" | "asset"
    ) {
        return Err(malformed("field support ticket"));
    }
    let version = req_num(row, "version", "field support ticket")?;
    if version < 1 {
        return Err(malformed("field support ticket"));
    }
    let managed = data
        .get("managedInFieldService")
        .and_then(Value::as_bool)
        .ok_or_else(|| malformed("field support ticket"))?;
    if managed != (source_kind == "field_service") {
        return Err(malformed("field support ticket"));
    }
    for key in ["canWork", "canManage", "canReport", "canConfirm"] {
        if data.get(key).and_then(Value::as_bool) != Some(false) {
            return Err(malformed("field support ticket"));
        }
    }
    let history = data
        .get("history")
        .ok_or_else(|| malformed("field support ticket"))?;
    Ok(FieldSupportRead {
        id,
        title: req_text(row, "title", "field support ticket")?,
        issue: req_text(row, "issue", "field support ticket")?,
        status: req_text(row, "status", "field support ticket")?,
        source_kind,
        version,
        managed,
        history: ticket_events_of(history, want_id)?,
    })
}

fn incident_source_of(row: &Value) -> Result<IncidentTicketSource, SupportError> {
    let id = req_text(row, "id", "incident ticket")?;
    if id.is_empty() {
        return Err(malformed("incident ticket"));
    }
    Ok(IncidentTicketSource {
        id,
        title: req_text(row, "title", "incident ticket")?,
        version: req_num(row, "version", "incident ticket")?,
        status: opt_text(row, "status", "incident ticket")?,
    })
}

fn incident_link_of(row: &Value) -> Result<IncidentLink, SupportError> {
    let id = req_text(row, "id", "incident link")?;
    if id.is_empty() {
        return Err(malformed("incident link"));
    }
    Ok(IncidentLink {
        id,
        title: req_text(row, "title", "incident link")?,
        status: opt_text(row, "status", "incident link")?,
        version: req_num(row, "version", "incident link")?,
    })
}

fn incident_candidate_of(row: &Value) -> Result<IncidentCandidate, SupportError> {
    let id = req_text(row, "id", "incident candidate")?;
    if id.is_empty() {
        return Err(malformed("incident candidate"));
    }
    Ok(IncidentCandidate {
        id,
        title: req_text(row, "title", "incident candidate")?,
        version: req_num(row, "version", "incident candidate")?,
    })
}

fn incident_event_of(row: &Value) -> Result<IncidentEvent, SupportError> {
    let id = req_text(row, "id", "incident event")?;
    let incident_id = req_text(row, "incident_id", "incident event")?;
    let action = req_text(row, "action", "incident event")?;
    let version = req_num(row, "version", "incident event")?;
    if id.is_empty() || incident_id.is_empty() || action.is_empty() || version < 1 {
        return Err(malformed("incident event"));
    }
    Ok(IncidentEvent {
        id,
        incident_id,
        version,
        action,
        actor_id: req_text(row, "actor_id", "incident event")?,
        reason: req_text(row, "reason", "incident event")?,
        created_at: req_num(row, "created_at", "incident event")?,
        has_evidence: has_evidence(row, "incident event")?,
    })
}

fn incident_events_of(data: &Value, want_id: &str) -> Result<Vec<IncidentEvent>, SupportError> {
    let rows = data.as_array().ok_or_else(|| {
        SupportError::Unavailable("missing incident events in Support response".into())
    })?;
    let mut events = Vec::with_capacity(rows.len());
    for row in rows {
        let event = incident_event_of(row)?;
        if event.incident_id != want_id {
            return Err(malformed("incident event"));
        }
        events.push(event);
    }
    Ok(events)
}

fn validate_create_incident(input: &CreateIncident) -> Result<(), SupportError> {
    if !bounded(&input.ticket_id, 1, 200) || !version_ok(input.ticket_version) {
        return Err(invalid("Choose a current customer case."));
    }
    if !bounded(&input.title, 3, 160) {
        return Err(invalid("Use an incident title of at least 3 characters."));
    }
    if !bounded(&input.impact, 3, 4_000) {
        return Err(invalid(
            "Describe the customer impact in at least 3 characters.",
        ));
    }
    if !matches!(
        input.severity.trim(),
        "critical" | "high" | "normal"
    ) {
        return Err(invalid("Choose incident severity."));
    }
    if !bounded(&input.owner_id, 1, 200) {
        return Err(invalid("Choose an eligible incident owner."));
    }
    if !valid_date(&input.due_date) {
        return Err(invalid("Choose the next update due date."));
    }
    Ok(())
}

fn validate_incident_change(change: &IncidentChangeInput) -> Result<(), SupportError> {
    if !version_ok(change.expected_version()) {
        return Err(invalid("Reload the incident before recording the change."));
    }
    if !bounded(change.reason(), 3, 4_000) {
        return Err(invalid(
            "Add evidence or a reason of at least 3 characters.",
        ));
    }
    match change {
        IncidentChangeInput::Mitigate {
            root_cause,
            mitigation,
            ..
        } => {
            if !bounded(root_cause, 3, 4_000) {
                return Err(invalid(
                    "Describe the root cause in at least 3 characters.",
                ));
            }
            if !bounded(mitigation, 3, 4_000) {
                return Err(invalid(
                    "Describe mitigation evidence in at least 3 characters.",
                ));
            }
        }
        IncidentChangeInput::Reassign {
            owner_id, due_date, ..
        } => {
            if !bounded(owner_id, 1, 200) {
                return Err(invalid("Choose an eligible incident owner."));
            }
            if !valid_date(due_date) {
                return Err(invalid("Choose the next update due date."));
            }
        }
        IncidentChangeInput::Link {
            ticket_id,
            ticket_version,
            ..
        } => {
            if !bounded(ticket_id, 1, 200) || !version_ok(*ticket_version) {
                return Err(invalid("Choose a customer case in the same scope."));
            }
        }
        IncidentChangeInput::Unlink { ticket_id, .. } => {
            if !bounded(ticket_id, 1, 200) {
                return Err(invalid("Choose the linked case to unlink."));
            }
        }
        _ => {}
    }
    Ok(())
}

fn create_incident_body(input: &CreateIncident) -> Result<String, SupportError> {
    validate_create_incident(input)?;
    Ok(serde_json::json!({
        "action": "create",
        "ticketId": input.ticket_id.trim(),
        "ticketVersion": input.ticket_version,
        "title": input.title.trim(),
        "impact": input.impact.trim(),
        "severity": input.severity.trim(),
        "ownerId": input.owner_id.trim(),
        "dueDate": input.due_date.trim(),
    })
    .to_string())
}

fn incident_change_body(id: &str, change: &IncidentChangeInput) -> Result<String, SupportError> {
    validate_incident_change(change)?;
    let mut value = serde_json::json!({
        "id": id,
        "action": change.action(),
        "expectedVersion": change.expected_version(),
        "reason": change.reason().trim(),
    });
    match change {
        IncidentChangeInput::Mitigate {
            root_cause,
            mitigation,
            ..
        } => {
            value["rootCause"] = serde_json::json!(root_cause.trim());
            value["mitigation"] = serde_json::json!(mitigation.trim());
        }
        IncidentChangeInput::Reassign {
            owner_id, due_date, ..
        } => {
            value["ownerId"] = serde_json::json!(owner_id.trim());
            value["dueDate"] = serde_json::json!(due_date.trim());
        }
        IncidentChangeInput::Link {
            ticket_id,
            ticket_version,
            ..
        } => {
            value["ticketId"] = serde_json::json!(ticket_id.trim());
            value["ticketVersion"] = serde_json::json!(ticket_version);
        }
        IncidentChangeInput::Unlink { ticket_id, .. } => {
            value["ticketId"] = serde_json::json!(ticket_id.trim());
        }
        _ => {}
    }
    Ok(value.to_string())
}

fn incident_workspace_of(data: &Value) -> Result<IncidentWorkspace, SupportError> {
    let rows = items_of(data)?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(incident_of(row)?);
    }
    let tickets = rows_of(data, "tickets", "incident workspace")?
        .iter()
        .map(incident_source_of)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(IncidentWorkspace {
        items,
        tickets,
        can_manage: bool_of(data, "canManage", "incident workspace")?,
    })
}

fn incident_detail_of(data: &Value, want_id: &str) -> Result<IncidentDetail, SupportError> {
    let row = row_of(data, "incident")?;
    let incident = incident_of(row)?;
    if incident.id != want_id {
        return Err(malformed("incident"));
    }
    let links = rows_of(data, "links", "incident")?
        .iter()
        .map(incident_link_of)
        .collect::<Result<Vec<_>, _>>()?;
    let recipients = rows_of(data, "recipients", "incident")?
        .iter()
        .map(recipient_of)
        .collect::<Result<Vec<_>, _>>()?;
    let candidates = rows_of(data, "candidates", "incident")?
        .iter()
        .map(incident_candidate_of)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(IncidentDetail {
        incident,
        root_cause: opt_text(row, "root_cause", "incident")?,
        mitigation: opt_text(row, "mitigation", "incident")?,
        mitigated_by: opt_text(row, "mitigated_by", "incident")?,
        links,
        recipients,
        candidates,
        can_manage: bool_of(data, "canManage", "incident")?,
        can_work: bool_of(data, "canWork", "incident")?,
        can_review: bool_of(data, "canReview", "incident")?,
        can_reopen: bool_of(data, "canReopen", "incident")?,
    })
}

fn session_of(row: &Value) -> Result<SupportSession, SupportError> {
    let id = req_text(row, "id", "support session")?;
    if id.is_empty() {
        return Err(malformed("support session"));
    }
    let status = req_text(row, "status", "support session")?;
    let effective = opt_text(row, "effective_status", "support session")?;
    Ok(SupportSession {
        id,
        ticket_id: req_text(row, "ticket_id", "support session")?,
        ticket_version: req_num(row, "ticket_version", "support session")?,
        title: opt_text(row, "title", "support session")?,
        order_number: opt_text(row, "order_number", "support session")?,
        customer_name: opt_text(row, "customer_name", "support session")?,
        requested_for: req_text(row, "requested_for", "support session")?,
        requested_for_name: opt_text(row, "requested_for_name", "support session")?,
        reason: opt_text(row, "reason", "support session")?,
        effective_status: if effective.trim().is_empty() {
            status.clone()
        } else {
            effective
        },
        status,
        created_by: opt_text(row, "created_by", "support session")?,
        reviewed_by: opt_text(row, "reviewed_by", "support session")?,
        expires_at: req_num(row, "expires_at", "support session")?,
        version: req_num(row, "version", "support session")?,
        can_review: bool_of(row, "canReview", "support session")?,
        can_manage: bool_of(row, "canManage", "support session")?,
        can_approve: bool_of(row, "canApprove", "support session")?,
        can_issue_capability: bool_of(row, "canIssueCapability", "support session")?,
    })
}

fn session_ticket_of(row: &Value) -> Result<SessionTicketSource, SupportError> {
    let id = req_text(row, "id", "session ticket")?;
    if id.is_empty() {
        return Err(malformed("session ticket"));
    }
    Ok(SessionTicketSource {
        id,
        title: req_text(row, "title", "session ticket")?,
        version: req_num(row, "version", "session ticket")?,
    })
}

fn capability_of(row: &Value) -> Result<SessionCapability, SupportError> {
    let id = req_text(row, "id", "session capability")?;
    if id.is_empty() {
        return Err(malformed("session capability"));
    }
    Ok(SessionCapability {
        id,
        code: req_text(row, "code", "session capability")?,
        status: req_text(row, "status", "session capability")?,
        reason: opt_text(row, "reason", "session capability")?,
        issued_by: opt_text(row, "issued_by", "session capability")?,
        version: req_num(row, "version", "session capability")?,
    })
}

fn session_history_of(row: &Value) -> Result<SessionHistoryEvent, SupportError> {
    Ok(SessionHistoryEvent {
        id: opt_text(row, "id", "session history")?,
        version: row
            .get("version")
            .and_then(Value::as_i64)
            .unwrap_or_default(),
        action: opt_text(row, "action", "session history")?,
        reason: opt_text(row, "reason", "session history")?,
        status: opt_text(row, "status", "session history")?,
    })
}

fn validate_create_session(input: &CreateSession) -> Result<(), SupportError> {
    if !bounded(&input.ticket_id, 1, 200) || !version_ok(input.ticket_version) {
        return Err(invalid("Choose an active assigned case."));
    }
    if !bounded(&input.requested_for, 1, 200) {
        return Err(invalid("Reload the workspace before requesting a session."));
    }
    if !version_ok(input.expires_at) {
        return Err(invalid("Choose an expiry within the next eight hours (UTC)."));
    }
    if !bounded(&input.reason, 3, 2_000) {
        return Err(invalid("Add a business reason of at least 3 characters."));
    }
    Ok(())
}

fn validate_session_change(change: &SessionChangeInput) -> Result<(), SupportError> {
    if !version_ok(change.expected_version()) {
        return Err(invalid("Reload the session before recording the change."));
    }
    if !bounded(change.reason(), 3, 2_000) {
        return Err(invalid(
            "Add evidence or a reason of at least 3 characters.",
        ));
    }
    match change {
        SessionChangeInput::IssueCapability { code, .. } => {
            if !matches!(
                code.trim(),
                "customer_order_context" | "ticket_evidence_metadata"
            ) {
                return Err(invalid("Choose a capability to issue."));
            }
        }
        SessionChangeInput::RevokeCapability {
            capability_id,
            expected_capability_version,
            ..
        } => {
            if !bounded(capability_id, 1, 200) || !version_ok(*expected_capability_version) {
                return Err(invalid("Choose an active capability to revoke."));
            }
        }
        _ => {}
    }
    Ok(())
}

fn create_session_body(input: &CreateSession) -> Result<String, SupportError> {
    validate_create_session(input)?;
    Ok(serde_json::json!({
        "ticketId": input.ticket_id.trim(),
        "ticketVersion": input.ticket_version,
        "requestedFor": input.requested_for.trim(),
        "expiresAt": input.expires_at,
        "reason": input.reason.trim(),
    })
    .to_string())
}

fn session_change_body(id: &str, change: &SessionChangeInput) -> Result<String, SupportError> {
    validate_session_change(change)?;
    let mut value = serde_json::json!({
        "id": id,
        "action": change.action(),
        "expectedVersion": change.expected_version(),
        "reason": change.reason().trim(),
    });
    match change {
        SessionChangeInput::IssueCapability { code, .. } => {
            value["code"] = serde_json::json!(code.trim());
        }
        SessionChangeInput::RevokeCapability {
            capability_id,
            expected_capability_version,
            ..
        } => {
            value["capabilityId"] = serde_json::json!(capability_id.trim());
            value["expectedCapabilityVersion"] = serde_json::json!(expected_capability_version);
        }
        _ => {}
    }
    Ok(value.to_string())
}

fn session_workspace_of(data: &Value) -> Result<SessionWorkspace, SupportError> {
    let actor_id = req_text(data, "actorId", "session workspace")?;
    if actor_id.is_empty() {
        return Err(malformed("session workspace"));
    }
    let rows = data
        .get("rows")
        .and_then(Value::as_array)
        .ok_or_else(|| SupportError::Unavailable("missing rows in Support response".into()))?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(session_of(row)?);
    }
    let tickets = match data.get("tickets") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(rows)) => {
            let mut tickets = Vec::with_capacity(rows.len());
            for row in rows {
                tickets.push(session_ticket_of(row)?);
            }
            tickets
        }
        Some(_) => return Err(malformed("session workspace")),
    };
    Ok(SessionWorkspace {
        actor_id,
        items,
        tickets,
    })
}

fn session_detail_of(data: &Value, want_id: &str) -> Result<SessionDetail, SupportError> {
    let session = session_of(row_of(data, "support session")?)?;
    if session.id != want_id {
        return Err(malformed("support session"));
    }
    let capabilities = match data.get("capabilities") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(rows)) => rows
            .iter()
            .map(capability_of)
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => return Err(malformed("support session")),
    };
    let history = match data.get("history") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(rows)) => rows
            .iter()
            .filter_map(|row| session_history_of(row).ok())
            .collect(),
        Some(_) => return Err(malformed("support session")),
    };
    Ok(SessionDetail {
        session,
        capabilities,
        history,
    })
}

fn session_review_event_of(row: &Value) -> Result<SessionReviewEvent, SupportError> {
    Ok(SessionReviewEvent {
        id: opt_text(row, "id", "session review")?,
        version: row
            .get("version")
            .and_then(Value::as_i64)
            .unwrap_or_default(),
        action: opt_text(row, "action", "session review")?,
        actor_id: opt_text(row, "actor_id", "session review")?,
        reason: opt_text(row, "reason", "session review")?,
        status: opt_text(row, "status", "session review")?,
        created_at: row
            .get("created_at")
            .and_then(Value::as_i64)
            .unwrap_or_default(),
    })
}

fn session_capability_event_of(row: &Value) -> Result<SessionCapabilityEvent, SupportError> {
    let id = req_text(row, "id", "session capability event")?;
    let capability_id = req_text(row, "capability_id", "session capability event")?;
    if id.is_empty() || capability_id.is_empty() {
        return Err(malformed("session capability event"));
    }
    let action = req_text(row, "action", "session capability event")?;
    if !matches!(action.as_str(), "issue" | "reissue" | "revoke" | "session-revoke") {
        return Err(malformed("session capability event"));
    }
    Ok(SessionCapabilityEvent {
        id,
        capability_id,
        version: req_num(row, "version", "session capability event")?,
        action,
        actor_id: opt_text(row, "actor_id", "session capability event")?,
        reason: opt_text(row, "reason", "session capability event")?,
        status: req_text(row, "status", "session capability event")?,
        created_at: req_num(row, "created_at", "session capability event")?,
    })
}

fn session_review_of(data: &Value, want_id: &str) -> Result<SessionReview, SupportError> {
    if let Some(row) = data.get("row").and_then(Value::as_object) {
        let id = row
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| malformed("session review"))?;
        if id != want_id {
            return Err(malformed("session review"));
        }
    }
    let history = match data.get("history") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(rows)) => rows
            .iter()
            .filter_map(|row| session_review_event_of(row).ok())
            .collect(),
        Some(_) => return Err(malformed("session review")),
    };
    let capability_history = match data.get("capabilityHistory") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(rows)) => {
            let mut events = Vec::with_capacity(rows.len());
            for row in rows {
                events.push(session_capability_event_of(row)?);
            }
            events
        }
        Some(_) => return Err(malformed("session review")),
    };
    Ok(SessionReview {
        history,
        capability_history,
    })
}

fn session_context_evidence_of(row: &Value) -> Result<SessionContextEvidence, SupportError> {
    let id = req_text(row, "id", "session context evidence")?;
    if id.is_empty() {
        return Err(malformed("session context evidence"));
    }
    Ok(SessionContextEvidence {
        id,
        original_name: req_text(row, "original_name", "session context evidence")?,
        media_type: req_text(row, "media_type", "session context evidence")?,
        bytes: req_num(row, "bytes", "session context evidence")?,
        checksum_sha256: req_text(row, "checksum_sha256", "session context evidence")?,
        created_at: req_num(row, "created_at", "session context evidence")?,
    })
}

fn session_context_of(data: &Value, want_id: &str) -> Result<Option<SessionContext>, SupportError> {
    let raw = match data.get("context") {
        None | Some(Value::Null) => return Ok(None),
        Some(value) => value,
    };
    raw.as_object()
        .ok_or_else(|| malformed("session context"))?;
    let session_id = req_text(raw, "session_id", "session context")?;
    if session_id != want_id {
        return Err(malformed("session context"));
    }
    let ticket_id = req_text(raw, "ticket_id", "session context")?;
    let order_id = req_text(raw, "order_id", "session context")?;
    if ticket_id.is_empty() || order_id.is_empty() {
        return Err(malformed("session context"));
    }
    let mut evidence = Vec::new();
    match raw.get("evidence") {
        None | Some(Value::Null) => {}
        Some(Value::Array(rows)) => {
            for item in rows {
                evidence.push(session_context_evidence_of(item)?);
            }
        }
        Some(_) => return Err(malformed("session context")),
    }
    Ok(Some(SessionContext {
        session_id,
        expires_at: req_num(raw, "expires_at", "session context")?,
        ticket_id,
        title: opt_text(raw, "title", "session context")?,
        ticket_status: req_text(raw, "ticket_status", "session context")?,
        order_id,
        order_number: opt_text(raw, "order_number", "session context")?,
        order_kind: opt_text(raw, "order_kind", "session context")?,
        order_state: opt_text(raw, "order_state", "session context")?,
        due_date: opt_text(raw, "due_date", "session context")?,
        currency_code: opt_text(raw, "currency_code", "session context")?,
        evidence,
    }))
}

fn sla_policy_of(row: &Value) -> Result<SlaPolicyChoice, SupportError> {
    let id = req_text(row, "id", "SLA policy")?;
    if id.is_empty() {
        return Err(malformed("SLA policy"));
    }
    Ok(SlaPolicyChoice {
        id,
        name: req_text(row, "name", "SLA policy")?,
        version: req_num(row, "version", "SLA policy")?,
    })
}

fn sla_result_of(data: &Value) -> Result<SlaResult, SupportError> {
    let id = req_text(data, "id", "SLA result")?;
    if id.is_empty() {
        return Err(malformed("SLA result"));
    }
    Ok(SlaResult {
        id,
        version: req_num(data, "version", "SLA result")?,
    })
}

fn sla_result_bound(data: &Value, id: &str, version: i64) -> Result<SlaResult, SupportError> {
    let result = sla_result_of(data)?;
    if result.id != id || result.version != version {
        return Err(malformed("SLA result"));
    }
    Ok(result)
}

fn validate_sla_attach(input: &SlaAttach) -> Result<(), SupportError> {
    if !version_ok(input.expected_version) {
        return Err(invalid("Reload the ticket before attaching a target."));
    }
    if !bounded(&input.policy_id, 1, 200) || !version_ok(input.policy_version) {
        return Err(invalid("Choose an approved policy."));
    }
    if !bounded(&input.reason, 3, 2_000) {
        return Err(invalid(
            "Add evidence or a reason of at least 3 characters.",
        ));
    }
    Ok(())
}

fn sla_attach_body(ticket_id: &str, input: &SlaAttach) -> Result<String, SupportError> {
    validate_sla_attach(input)?;
    Ok(serde_json::json!({
        "action": "attach",
        "id": ticket_id,
        "expectedVersion": input.expected_version,
        "policyId": input.policy_id.trim(),
        "policyVersion": input.policy_version,
        "reason": input.reason.trim(),
    })
    .to_string())
}

fn holiday_ok(value: &str) -> bool {
    let bytes = value.trim().as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |start: usize, len: usize| -> Option<i64> {
        let mut out: i64 = 0;
        for index in start..start + len {
            let byte = *bytes.get(index)?;
            if !byte.is_ascii_digit() {
                return None;
            }
            out = out * 10 + i64::from(byte - b'0');
        }
        Some(out)
    };
    let (Some(year), Some(month), Some(day)) = (digits(0, 4), digits(5, 2), digits(8, 2)) else {
        return false;
    };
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

fn validate_sla_spec(spec: &SlaPolicySpec) -> Result<(), SupportError> {
    if !(1..=28_800).contains(&spec.target_minutes) {
        return Err(invalid(
            "Choose a resolution target between one minute and twenty working days.",
        ));
    }
    let cal = &spec.calendar;
    if !bounded(&cal.timezone, 1, 64) || cal.timezone.trim().contains(char::is_whitespace) {
        return Err(invalid("Choose a valid IANA timezone."));
    }
    if cal.weekdays.is_empty() || cal.weekdays.len() > 7 {
        return Err(invalid("Choose each working day once."));
    }
    let mut seen = [false; 7];
    for day in &cal.weekdays {
        if !(0..=6).contains(day) || seen[*day as usize] {
            return Err(invalid("Choose each working day once."));
        }
        seen[*day as usize] = true;
    }
    if !(0..=1_439).contains(&cal.opens_at_minute)
        || !(1..=1_440).contains(&cal.closes_at_minute)
        || cal.closes_at_minute <= cal.opens_at_minute
    {
        return Err(invalid(
            "Closing time must follow opening time within the same day.",
        ));
    }
    if cal.holidays.len() > 366 || cal.holidays.iter().any(|day| !holiday_ok(day)) {
        return Err(invalid("Use ISO dates for holidays."));
    }
    Ok(())
}

fn create_sla_policy_body(input: &CreateSlaPolicy) -> Result<String, SupportError> {
    if !bounded(&input.name, 3, 160) {
        return Err(invalid("Use a policy name of at least 3 characters."));
    }
    if !bounded(&input.reason, 3, 2_000) {
        return Err(invalid(
            "Add evidence or a reason of at least 3 characters.",
        ));
    }
    validate_sla_spec(&input.spec)?;
    let cal = &input.spec.calendar;
    Ok(serde_json::json!({
        "action": "create-policy",
        "name": input.name.trim(),
        "reason": input.reason.trim(),
        "policy": {
            "targetMinutes": input.spec.target_minutes,
            "pauseWhileWaiting": input.spec.pause_while_waiting,
            "calendar": {
                "timezone": cal.timezone.trim(),
                "weekdays": cal.weekdays,
                "opensAtMinute": cal.opens_at_minute,
                "closesAtMinute": cal.closes_at_minute,
                "holidays": cal.holidays.iter().map(|day| day.trim()).collect::<Vec<_>>(),
            },
        },
    })
    .to_string())
}

fn sla_policy_change_body(
    id: &str,
    change: &SlaPolicyChangeInput,
) -> Result<String, SupportError> {
    if !version_ok(change.expected_version()) {
        return Err(invalid("Reload the policy before recording the decision."));
    }
    if !bounded(change.reason(), 3, 2_000) {
        return Err(invalid(
            "Add evidence or a reason of at least 3 characters.",
        ));
    }
    Ok(serde_json::json!({
        "action": change.action(),
        "id": id,
        "expectedVersion": change.expected_version(),
        "reason": change.reason().trim(),
    })
    .to_string())
}

fn sla_acknowledge_body(id: &str, input: &SlaAcknowledge) -> Result<String, SupportError> {
    if !version_ok(input.expected_version) {
        return Err(invalid("Reload the escalation before recording acceptance."));
    }
    if !bounded(&input.reason, 3, 2_000) {
        return Err(invalid(
            "Add evidence or a reason of at least 3 characters.",
        ));
    }
    Ok(serde_json::json!({
        "action": "acknowledge",
        "id": id,
        "expectedVersion": input.expected_version,
        "reason": input.reason.trim(),
    })
    .to_string())
}

fn evidence_item_of(row: &Value) -> Result<EvidenceItem, SupportError> {
    let id = req_text(row, "id", "evidence")?;
    if id.is_empty() {
        return Err(malformed("evidence"));
    }
    let legal_hold = match row.get("legal_hold") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => value.as_i64().is_some_and(|count| count != 0),
        Some(_) => return Err(malformed("evidence")),
    };
    let revoked_at = match row.get("revoked_at") {
        None | Some(Value::Null) => None,
        Some(Value::Number(value)) => Some(value.as_i64().ok_or_else(|| malformed("evidence"))?),
        Some(_) => return Err(malformed("evidence")),
    };
    Ok(EvidenceItem {
        id,
        original_name: opt_text(row, "original_name", "evidence")?,
        media_type: opt_text(row, "media_type", "evidence")?,
        bytes: row.get("bytes").and_then(Value::as_i64).unwrap_or_default(),
        checksum_sha256: opt_text(row, "checksum_sha256", "evidence")?,
        created_at: row
            .get("created_at")
            .and_then(Value::as_i64)
            .unwrap_or_default(),
        created_by: opt_text(row, "created_by", "evidence")?,
        revoked_at,
        legal_hold,
    })
}

fn evidence_workspace_of(data: &Value) -> Result<EvidenceWorkspace, SupportError> {
    let rows = items_of(data)?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(evidence_item_of(row)?);
    }
    Ok(EvidenceWorkspace {
        items,
        can_change: bool_of(data, "canChange", "evidence workspace")?,
        can_share: bool_of(data, "canShare", "evidence workspace")?,
    })
}

fn validate_bind_evidence(input: &BindEvidence) -> Result<(), SupportError> {
    if !version_ok(input.expected_version) {
        return Err(invalid("Reload the ticket before binding evidence."));
    }
    if input.attachment_set_ids.len() != 1
        || input
            .attachment_set_ids
            .first()
            .is_none_or(|set_id| !bounded(set_id, 1, 200))
    {
        return Err(invalid("Choose exactly one reviewed file set."));
    }
    if !bounded(&input.reason, 3, 2_000) {
        return Err(invalid(
            "Add evidence or a reason of at least 3 characters.",
        ));
    }
    Ok(())
}

fn bind_evidence_body(ticket_id: &str, input: &BindEvidence) -> Result<String, SupportError> {
    validate_bind_evidence(input)?;
    Ok(serde_json::json!({
        "action": "bind-evidence",
        "id": ticket_id,
        "expectedVersion": input.expected_version,
        "attachmentSetIds": input.attachment_set_ids.iter().map(|set_id| set_id.trim()).collect::<Vec<_>>(),
        "reason": input.reason.trim(),
    })
    .to_string())
}

fn validate_revoke_evidence(input: &RevokeEvidence) -> Result<(), SupportError> {
    if !version_ok(input.expected_version) {
        return Err(invalid("Reload the ticket before withdrawing evidence."));
    }
    if !bounded(&input.attachment_id, 1, 200) {
        return Err(invalid("Choose the evidence to withdraw."));
    }
    if !bounded(&input.reason, 3, 2_000) {
        return Err(invalid(
            "Add evidence or a reason of at least 3 characters.",
        ));
    }
    Ok(())
}

fn revoke_evidence_body(ticket_id: &str, input: &RevokeEvidence) -> Result<String, SupportError> {
    validate_revoke_evidence(input)?;
    Ok(serde_json::json!({
        "action": "revoke-evidence",
        "id": ticket_id,
        "expectedVersion": input.expected_version,
        "attachmentId": input.attachment_id.trim(),
        "reason": input.reason.trim(),
    })
    .to_string())
}

fn stage_id_ok(value: &str) -> bool {
    let value = value.trim();
    !value.is_empty()
        && value.chars().count() <= 180
        && !value.chars().any(char::is_control)
        && !value.contains('/')
        && !value.contains('\\')
}

fn stage_id_of(row: &Value, key: &str, kind: &str) -> Result<String, SupportError> {
    let value = req_text(row, key, kind)?;
    if !stage_id_ok(&value) {
        return Err(malformed(kind));
    }
    Ok(value.trim().to_owned())
}

fn validate_create_evidence_set(
    ticket_id: &str,
    expected_version: i64,
) -> Result<(), SupportError> {
    if !stage_id_ok(ticket_id) {
        return Err(invalid("ticket id is required"));
    }
    if !version_ok(expected_version) {
        return Err(invalid("Reload the ticket before preparing evidence files."));
    }
    Ok(())
}

fn create_evidence_set_body(
    ticket_id: &str,
    purpose: &EvidencePurpose,
    expected_version: i64,
) -> Result<String, SupportError> {
    validate_create_evidence_set(ticket_id, expected_version)?;
    Ok(serde_json::json!({
        "targetType": "support_ticket",
        "targetId": ticket_id.trim(),
        "componentKind": "action",
        "componentRef": purpose.component_ref(),
        "purposeKey": purpose.as_str(),
        "expectedTargetVersion": expected_version,
    })
    .to_string())
}

fn evidence_set_link_of(row: &Value) -> Result<EvidenceSetLink, SupportError> {
    let source_id = match row.get("sourceId") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if stage_id_ok(value) => Some(value.trim().to_owned()),
        Some(_) => return Err(malformed("evidence file set")),
    };
    let source_state = match row.get("sourceState") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if bounded(value, 1, 64) => {
            Some(value.trim().to_owned())
        }
        Some(_) => return Err(malformed("evidence file set")),
    };
    let bytes = match row.get("bytes") {
        None | Some(Value::Null) => None,
        Some(Value::Number(value)) => Some(
            value
                .as_i64()
                .filter(|count| (0..=EVIDENCE_MAX_BYTES).contains(count))
                .ok_or_else(|| malformed("evidence file set"))?,
        ),
        Some(_) => return Err(malformed("evidence file set")),
    };
    let preview_available = match row.get("previewAvailable") {
        Some(Value::Bool(value)) => *value,
        _ => return Err(malformed("evidence file set")),
    };
    Ok(EvidenceSetLink {
        id: stage_id_of(row, "id", "evidence file set")?,
        source_id,
        filename: req_text(row, "filename", "evidence file set")?,
        media_type: req_text(row, "mediaType", "evidence file set")?,
        bytes,
        source_state,
        link_state: req_text(row, "linkState", "evidence file set")?,
        preview_available,
    })
}

fn evidence_set_of(
    data: &Value,
    ticket_id: &str,
    purpose: &EvidencePurpose,
    expected_version: i64,
) -> Result<EvidenceSet, SupportError> {
    if req_text(data, "targetType", "evidence file set")? != "support_ticket"
        || stage_id_of(data, "targetId", "evidence file set")? != ticket_id.trim()
        || req_text(data, "componentKind", "evidence file set")? != "action"
        || req_text(data, "purposeKey", "evidence file set")? != purpose.as_str()
    {
        return Err(malformed("evidence file set"));
    }
    let component_ref = match data.get("componentRef") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.clone()),
        Some(_) => return Err(malformed("evidence file set")),
    };
    if component_ref.as_deref() != Some(purpose.component_ref()) {
        return Err(malformed("evidence file set"));
    }
    let seen_version = req_num(data, "expectedTargetVersion", "evidence file set")?;
    if seen_version != expected_version {
        return Err(malformed("evidence file set"));
    }
    let state = req_text(data, "state", "evidence file set")?;
    if state != "draft" {
        return Err(malformed("evidence file set"));
    }
    let rows = data
        .get("links")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed("evidence file set"))?;
    if rows.len() > 100 {
        return Err(malformed("evidence file set"));
    }
    let mut links = Vec::with_capacity(rows.len());
    for row in rows {
        links.push(evidence_set_link_of(row)?);
    }
    Ok(EvidenceSet {
        id: stage_id_of(data, "id", "evidence file set")?,
        target_type: "support_ticket".to_owned(),
        target_id: ticket_id.trim().to_owned(),
        component_kind: "action".to_owned(),
        component_ref,
        purpose_key: purpose.as_str().to_owned(),
        expected_target_version: seen_version,
        required_count: req_num(data, "requiredCount", "evidence file set")?,
        max_files: req_num(data, "maxFiles", "evidence file set")?,
        state,
        links,
    })
}

fn validate_reserve_evidence_file(
    set_id: &str,
    filename: &str,
    media_type: &str,
    bytes_len: i64,
) -> Result<(), SupportError> {
    if !stage_id_ok(set_id) {
        return Err(invalid("evidence file set is required"));
    }
    let filename = filename.trim();
    if filename.is_empty()
        || filename.chars().count() > 255
        || filename.chars().any(char::is_control)
    {
        return Err(invalid(
            "Select a file with a name of at most 255 characters.",
        ));
    }
    if !evidence_media_ok(media_type) {
        return Err(invalid("Choose a supported evidence file."));
    }
    if !(1..=EVIDENCE_MAX_BYTES).contains(&bytes_len) {
        return Err(invalid(
            "Select an evidence file between 1 byte and 10 MB.",
        ));
    }
    Ok(())
}

pub fn evidence_media_ok(media_type: &str) -> bool {
    matches!(
        media_type.trim(),
        "image/jpeg" | "image/png" | "image/webp" | "image/heic" | "image/heif" | "application/pdf"
    )
}

fn reserve_evidence_file_body(
    filename: &str,
    media_type: &str,
    bytes_len: i64,
) -> Result<String, SupportError> {
    Ok(serde_json::json!({
        "filename": filename.trim(),
        "mediaType": media_type.trim(),
        "bytes": bytes_len,
    })
    .to_string())
}

fn evidence_reservation_of(data: &Value) -> Result<EvidenceReservation, SupportError> {
    let replay = match data.get("replay") {
        Some(Value::Bool(value)) => *value,
        _ => return Err(malformed("evidence file reservation")),
    };
    Ok(EvidenceReservation {
        upload_intent_id: stage_id_of(data, "upload_intent_id", "evidence file reservation")?,
        attachment_link_id: stage_id_of(
            data,
            "attachment_link_id",
            "evidence file reservation",
        )?,
        expires_at: req_num(data, "expires_at", "evidence file reservation")?,
        replay,
    })
}

fn evidence_completion_of(
    data: &Value,
    reservation: &EvidenceReservation,
    set_id: &str,
) -> Result<EvidenceCompletion, SupportError> {
    let completion = EvidenceCompletion {
        upload_intent_id: stage_id_of(data, "uploadIntentId", "evidence file upload")?,
        attachment_link_id: stage_id_of(data, "attachmentLinkId", "evidence file upload")?,
        attachment_set_id: stage_id_of(data, "attachmentSetId", "evidence file upload")?,
        source_id: stage_id_of(data, "sourceId", "evidence file upload")?,
        state: req_text(data, "state", "evidence file upload")?,
        status: req_text(data, "status", "evidence file upload")?,
        replay: match data.get("replay") {
            Some(Value::Bool(value)) => *value,
            _ => return Err(malformed("evidence file upload")),
        },
    };
    if completion.upload_intent_id != reservation.upload_intent_id
        || completion.attachment_link_id != reservation.attachment_link_id
        || completion.attachment_set_id != set_id.trim()
        || !matches!(
            completion.status.as_str(),
            "scan_pending" | "available" | "scan_error" | "malware_rejected" | "destroyed"
                | "scan_receipt_invalid"
        )
    {
        return Err(malformed("evidence file upload"));
    }
    Ok(completion)
}

fn evidence_scan_of(data: &Value) -> Result<EvidenceScan, SupportError> {
    let state = req_text(data, "state", "evidence file scan")?;
    if state.is_empty() || state.chars().count() > 64 {
        return Err(malformed("evidence file scan"));
    }
    Ok(EvidenceScan {
        source_id: stage_id_of(data, "sourceId", "evidence file scan")?,
        state,
    })
}

fn portal_email_ok(value: &str) -> bool {
    let value = value.trim();
    if value.len() > 254 || value.contains(char::is_whitespace) {
        return false;
    }
    let mut parts = value.split('@');
    let local = parts.next().unwrap_or_default();
    let domain = parts.next().unwrap_or_default();
    !local.is_empty()
        && !domain.is_empty()
        && parts.next().is_none()
        && domain.contains('.')
}

fn validate_portal_prepare(input: &CreatePortalBinding) -> Result<(), SupportError> {
    if !bounded(&input.ticket_id, 1, 200) || !version_ok(input.ticket_version) {
        return Err(invalid("Choose a current Helpdesk case."));
    }
    if !bounded(&input.customer_name, 1, 160) {
        return Err(invalid("Provide the customer name."));
    }
    if !portal_email_ok(&input.email) {
        return Err(invalid("Provide a valid customer email."));
    }
    if !bounded(&input.subject, 3, 160) {
        return Err(invalid("Use a customer-facing subject of at least 3 characters."));
    }
    if !bounded(&input.summary, 3, 4_000) {
        return Err(invalid(
            "Provide a complete reviewed customer summary.",
        ));
    }
    let future = match now_ms() {
        Some(now) => input.expires_at > now,
        None => false,
    };
    if !future {
        return Err(invalid("Choose a future access expiry."));
    }
    if !bounded(&input.reason, 3, 2_000) {
        return Err(invalid(
            "Add evidence or a reason of at least 3 characters.",
        ));
    }
    Ok(())
}

fn validate_portal_decision(input: &PortalDecisionInput) -> Result<(), SupportError> {
    if !version_ok(input.expected_version()) {
        return Err(invalid("Reload the current customer access."));
    }
    if !bounded(input.reason(), 3, 2_000) {
        return Err(invalid(
            "Add evidence or a reason of at least 3 characters.",
        ));
    }
    Ok(())
}

fn validate_portal_respond(input: &PortalRespond) -> Result<(), SupportError> {
    if !version_ok(input.expected_binding_version) || input.expected_response_version < 0 {
        return Err(invalid(
            "Reload the exact binding and response before publishing.",
        ));
    }
    if !bounded(&input.message, 3, 4_000) {
        return Err(invalid("Provide a complete customer response."));
    }
    if !bounded(&input.reason, 3, 2_000) {
        return Err(invalid(
            "Add evidence or a reason of at least 3 characters.",
        ));
    }
    Ok(())
}

fn portal_prepare_body(input: &CreatePortalBinding) -> Result<String, SupportError> {
    validate_portal_prepare(input)?;
    Ok(serde_json::json!({
        "ticketId": input.ticket_id.trim(),
        "ticketVersion": input.ticket_version,
        "customerName": input.customer_name.trim(),
        "email": input.email.trim().to_lowercase(),
        "subject": input.subject.trim(),
        "summary": input.summary.trim(),
        "expiresAt": input.expires_at,
        "reason": input.reason.trim(),
    })
    .to_string())
}

fn portal_decision_body(input: &PortalDecisionInput) -> Result<String, SupportError> {
    validate_portal_decision(input)?;
    Ok(serde_json::json!({
        "expectedVersion": input.expected_version(),
        "action": input.action(),
        "reason": input.reason().trim(),
    })
    .to_string())
}

fn portal_respond_body(input: &PortalRespond) -> Result<String, SupportError> {
    validate_portal_respond(input)?;
    Ok(serde_json::json!({
        "expectedBindingVersion": input.expected_binding_version,
        "expectedResponseVersion": input.expected_response_version,
        "message": input.message.trim(),
        "reason": input.reason.trim(),
    })
    .to_string())
}

fn validate_portal_acknowledge(input: &PortalAcknowledge) -> Result<(), SupportError> {
    if !version_ok(input.expected_binding_version) || !version_ok(input.response_version) {
        return Err(invalid(
            "Reload the exact published response before acknowledging it.",
        ));
    }
    if !bounded(&input.response_id, 1, 200) {
        return Err(invalid("Choose a valid response."));
    }
    if !bounded(&input.note, 0, 500) {
        return Err(invalid("Keep the note short."));
    }
    Ok(())
}

fn portal_acknowledge_body(input: &PortalAcknowledge) -> Result<String, SupportError> {
    validate_portal_acknowledge(input)?;
    Ok(serde_json::json!({
        "expectedBindingVersion": input.expected_binding_version,
        "responseId": input.response_id.trim(),
        "responseVersion": input.response_version,
        "note": input.note.trim(),
    })
    .to_string())
}

fn portal_ticket_of(row: &Value) -> Result<PortalTicket, SupportError> {
    let id = req_text(row, "id", "portal ticket")?;
    if id.is_empty() {
        return Err(malformed("portal ticket"));
    }
    Ok(PortalTicket {
        id,
        version: req_num(row, "version", "portal ticket")?,
        title: req_text(row, "title", "portal ticket")?,
        status: req_text(row, "status", "portal ticket")?,
        source_kind: opt_text(row, "sourceKind", "portal ticket")?,
    })
}

fn portal_response_of(row: &Value) -> Result<Option<PortalResponse>, SupportError> {
    match row {
        Value::Null => Ok(None),
        Value::Object(_) => {
            let id = req_text(row, "id", "portal response")?;
            if id.is_empty() {
                return Err(malformed("portal response"));
            }
            Ok(Some(PortalResponse {
                id,
                version: req_num(row, "version", "portal response")?,
                message: req_text(row, "message", "portal response")?,
                published_at: req_num(row, "publishedAt", "portal response")?,
            }))
        }
        _ => Err(malformed("portal response")),
    }
}

fn portal_binding_of(row: &Value) -> Result<PortalBinding, SupportError> {
    let id = req_text(row, "id", "portal binding")?;
    if id.is_empty() {
        return Err(malformed("portal binding"));
    }
    let status = req_text(row, "status", "portal binding")?;
    if !matches!(status.as_str(), "draft" | "approved" | "rejected" | "revoked") {
        return Err(malformed("portal binding"));
    }
    let acknowledged_at = match row.get("acknowledgedAt") {
        None | Some(Value::Null) => None,
        Some(Value::Number(value)) => Some(
            value
                .as_i64()
                .ok_or_else(|| malformed("portal binding"))?,
        ),
        Some(_) => return Err(malformed("portal binding")),
    };
    Ok(PortalBinding {
        id,
        ticket_id: req_text(row, "ticketId", "portal binding")?,
        ticket_version: req_num(row, "ticketVersion", "portal binding")?,
        customer_name: req_text(row, "customerName", "portal binding")?,
        email: req_text(row, "email", "portal binding")?,
        subject: req_text(row, "subject", "portal binding")?,
        summary: req_text(row, "summary", "portal binding")?,
        expires_at: req_num(row, "expiresAt", "portal binding")?,
        status,
        version: req_num(row, "version", "portal binding")?,
        can_approve: bool_of(row, "canApprove", "portal binding")?,
        can_reject: bool_of(row, "canReject", "portal binding")?,
        can_revoke: bool_of(row, "canRevoke", "portal binding")?,
        can_respond: bool_of(row, "canRespond", "portal binding")?,
        response: match row.get("response") {
            None | Some(Value::Null) => None,
            Some(value) => portal_response_of(value)?,
        },
        acknowledged_at,
    })
}

fn portal_workspace_of(data: &Value) -> Result<PortalWorkspace, SupportError> {
    let rows = data
        .get("bindings")
        .and_then(Value::as_array)
        .ok_or_else(|| SupportError::Unavailable("missing bindings in Support response".into()))?;
    let mut bindings = Vec::with_capacity(rows.len());
    for row in rows {
        bindings.push(portal_binding_of(row)?);
    }
    let ticket = match data.get("ticket") {
        None | Some(Value::Null) => None,
        Some(row) => Some(portal_ticket_of(row)?),
    };
    Ok(PortalWorkspace {
        schema_available: bool_of(data, "schemaAvailable", "portal workspace")?,
        available: bool_of(data, "available", "portal workspace")?,
        can_prepare: bool_of(data, "canPrepare", "portal workspace")?,
        ticket,
        bindings,
    })
}

fn customer_shared_file_of(row: &Value) -> Result<CustomerPortalFile, SupportError> {
    let link_id = req_text(row, "linkId", "customer portal file")?;
    let label = req_text(row, "label", "customer portal file")?;
    if link_id.trim().is_empty() || label.trim().is_empty() {
        return Err(malformed("customer portal file"));
    }
    if !bool_of(row, "previewAvailable", "customer portal file")? {
        return Err(malformed("customer portal file"));
    }
    Ok(CustomerPortalFile {
        link_id,
        label,
        preview_available: true,
    })
}

fn customer_portal_item_of(row: &Value) -> Result<CustomerPortalItem, SupportError> {
    let id = req_text(row, "id", "customer portal item")?;
    let ticket_id = req_text(row, "ticketId", "customer portal item")?;
    if id.trim().is_empty() || ticket_id.trim().is_empty() {
        return Err(malformed("customer portal item"));
    }
    let version = req_num(row, "version", "customer portal item")?;
    let expires_at = req_num(row, "expiresAt", "customer portal item")?;
    if !version_ok(version) || expires_at < 0 {
        return Err(malformed("customer portal item"));
    }
    let acknowledged_at = match row.get("acknowledgedAt") {
        None | Some(Value::Null) => None,
        Some(Value::Number(value)) => Some(
            value
                .as_i64()
                .ok_or_else(|| malformed("customer portal item"))?,
        ),
        Some(_) => return Err(malformed("customer portal item")),
    };
    if acknowledged_at.is_some_and(|value| value < 0) {
        return Err(malformed("customer portal item"));
    }
    let shared_files = match row.get("sharedFiles") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(rows)) => {
            let mut files = Vec::with_capacity(rows.len());
            for file in rows {
                files.push(customer_shared_file_of(file)?);
            }
            files
        }
        Some(_) => return Err(malformed("customer portal item")),
    };
    Ok(CustomerPortalItem {
        id,
        ticket_id,
        subject: req_text(row, "subject", "customer portal item")?,
        summary: req_text(row, "summary", "customer portal item")?,
        customer_name: req_text(row, "customerName", "customer portal item")?,
        version,
        expires_at,
        response: match row.get("response") {
            None | Some(Value::Null) => None,
            Some(value) => portal_response_of(value)?,
        },
        acknowledged_at,
        shared_files,
    })
}

fn customer_portal_of(data: &Value) -> Result<CustomerPortalWorkspace, SupportError> {
    let context_key = req_text(data, "contextKey", "customer portal")?;
    if context_key.trim().is_empty() {
        return Err(malformed("customer portal"));
    }
    let rows = data
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| SupportError::Unavailable("missing items in Support response".into()))?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(customer_portal_item_of(row)?);
    }
    Ok(CustomerPortalWorkspace {
        schema_available: bool_of(data, "schemaAvailable", "customer portal")?,
        context_key,
        items,
    })
}

fn portal_acknowledgement_of(
    data: &Value,
    binding_id: &str,
    input: &PortalAcknowledge,
    key: &str,
) -> Result<PortalAcknowledgementResult, SupportError> {
    let result = PortalAcknowledgementResult {
        id: req_text(data, "id", "customer acknowledgement")?,
        binding_id: req_text(data, "bindingId", "customer acknowledgement")?,
        response_id: req_text(data, "responseId", "customer acknowledgement")?,
        response_version: req_num(data, "responseVersion", "customer acknowledgement")?,
        status: req_text(data, "status", "customer acknowledgement")?,
        created_at: req_num(data, "createdAt", "customer acknowledgement")?,
    };
    if result.id != format!("support-portal-ack-{key}")
        || result.binding_id != binding_id
        || result.response_id != input.response_id.trim()
        || result.response_version != input.response_version
        || result.status != "acknowledged"
        || result.created_at < 0
    {
        return Err(malformed("customer acknowledgement"));
    }
    Ok(result)
}

fn portal_result_bound(
    data: &Value,
    want_id: Option<&str>,
    want_version: i64,
) -> Result<TicketResult, SupportError> {
    let result = result_of(data)?;
    if result.version != want_version || want_id.is_some_and(|id| result.id != id) {
        return Err(malformed("portal result"));
    }
    Ok(result)
}

fn sla_spec_of(row: &Value) -> Result<SlaPolicySpec, SupportError> {
    let cal = row
        .get("calendar")
        .filter(|value| value.is_object())
        .ok_or_else(|| malformed("SLA policy"))?;
    let weekdays = cal
        .get("weekdays")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed("SLA policy"))?;
    let mut days = Vec::with_capacity(weekdays.len());
    for day in weekdays {
        days.push(day.as_i64().ok_or_else(|| malformed("SLA policy"))?);
    }
    let mut holidays = Vec::new();
    match cal.get("holidays") {
        None | Some(Value::Null) => {}
        Some(Value::Array(rows)) => {
            holidays.reserve(rows.len());
            for day in rows {
                holidays.push(
                    day.as_str()
                        .ok_or_else(|| malformed("SLA policy"))?
                        .to_owned(),
                );
            }
        }
        Some(_) => return Err(malformed("SLA policy")),
    }
    Ok(SlaPolicySpec {
        target_minutes: req_num(row, "targetMinutes", "SLA policy")?,
        pause_while_waiting: bool_of(row, "pauseWhileWaiting", "SLA policy")?,
        calendar: SlaCalendar {
            timezone: req_text(cal, "timezone", "SLA policy")?,
            weekdays: days,
            opens_at_minute: req_num(cal, "opensAtMinute", "SLA policy")?,
            closes_at_minute: req_num(cal, "closesAtMinute", "SLA policy")?,
            holidays,
        },
    })
}

fn sla_policy_record_of(row: &Value) -> Result<SlaPolicyRecord, SupportError> {
    let id = req_text(row, "id", "SLA policy")?;
    if id.is_empty() {
        return Err(malformed("SLA policy"));
    }
    let spec_row = row
        .get("policy")
        .filter(|value| value.is_object())
        .ok_or_else(|| malformed("SLA policy"))?;
    Ok(SlaPolicyRecord {
        id,
        name: req_text(row, "name", "SLA policy")?,
        version: req_num(row, "version", "SLA policy")?,
        status: req_text(row, "status", "SLA policy")?,
        created_by: opt_text(row, "createdBy", "SLA policy")?,
        can_approve: bool_of(row, "canApprove", "SLA policy")?,
        spec: sla_spec_of(spec_row)?,
    })
}

fn sla_alert_of(row: &Value) -> Result<SlaAlert, SupportError> {
    let id = req_text(row, "id", "SLA alert")?;
    if id.is_empty() {
        return Err(malformed("SLA alert"));
    }
    let can_ack = match row.get("can_ack") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => value.as_i64().is_some_and(|count| count != 0),
        Some(_) => return Err(malformed("SLA alert")),
    };
    let recipients = match row.get("recipients") {
        None | Some(Value::Null) => 0,
        Some(value) => value
            .as_i64()
            .ok_or_else(|| malformed("SLA alert"))?,
    };
    Ok(SlaAlert {
        id,
        ticket_id: req_text(row, "ticket_id", "SLA alert")?,
        title: opt_text(row, "title", "SLA alert")?,
        breached_at: req_num(row, "breached_at", "SLA alert")?,
        version: req_num(row, "version", "SLA alert")?,
        acknowledged_by: opt_text(row, "acknowledged_by", "SLA alert")?,
        reason: opt_text(row, "reason", "SLA alert")?,
        recipients,
        can_ack,
    })
}

fn sla_clock_item_of(row: &Value) -> Result<SlaClockItem, SupportError> {
    let clock = match row.get("clock") {
        None | Some(Value::Null) => None,
        Some(value @ Value::Object(_)) => Some(value),
        Some(_) => return Err(malformed("SLA case")),
    };
    let clock_num = |key: &str| -> Result<Option<i64>, SupportError> {
        match clock.and_then(|value| value.get(key)) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value
                .as_i64()
                .map(Some)
                .ok_or_else(|| malformed("SLA case")),
        }
    };
    Ok(SlaClockItem {
        id: opt_text(row, "id", "SLA case")?,
        title: opt_text(row, "title", "SLA case")?,
        status: opt_text(row, "status", "SLA case")?,
        owner_id: opt_text(row, "ownerId", "SLA case")?,
        policy_id: opt_text(row, "policyId", "SLA case")?,
        policy_version: match row.get("policyVersion") {
            None | Some(Value::Null) => 0,
            Some(value) => value.as_i64().ok_or_else(|| malformed("SLA case"))?,
        },
        clock_state: match clock.and_then(|value| value.get("state")) {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(value)) => value.clone(),
            Some(_) => return Err(malformed("SLA case")),
        },
        due_at: clock_num("dueAt")?,
        breached_at: clock_num("breachedAt")?,
    })
}

fn sla_workspace_of(data: &Value) -> Result<SlaWorkspace, SupportError> {
    let policies = match data.get("policies") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(rows)) => {
            let mut policies = Vec::with_capacity(rows.len());
            for row in rows {
                policies.push(sla_policy_record_of(row)?);
            }
            policies
        }
        Some(_) => return Err(malformed("SLA workspace")),
    };
    let alerts = match data.get("alerts") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(rows)) => {
            let mut alerts = Vec::with_capacity(rows.len());
            for row in rows {
                alerts.push(sla_alert_of(row)?);
            }
            alerts
        }
        Some(_) => return Err(malformed("SLA workspace")),
    };
    let items = match data.get("items") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(rows)) => rows
            .iter()
            .map(sla_clock_item_of)
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => return Err(malformed("SLA workspace")),
    };
    let now = match data.get("now") {
        None | Some(Value::Null) => 0,
        Some(Value::Number(value)) => {
            value.as_i64().ok_or_else(|| malformed("SLA workspace"))?
        }
        Some(_) => return Err(malformed("SLA workspace")),
    };
    Ok(SlaWorkspace {
        can_manage: bool_of(data, "canManage", "SLA workspace")?,
        can_create: bool_of(data, "canCreate", "SLA workspace")?,
        now,
        policies,
        alerts,
        items,
    })
}

fn policy_id_ok(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200 && !value.chars().any(char::is_control)
}

fn sla_policy_detail_of(data: &Value, want_id: &str) -> Result<SlaPolicyDetail, SupportError> {
    let id = req_text(data, "id", "SLA policy")?;
    if id.is_empty() || id != want_id {
        return Err(malformed("SLA policy"));
    }
    let spec_row = data
        .get("policy_json")
        .filter(|value| value.is_object())
        .ok_or_else(|| malformed("SLA policy"))?;
    let approved_at = match data.get("approved_at") {
        None | Some(Value::Null) => None,
        Some(Value::Number(value)) => Some(
            value
                .as_i64()
                .ok_or_else(|| malformed("SLA policy"))?,
        ),
        Some(_) => return Err(malformed("SLA policy")),
    };
    Ok(SlaPolicyDetail {
        id,
        name: req_text(data, "name", "SLA policy")?,
        status: req_text(data, "status", "SLA policy")?,
        version: req_num(data, "version", "SLA policy")?,
        created_by: opt_text(data, "created_by", "SLA policy")?,
        approved_by: opt_text(data, "approved_by", "SLA policy")?,
        approved_at,
        created_at: req_num(data, "created_at", "SLA policy")?,
        updated_at: req_num(data, "updated_at", "SLA policy")?,
        spec: sla_spec_of(spec_row)?,
    })
}

fn sla_policy_work_item_of(row: &Value) -> Result<SlaPolicyWorkItem, SupportError> {
    let kind_text = "SLA policy work item";
    let id = req_text(row, "id", kind_text)?;
    if id.is_empty() {
        return Err(malformed(kind_text));
    }
    let mut relationships = Vec::new();
    if let Some(rows) = row.get("relationships").and_then(Value::as_array) {
        for rel in rows {
            relationships.push(
                rel.as_str()
                    .ok_or_else(|| malformed(kind_text))?
                    .to_owned(),
            );
        }
    }
    Ok(SlaPolicyWorkItem {
        id,
        kind: opt_text(row, "type", kind_text)?,
        title: opt_text(row, "title", kind_text)?,
        detail: opt_text(row, "detail", kind_text)?,
        href: opt_text(row, "href", kind_text)?,
        status: opt_text(row, "status", kind_text)?,
        updated_at: req_num(row, "updatedAt", kind_text)?,
        queue: req_text(row, "queue", kind_text)?,
        can_act: bool_of(row, "canAct", kind_text)?,
        responsible_queue: opt_text(row, "responsibleQueue", kind_text)?,
        next_action: opt_text(row, "nextAction", kind_text)?,
        blocker: opt_text(row, "blocker", kind_text)?,
        relationships,
    })
}

fn team_active_of(row: &Value) -> Result<bool, SupportError> {
    match row.get("active") {
        Some(Value::Bool(value)) => Ok(*value),
        Some(Value::Number(value)) => value
            .as_i64()
            .map(|number| number != 0)
            .ok_or_else(|| malformed("service team")),
        _ => Err(malformed("service team")),
    }
}

fn team_handler_of(row: &Value) -> Result<TeamHandler, SupportError> {
    let user_id = req_text(row, "user_id", "service team member")?;
    if user_id.is_empty() {
        return Err(malformed("service team member"));
    }
    Ok(TeamHandler {
        user_id,
        responsibility: req_text(row, "responsibility", "service team member")?,
    })
}

fn team_coverage_of(row: &Value) -> Result<TeamCoverageRow, SupportError> {
    Ok(TeamCoverageRow {
        category: req_text(row, "category", "service team coverage")?,
        scope_kind: req_text(row, "scope_kind", "service team coverage")?,
        scope_node_id: req_text(row, "scope_node_id", "service team coverage")?,
    })
}

fn team_handlers_of(row: &Value) -> Result<Vec<TeamHandler>, SupportError> {
    match row.get("members") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(rows)) => rows.iter().map(team_handler_of).collect(),
        Some(_) => Err(malformed("service team")),
    }
}

fn team_coverage_rows_of(row: &Value) -> Result<Vec<TeamCoverageRow>, SupportError> {
    match row.get("coverage") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(rows)) => rows.iter().map(team_coverage_of).collect(),
        Some(_) => Err(malformed("service team")),
    }
}

fn service_team_of(row: &Value) -> Result<ServiceTeam, SupportError> {
    let id = req_text(row, "id", "service team")?;
    if id.is_empty() {
        return Err(malformed("service team"));
    }
    Ok(ServiceTeam {
        id,
        name: req_text(row, "name", "service team")?,
        active: team_active_of(row)?,
        version: req_num(row, "version", "service team")?,
        members: team_handlers_of(row)?,
        coverage: team_coverage_rows_of(row)?,
    })
}

fn service_team_summary_of(row: &Value) -> Result<ServiceTeamSummary, SupportError> {
    let id = req_text(row, "id", "service team")?;
    if id.is_empty() {
        return Err(malformed("service team"));
    }
    Ok(ServiceTeamSummary {
        id,
        name: req_text(row, "name", "service team")?,
        active: team_active_of(row)?,
        version: req_num(row, "version", "service team")?,
    })
}

fn service_team_revision_of(row: &Value) -> Result<ServiceTeamRevision, SupportError> {
    let version = req_num(row, "version", "service team revision")?;
    if !version_ok(version) {
        return Err(malformed("service team revision"));
    }
    let actor_id = req_text(row, "actor_id", "service team revision")?;
    if actor_id.is_empty() {
        return Err(malformed("service team revision"));
    }
    let created_at = req_num(row, "created_at", "service team revision")?;
    let raw = opt_text(row, "configuration_json", "service team revision")?;
    let (members, coverage) = if raw.trim().is_empty() {
        (0, 0)
    } else {
        let parsed: Value = serde_json::from_str(&raw)
            .map_err(|_| malformed("service team revision"))?;
        if !parsed.is_object() {
            return Err(malformed("service team revision"));
        }
        let count = |key: &str| -> Result<i64, SupportError> {
            match parsed.get(key) {
                None | Some(Value::Null) => Ok(0),
                Some(Value::Array(rows)) => Ok(rows.len() as i64),
                Some(_) => Err(malformed("service team revision")),
            }
        };
        (count("members")?, count("coverage")?)
    };
    Ok(ServiceTeamRevision {
        version,
        actor_id,
        created_at,
        members,
        coverage,
    })
}

fn service_team_revisions_of(
    data: &Value,
    want_id: &str,
) -> Result<Option<Vec<ServiceTeamRevision>>, SupportError> {
    let rows = data
        .get("teams")
        .and_then(Value::as_array)
        .ok_or_else(|| SupportError::Unavailable("missing teams in Support response".into()))?;
    let mut found = None;
    for row in rows {
        let id = req_text(row, "id", "service team revision")?;
        if id == want_id {
            found = Some(row);
            break;
        }
    }
    let Some(row) = found else {
        return Ok(None);
    };
    let mut revisions = Vec::new();
    match row.get("history") {
        None | Some(Value::Null) => {}
        Some(Value::Array(rows)) => {
            for item in rows {
                revisions.push(service_team_revision_of(item)?);
            }
        }
        Some(_) => return Err(malformed("service team revision")),
    }
    Ok(Some(revisions))
}

fn service_team_options_of(data: &Value) -> Result<ServiceTeamOptions, SupportError> {
    let mut categories = Vec::new();
    match data.get("categories") {
        None | Some(Value::Null) => {}
        Some(Value::Array(rows)) => {
            for row in rows {
                let pair = row
                    .as_array()
                    .filter(|pair| pair.len() == 2)
                    .ok_or_else(|| malformed("service team category"))?;
                let id = pair
                    .first()
                    .and_then(Value::as_str)
                    .ok_or_else(|| malformed("service team category"))?;
                let label = pair
                    .get(1)
                    .and_then(Value::as_str)
                    .ok_or_else(|| malformed("service team category"))?;
                if id.is_empty() {
                    return Err(malformed("service team category"));
                }
                categories.push(ServiceTeamCategoryChoice {
                    id: id.to_owned(),
                    label: label.to_owned(),
                });
            }
        }
        Some(_) => return Err(malformed("service team options")),
    }
    let mut nodes = Vec::new();
    match data.get("nodes") {
        None | Some(Value::Null) => {}
        Some(Value::Array(rows)) => {
            for row in rows {
                let id = req_text(row, "id", "service team node")?;
                if id.is_empty() {
                    return Err(malformed("service team node"));
                }
                nodes.push(ServiceTeamNodeChoice {
                    id,
                    kind: req_text(row, "kind", "service team node")?,
                    display_name: req_text(row, "display_name", "service team node")?,
                    branch_id: opt_text(row, "branch_id", "service team node")?,
                });
            }
        }
        Some(_) => return Err(malformed("service team options")),
    }
    let mut members = Vec::new();
    match data.get("members") {
        None | Some(Value::Null) => {}
        Some(Value::Array(rows)) => {
            for row in rows {
                let id = req_text(row, "id", "service team member choice")?;
                if id.is_empty() {
                    return Err(malformed("service team member choice"));
                }
                members.push(ServiceTeamMemberChoice {
                    id,
                    name: req_text(row, "name", "service team member choice")?,
                });
            }
        }
        Some(_) => return Err(malformed("service team options")),
    }
    let mut teams = Vec::new();
    match data.get("teams") {
        None | Some(Value::Null) => {}
        Some(Value::Array(rows)) => {
            for row in rows {
                teams.push(service_team_of(row)?);
            }
        }
        Some(_) => return Err(malformed("service team options")),
    }
    Ok(ServiceTeamOptions {
        owner: bool_of(data, "owner", "service team options")?,
        categories,
        nodes,
        members,
        teams,
    })
}

fn service_team_list_of(data: &Value) -> Result<Vec<ServiceTeamSummary>, SupportError> {
    let rows = data
        .get("teams")
        .and_then(Value::as_array)
        .ok_or_else(|| SupportError::Unavailable("missing teams in Support response".into()))?;
    let mut teams = Vec::with_capacity(rows.len());
    for row in rows {
        teams.push(service_team_summary_of(row)?);
    }
    Ok(teams)
}

fn service_team_preview_of(
    data: &Value,
    want_previous: i64,
    want_new: i64,
) -> Result<ServiceTeamPreview, SupportError> {
    let mut warnings = Vec::new();
    match data.get("warnings") {
        None | Some(Value::Null) => {}
        Some(Value::Array(rows)) => {
            for row in rows {
                warnings.push(
                    row.as_str()
                        .ok_or_else(|| malformed("service team preview"))?
                        .to_owned(),
                );
            }
        }
        Some(_) => return Err(malformed("service team preview")),
    }
    let preview = ServiceTeamPreview {
        previous_version: req_num(data, "previousVersion", "service team preview")?,
        new_version: req_num(data, "newVersion", "service team preview")?,
        warnings,
        effect: req_text(data, "effect", "service team preview")?,
    };
    if preview.previous_version != want_previous || preview.new_version != want_new {
        return Err(malformed("service team preview"));
    }
    Ok(preview)
}

fn validate_service_team(input: &ServiceTeamInput) -> Result<(), SupportError> {
    if !bounded(&input.name, 2, 160) {
        return Err(invalid("Use a team name of at least 2 characters."));
    }
    if !version_ok(input.expected_version) {
        return Err(invalid("Reload the team before saving."));
    }
    if input.members.len() > 100 {
        return Err(invalid("Choose at most 100 team members."));
    }
    let mut seen_members: Vec<&str> = Vec::new();
    for member in &input.members {
        if !bounded(&member.user_id, 1, 160) {
            return Err(invalid("Choose each team member once."));
        }
        if !matches!(member.responsibility.as_str(), "lead" | "member") {
            return Err(invalid("Choose a lead or member responsibility."));
        }
        if seen_members.contains(&member.user_id.as_str()) {
            return Err(invalid("Choose each team member once."));
        }
        seen_members.push(member.user_id.as_str());
    }
    if !(1..=50).contains(&input.coverage.len()) {
        return Err(invalid("Choose at least one coverage location."));
    }
    let mut seen_coverage: Vec<(&str, &str, &str)> = Vec::new();
    for coverage in &input.coverage {
        if !bounded(&coverage.category, 1, 64)
            || !matches!(
                coverage.scope_kind.as_str(),
                "holding" | "branch" | "department"
            )
            || !bounded(&coverage.scope_node_id, 1, 160)
        {
            return Err(invalid("Choose a current location for this coverage."));
        }
        let key = (
            coverage.category.as_str(),
            coverage.scope_kind.as_str(),
            coverage.scope_node_id.as_str(),
        );
        if seen_coverage.contains(&key) {
            return Err(invalid("Choose each coverage once."));
        }
        seen_coverage.push(key);
    }
    if input.active && !input.members.iter().any(|member| member.responsibility == "lead") {
        return Err(invalid("Choose a lead before activating this team."));
    }
    Ok(())
}

fn service_team_body(input: &ServiceTeamInput) -> Result<String, SupportError> {
    validate_service_team(input)?;
    Ok(serde_json::json!({
        "name": input.name.trim(),
        "active": input.active,
        "expectedVersion": input.expected_version,
        "members": input.members.iter().map(|member| serde_json::json!({
            "userId": member.user_id.trim(),
            "responsibility": member.responsibility,
        })).collect::<Vec<_>>(),
        "coverage": input.coverage.iter().map(|coverage| serde_json::json!({
            "category": coverage.category.trim(),
            "scopeKind": coverage.scope_kind,
            "scopeNodeId": coverage.scope_node_id.trim(),
        })).collect::<Vec<_>>(),
    })
    .to_string())
}

impl<T: Transport + Send + Sync> SupportPort for HttpSupportPort<T> {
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
        ContextIdentity::stamp_with_selector(&base, &self.send_headers())
    }

    fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
        Box::pin(async move {
            let reply = self.get("")?;
            let data = data_of(&reply.body)?;
            let rows = items_of(&data)?;
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                items.push(ticket_of(row)?);
            }
            Ok(TicketPage { items })
        })
    }

    fn get_ticket<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Ticket>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SupportError::Invalid("ticket id is required".into()));
            }
            let suffix = by_id(id);
            let Some(reply) = self.get_opt(&suffix, &["SUPPORT_TICKET_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let mut ticket = ticket_of(row_of(&data, "ticket")?)?;
            if ticket.id != id {
                return Err(malformed("ticket"));
            }
            ticket.managed = data
                .get("managedInFieldService")
                .and_then(Value::as_bool)
                .ok_or_else(|| malformed("ticket"))?;
            Ok(Some(ticket))
        })
    }

    fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
        Box::pin(async move {
            let reply = self.get("/incidents")?;
            let data = data_of(&reply.body)?;
            let rows = items_of(&data)?;
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                items.push(incident_of(row)?);
            }
            Ok(IncidentPage { items })
        })
    }

    fn get_incident<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Incident>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SupportError::Invalid("incident id is required".into()));
            }
            let suffix = format!("/incidents{}", by_id(id));
            let Some(reply) = self.get_opt(&suffix, &["SUPPORT_INCIDENT_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let incident = incident_of(row_of(&data, "incident")?)?;
            if incident.id != id {
                return Err(malformed("incident"));
            }
            Ok(Some(incident))
        })
    }

    fn ticket_workspace<'a>(&'a self) -> Fut<'a, TicketWorkspace> {
        Box::pin(async move {
            let reply = self.get("")?;
            let data = data_of(&reply.body)?;
            workspace_of(&data)
        })
    }

    fn get_ticket_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TicketDetail>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SupportError::Invalid("ticket id is required".into()));
            }
            let suffix = by_id(id);
            let Some(reply) = self.get_opt(&suffix, &["SUPPORT_TICKET_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(detail_of(&data, id)?))
        })
    }

    fn ticket_history<'a>(&'a self, id: &'a str) -> Fut<'a, Vec<TicketEvent>> {
        Box::pin(async move {
            history_id(id, "ticket")?;
            let suffix = format!("/tickets/{}/events", escape(id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            ticket_events_of(&data, id)
        })
    }

    fn ticket_context<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TicketContext>> {
        Box::pin(async move {
            history_id(id, "ticket")?;
            let suffix = by_id(id);
            let Some(reply) = self.get_opt(&suffix, &["SUPPORT_TICKET_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(ticket_context_of(&data, id)?))
        })
    }

    fn ticket_source_link<'a>(&'a self, id: &'a str) -> Fut<'a, Option<SourceLink>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SupportError::Invalid("ticket id is required".into()));
            }
            let suffix = by_id(id);
            let Some(reply) = self.get_opt(&suffix, &["SUPPORT_TICKET_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let row = row_of(&data, "ticket")?;
            if req_text(row, "id", "ticket")? != id {
                return Err(malformed("ticket"));
            }
            source_link_of(row)
        })
    }

    fn get_field_support<'a>(&'a self, id: &'a str) -> Fut<'a, Option<FieldSupportRead>> {
        Box::pin(async move {
            history_id(id, "ticket")?;
            let url = self.field_url(&format!("/support/{}", escape(id)));
            let company = self
                .context
                .as_ref()
                .map(|context| context.company().to_owned());
            let Some(reply) = self.get_opt_at(&url, &["SUPPORT_TICKET_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(field_support_of(&data, id, company.as_deref())?))
        })
    }

    fn list_order_recipients<'a>(&'a self, order_id: &'a str) -> Fut<'a, Vec<Recipient>> {
        Box::pin(async move {
            if order_id.is_empty() {
                return Err(SupportError::Invalid("order id is required".into()));
            }
            let suffix = format!("?order_id={}", escape(order_id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let rows = data
                .as_array()
                .ok_or_else(|| SupportError::Unavailable("missing recipients in Support response".into()))?;
            let mut recipients = Vec::with_capacity(rows.len());
            for row in rows {
                recipients.push(recipient_of(row)?);
            }
            Ok(recipients)
        })
    }

    fn create_ticket<'a>(&'a self, input: &'a CreateTicket) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            let body = create_body(input)?;
            let tag = match input {
                CreateTicket::General { .. } => "ticket",
                CreateTicket::Order { .. } => "order",
                CreateTicket::Source { .. } => "source",
            };
            let key = mint_create_key(tag).ok_or_else(entropy_unavailable)?;
            let reply = self.post("", &body, &key)?;
            let data = data_of(&reply.body)?;
            result_bound(&data, None, 1)
        })
    }

    fn create_ticket_with_key<'a>(
        &'a self,
        input: &'a CreateTicket,
        key: &'a str,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            let body = create_body(input)?;
            let reply = self.post("", &body, key)?;
            let data = data_of(&reply.body)?;
            result_bound(&data, Some(&format!("ticket-{key}")), 1)
        })
    }

    fn change_ticket<'a>(
        &'a self,
        id: &'a str,
        change: &'a TicketChangeInput,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SupportError::Invalid("ticket id is required".into()));
            }
            let body = change_body(id, change)?;
            let want = change
                .expected_version()
                .checked_add(1)
                .ok_or_else(|| malformed("ticket result"))?;
            let key = command_key("support", &[&body]);
            let reply = self.post("", &body, &key)?;
            let data = data_of(&reply.body)?;
            let result = result_bound(&data, Some(id), want)?;
            if matches!(change, TicketChangeInput::Resolve { .. }) && result.status != "resolved" {
                return Err(malformed("ticket result"));
            }
            if matches!(change, TicketChangeInput::Reopen { .. }) && result.status != "in_progress" {
                return Err(malformed("ticket result"));
            }
            if matches!(change, TicketChangeInput::Triage { .. }) && result.status != "open" {
                return Err(malformed("ticket result"));
            }
            if matches!(change, TicketChangeInput::Reassign { .. })
                && !matches!(
                    result.status.as_str(),
                    "triage" | "open" | "in_progress" | "waiting_customer" | "resolved"
                )
            {
                return Err(malformed("ticket result"));
            }
            Ok(result)
        })
    }

    fn incident_workspace<'a>(&'a self) -> Fut<'a, IncidentWorkspace> {
        Box::pin(async move {
            let reply = self.get("/incidents")?;
            let data = data_of(&reply.body)?;
            incident_workspace_of(&data)
        })
    }

    fn get_incident_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<IncidentDetail>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SupportError::Invalid("incident id is required".into()));
            }
            let suffix = format!("/incidents{}", by_id(id));
            let Some(reply) = self.get_opt(&suffix, &["SUPPORT_INCIDENT_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(incident_detail_of(&data, id)?))
        })
    }

    fn incident_history<'a>(&'a self, id: &'a str) -> Fut<'a, Vec<IncidentEvent>> {
        Box::pin(async move {
            history_id(id, "incident")?;
            let suffix = format!("/incidents/{}/events", escape(id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            incident_events_of(&data, id)
        })
    }

    fn create_incident<'a>(&'a self, input: &'a CreateIncident) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            let body = create_incident_body(input)?;
            let key = mint_create_key("incident").ok_or_else(entropy_unavailable)?;
            let reply = self.post("/incidents", &body, &key)?;
            let data = data_of(&reply.body)?;
            result_bound(&data, None, 1)
        })
    }

    fn create_incident_with_key<'a>(
        &'a self,
        input: &'a CreateIncident,
        key: &'a str,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            let body = create_incident_body(input)?;
            let reply = self.post("/incidents", &body, key)?;
            let data = data_of(&reply.body)?;
            result_bound(&data, Some(&format!("incident-{key}")), 1)
        })
    }

    fn change_incident<'a>(
        &'a self,
        id: &'a str,
        change: &'a IncidentChangeInput,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SupportError::Invalid("incident id is required".into()));
            }
            let body = incident_change_body(id, change)?;
            let want = change
                .expected_version()
                .checked_add(1)
                .ok_or_else(|| malformed("incident result"))?;
            let key = command_key("support", &[&body]);
            let reply = self.post("/incidents", &body, &key)?;
            let data = data_of(&reply.body)?;
            result_bound(&data, Some(id), want)
        })
    }
    fn session_workspace<'a>(&'a self) -> Fut<'a, SessionWorkspace> {
        Box::pin(async move {
            let reply = self.get("/sessions")?;
            let data = data_of(&reply.body)?;
            session_workspace_of(&data)
        })
    }

    fn get_session_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<SessionDetail>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SupportError::Invalid("session id is required".into()));
            }
            let suffix = format!("/sessions{}", by_id(id));
            let Some(reply) = self.get_opt(&suffix, &["SUPPORT_SESSION_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(session_detail_of(&data, id)?))
        })
    }

    fn get_session_review<'a>(&'a self, id: &'a str) -> Fut<'a, Option<SessionReview>> {
        Box::pin(async move {
            history_id(id, "session")?;
            let suffix = format!("/sessions{}", by_id(id));
            let Some(reply) = self.get_opt(&suffix, &["SUPPORT_SESSION_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(session_review_of(&data, id)?))
        })
    }

    fn get_session_context<'a>(&'a self, id: &'a str) -> Fut<'a, Option<SessionContext>> {
        Box::pin(async move {
            history_id(id, "session")?;
            let suffix = format!("/sessions{}", by_id(id));
            let Some(reply) = self.get_opt(&suffix, &["SUPPORT_SESSION_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            session_context_of(&data, id)
        })
    }

    fn create_session_with_key<'a>(
        &'a self,
        input: &'a CreateSession,
        key: &'a str,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            let body = create_session_body(input)?;
            let reply = self.post("/sessions", &body, key)?;
            let data = data_of(&reply.body)?;
            result_bound(&data, Some(&format!("support-session-{key}")), 1)
        })
    }

    fn change_session_with_key<'a>(
        &'a self,
        id: &'a str,
        change: &'a SessionChangeInput,
        key: &'a str,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SupportError::Invalid("session id is required".into()));
            }
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            let body = session_change_body(id, change)?;
            let want = change
                .expected_version()
                .checked_add(1)
                .ok_or_else(|| malformed("support session result"))?;
            let reply = self.post("/sessions", &body, key)?;
            let data = data_of(&reply.body)?;
            result_bound(&data, Some(id), want)
        })
    }

    fn attach_sla_with_key<'a>(
        &'a self,
        ticket_id: &'a str,
        input: &'a SlaAttach,
        key: &'a str,
    ) -> Fut<'a, SlaResult> {
        Box::pin(async move {
            if ticket_id.is_empty() {
                return Err(SupportError::Invalid("ticket id is required".into()));
            }
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            let body = sla_attach_body(ticket_id, input)?;
            let want = input
                .expected_version
                .checked_add(1)
                .ok_or_else(|| malformed("SLA result"))?;
            let reply = self.post("/sla", &body, key)?;
            let data = data_of(&reply.body)?;
            sla_result_bound(&data, ticket_id, want)
        })
    }

    fn sla_workspace<'a>(&'a self) -> Fut<'a, SlaWorkspace> {
        Box::pin(async move {
            let reply = self.get("/sla")?;
            let data = data_of(&reply.body)?;
            sla_workspace_of(&data)
        })
    }

    fn get_sla_policy<'a>(&'a self, id: &'a str) -> Fut<'a, Option<SlaPolicyDetail>> {
        Box::pin(async move {
            if !policy_id_ok(id) {
                return Err(SupportError::Invalid("policy id is required".into()));
            }
            let suffix = format!("/sla/policies/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix, &["SUPPORT_POLICY_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            Ok(Some(sla_policy_detail_of(&data, id)?))
        })
    }

    fn sla_policy_work<'a>(&'a self) -> Fut<'a, Vec<SlaPolicyWorkItem>> {
        Box::pin(async move {
            let reply = self.get("/sla/policies/work")?;
            let data = data_of(&reply.body)?;
            let rows = data.as_array().ok_or_else(|| {
                SupportError::Unavailable("missing SLA policy work in Support response".into())
            })?;
            let mut items = Vec::with_capacity(rows.len());
            for row in rows {
                items.push(sla_policy_work_item_of(row)?);
            }
            Ok(items)
        })
    }

    fn create_sla_policy_with_key<'a>(
        &'a self,
        input: &'a CreateSlaPolicy,
        key: &'a str,
    ) -> Fut<'a, SlaResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            let body = create_sla_policy_body(input)?;
            let reply = self.post("/sla", &body, key)?;
            let data = data_of(&reply.body)?;
            sla_result_bound(&data, &format!("support-policy-{key}"), 1)
        })
    }

    fn change_sla_policy_with_key<'a>(
        &'a self,
        id: &'a str,
        change: &'a SlaPolicyChangeInput,
        key: &'a str,
    ) -> Fut<'a, SlaResult> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SupportError::Invalid("policy id is required".into()));
            }
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            let body = sla_policy_change_body(id, change)?;
            let want = change
                .expected_version()
                .checked_add(1)
                .ok_or_else(|| malformed("SLA result"))?;
            let reply = self.post("/sla", &body, key)?;
            let data = data_of(&reply.body)?;
            sla_result_bound(&data, id, want)
        })
    }

    fn acknowledge_sla_with_key<'a>(
        &'a self,
        id: &'a str,
        input: &'a SlaAcknowledge,
        key: &'a str,
    ) -> Fut<'a, SlaResult> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(SupportError::Invalid("alert id is required".into()));
            }
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            let body = sla_acknowledge_body(id, input)?;
            let want = input
                .expected_version
                .checked_add(1)
                .ok_or_else(|| malformed("SLA result"))?;
            let reply = self.post("/sla", &body, key)?;
            let data = data_of(&reply.body)?;
            sla_result_bound(&data, id, want)
        })
    }

    fn evidence_workspace<'a>(&'a self, ticket_id: &'a str) -> Fut<'a, EvidenceWorkspace> {
        Box::pin(async move {
            if ticket_id.is_empty() {
                return Err(SupportError::Invalid("ticket id is required".into()));
            }
            let suffix = format!("/evidence{}", by_id(ticket_id));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            evidence_workspace_of(&data)
        })
    }

    fn bind_evidence_with_key<'a>(
        &'a self,
        ticket_id: &'a str,
        input: &'a BindEvidence,
        key: &'a str,
    ) -> Fut<'a, SlaResult> {
        Box::pin(async move {
            if ticket_id.is_empty() {
                return Err(SupportError::Invalid("ticket id is required".into()));
            }
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            let body = bind_evidence_body(ticket_id, input)?;
            let want = input
                .expected_version
                .checked_add(1)
                .ok_or_else(|| malformed("evidence result"))?;
            let reply = self.post("/evidence", &body, key)?;
            let data = data_of(&reply.body)?;
            sla_result_bound(&data, ticket_id, want)
        })
    }

    fn revoke_evidence_with_key<'a>(
        &'a self,
        ticket_id: &'a str,
        input: &'a RevokeEvidence,
        key: &'a str,
    ) -> Fut<'a, SlaResult> {
        Box::pin(async move {
            if ticket_id.is_empty() {
                return Err(SupportError::Invalid("ticket id is required".into()));
            }
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            let body = revoke_evidence_body(ticket_id, input)?;
            let want = input
                .expected_version
                .checked_add(1)
                .ok_or_else(|| malformed("evidence result"))?;
            let reply = self.post("/evidence", &body, key)?;
            let data = data_of(&reply.body)?;
            sla_result_bound(&data, ticket_id, want)
        })
    }

    fn portal_workspace<'a>(&'a self, ticket_id: Option<&'a str>) -> Fut<'a, PortalWorkspace> {
        Box::pin(async move {
            let suffix = match ticket_id {
                Some(id) if !id.trim().is_empty() => format!("?ticketId={}", escape(id.trim())),
                Some(_) => return Err(SupportError::Invalid("ticket id is required".into())),
                None => String::new(),
            };
            let reply = self.get(&format!("/ticket-portal{suffix}"))?;
            let data = data_of(&reply.body)?;
            let workspace = portal_workspace_of(&data)?;
            if let Some(want) = ticket_id.map(str::trim) {
                if workspace
                    .ticket
                    .as_ref()
                    .is_some_and(|ticket| ticket.id != want)
                {
                    return Err(malformed("portal ticket"));
                }
            }
            Ok(workspace)
        })
    }

    fn get_portal_binding<'a>(&'a self, id: &'a str) -> Fut<'a, Option<PortalWorkspace>> {
        Box::pin(async move {
            if id.trim().is_empty() {
                return Err(SupportError::Invalid("binding id is required".into()));
            }
            let suffix = format!("/ticket-portal/{}", escape(id.trim()));
            let Some(reply) = self.get_opt(&suffix, &["SUPPORT_PORTAL_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let workspace = portal_workspace_of(&data)?;
            if !workspace.bindings.iter().any(|binding| binding.id == id.trim()) {
                return Err(malformed("portal binding"));
            }
            Ok(Some(workspace))
        })
    }

    fn prepare_portal_with_key<'a>(
        &'a self,
        input: &'a CreatePortalBinding,
        key: &'a str,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            let body = portal_prepare_body(input)?;
            let reply = self.post("/ticket-portal", &body, key)?;
            let data = data_of(&reply.body)?;
            portal_result_bound(&data, Some(&format!("support-portal-{key}")), 1)
        })
    }

    fn decide_portal_with_key<'a>(
        &'a self,
        id: &'a str,
        input: &'a PortalDecisionInput,
        key: &'a str,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            if id.trim().is_empty() {
                return Err(SupportError::Invalid("binding id is required".into()));
            }
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            let body = portal_decision_body(input)?;
            let want = input
                .expected_version()
                .checked_add(1)
                .ok_or_else(|| malformed("portal result"))?;
            let suffix = format!("/ticket-portal/{}/decisions", escape(id.trim()));
            let reply = self.post(&suffix, &body, key)?;
            let data = data_of(&reply.body)?;
            portal_result_bound(&data, Some(id.trim()), want)
        })
    }

    fn respond_portal_with_key<'a>(
        &'a self,
        id: &'a str,
        input: &'a PortalRespond,
        key: &'a str,
    ) -> Fut<'a, TicketResult> {
        Box::pin(async move {
            if id.trim().is_empty() {
                return Err(SupportError::Invalid("binding id is required".into()));
            }
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            let body = portal_respond_body(input)?;
            let want = input
                .expected_response_version
                .checked_add(1)
                .ok_or_else(|| malformed("portal result"))?;
            let suffix = format!("/ticket-portal/{}/responses", escape(id.trim()));
            let reply = self.post(&suffix, &body, key)?;
            let data = data_of(&reply.body)?;
            let bound_to = data
                .get("bindingId")
                .and_then(Value::as_str)
                .ok_or_else(|| malformed("portal result"))?;
            if bound_to != id.trim() {
                return Err(malformed("portal result"));
            }
            let result = portal_result_bound(
                &data,
                Some(&format!("support-portal-response-{key}")),
                want,
            )?;
            if result.status != "published" {
                return Err(malformed("portal result"));
            }
            Ok(result)
        })
    }

    fn customer_portal_workspace<'a>(&'a self) -> Fut<'a, CustomerPortalWorkspace> {
        Box::pin(async move {
            let reply = self.get_customer_at(&self.customer_url("/tickets"))?;
            let data = data_of(&reply.body)?;
            customer_portal_of(&data)
        })
    }

    fn acknowledge_customer_portal_with_key<'a>(
        &'a self,
        binding_id: &'a str,
        input: &'a PortalAcknowledge,
        key: &'a str,
    ) -> Fut<'a, PortalAcknowledgementResult> {
        Box::pin(async move {
            let want = binding_id.trim();
            if want.is_empty() || want.chars().count() > 200 || want.chars().any(char::is_control) {
                return Err(SupportError::Invalid("binding id is required".into()));
            }
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            let body = portal_acknowledge_body(input)?;
            let url = self.customer_url(&format!(
                "/tickets/{}/acknowledgements",
                escape(want)
            ));
            let reply = self.post_customer_at(&url, &body, key)?;
            let data = data_of(&reply.body)?;
            portal_acknowledgement_of(&data, want, input, key)
        })
    }

    fn create_evidence_set_with_key<'a>(
        &'a self,
        ticket_id: &'a str,
        purpose: &'a EvidencePurpose,
        expected_version: i64,
        key: &'a str,
    ) -> Fut<'a, EvidenceSet> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            let body = create_evidence_set_body(ticket_id, purpose, expected_version)?;
            let url = self.staging_url("/attachment-sets");
            let reply = self.post_at(&url, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            evidence_set_of(&data, ticket_id, purpose, expected_version)
        })
    }
    fn reserve_evidence_file_with_key<'a>(
        &'a self,
        set_id: &'a str,
        filename: &'a str,
        media_type: &'a str,
        bytes_len: i64,
        key: &'a str,
    ) -> Fut<'a, EvidenceReservation> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            validate_reserve_evidence_file(set_id, filename, media_type, bytes_len)?;
            let body = reserve_evidence_file_body(filename, media_type, bytes_len)?;
            let url = self.staging_url(&format!(
                "/attachment-sets/{}/files",
                escape(set_id.trim())
            ));
            let reply = self.post_at(&url, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            evidence_reservation_of(&data)
        })
    }
    fn upload_evidence_file<'a>(
        &'a self,
        set_id: &'a str,
        reservation: &'a EvidenceReservation,
        media_type: &'a str,
        bytes: &'a [u8],
    ) -> Fut<'a, EvidenceCompletion> {
        Box::pin(async move {
            if !stage_id_ok(set_id)
                || !stage_id_ok(&reservation.upload_intent_id)
                || !stage_id_ok(&reservation.attachment_link_id)
            {
                return Err(invalid("evidence file is required"));
            }
            if !evidence_media_ok(media_type) {
                return Err(invalid("Choose a supported evidence file."));
            }
            if bytes.is_empty() || bytes.len() as i64 > EVIDENCE_MAX_BYTES {
                return Err(invalid(
                    "Select an evidence file between 1 byte and 10 MB.",
                ));
            }
            let url = self.staging_url(&format!(
                "/uploads/{}/content",
                escape(reservation.upload_intent_id.trim())
            ));
            let reply = self.put_bytes_at(&url, media_type.trim(), bytes)?;
            let data = data_of(&reply.body)?;
            evidence_completion_of(&data, reservation, set_id)
        })
    }
    fn scan_evidence_upload_with_key<'a>(
        &'a self,
        upload_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, EvidenceScan> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            if !stage_id_ok(upload_id) {
                return Err(invalid("evidence file is required"));
            }
            let url = self.staging_url(&format!(
                "/uploads/{}/scan",
                escape(upload_id.trim())
            ));
            let reply = self.post_at(&url, "", Some(key))?;
            let data = data_of(&reply.body)?;
            evidence_scan_of(&data)
        })
    }
    fn evidence_upload_available(&self) -> bool {
        self.upload_transport.is_some()
    }

    fn evidence_download_url(&self, item: &EvidenceItem) -> Option<String> {
        if item.revoked_at.is_some() || self.slug.trim().is_empty() || !stage_id_ok(&item.id) {
            return None;
        }
        Some(format!(
            "{}/api/v1/holdings/{}/attachments/{}/content?variant=original",
            self.base,
            escape(&self.slug),
            escape(item.id.trim())
        ))
    }
    fn service_team_options<'a>(&'a self) -> Fut<'a, ServiceTeamOptions> {
        Box::pin(async move {
            let reply = self.get_at(&self.teams_url(""))?;
            let data = data_of(&reply.body)?;
            service_team_options_of(&data)
        })
    }

    fn list_service_teams<'a>(&'a self) -> Fut<'a, Vec<ServiceTeamSummary>> {
        Box::pin(async move {
            let reply = self.get_at(&self.teams_url("/list"))?;
            let data = data_of(&reply.body)?;
            service_team_list_of(&data)
        })
    }

    fn preview_service_team<'a>(
        &'a self,
        id: Option<&'a str>,
        input: &'a ServiceTeamInput,
    ) -> Fut<'a, ServiceTeamPreview> {
        Box::pin(async move {
            let suffix = match id {
                Some(value) if !value.trim().is_empty() => {
                    format!("/{}/preview", escape(value.trim()))
                }
                Some(_) => return Err(SupportError::Invalid("team id is required".into())),
                None => "/preview".to_owned(),
            };
            let body = service_team_body(input)?;
            let (want_previous, want_new) = match id {
                Some(_) => (
                    input.expected_version,
                    input
                        .expected_version
                        .checked_add(1)
                        .ok_or_else(|| malformed("service team preview"))?,
                ),
                None => (0, 1),
            };
            let reply = self.post_at(&self.teams_url(&suffix), &body, None)?;
            let data = data_of(&reply.body)?;
            service_team_preview_of(&data, want_previous, want_new)
        })
    }

    fn save_service_team_with_key<'a>(
        &'a self,
        id: Option<&'a str>,
        input: &'a ServiceTeamInput,
        key: &'a str,
    ) -> Fut<'a, SlaResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            let body = service_team_body(input)?;
            let (suffix, want_id, want_version) = match id {
                Some(value) if !value.trim().is_empty() => {
                    let want = input
                        .expected_version
                        .checked_add(1)
                        .ok_or_else(|| malformed("service team result"))?;
                    (
                        format!("/{}", escape(value.trim())),
                        value.trim().to_owned(),
                        want,
                    )
                }
                Some(_) => return Err(SupportError::Invalid("team id is required".into())),
                None => (String::new(), format!("team-{key}"), 1),
            };
            let reply = self.post_at(&self.teams_url(&suffix), &body, Some(key))?;
            let data = data_of(&reply.body)?;
            sla_result_bound(&data, &want_id, want_version)
        })
    }

    fn service_team_revisions<'a>(
        &'a self,
        team_id: &'a str,
    ) -> Fut<'a, Option<Vec<ServiceTeamRevision>>> {
        Box::pin(async move {
            let want = team_id.trim();
            if want.is_empty() || want.chars().count() > 200 || want.chars().any(char::is_control) {
                return Err(SupportError::Invalid("team id is required".into()));
            }
            let reply = self.get_at(&self.teams_url(""))?;
            let data = data_of(&reply.body)?;
            service_team_revisions_of(&data, want)
        })
    }

    fn desk_request_options<'a>(&'a self) -> Fut<'a, DeskRequestOptions> {
        Box::pin(async move {
            let reply = self.get_at(&self.intake_url())?;
            let data = data_of(&reply.body)?;
            desk_request_options_of(&data)
        })
    }

    fn get_desk_request_parent<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<DeskRequestParent>> {
        Box::pin(async move {
            history_id(id, "desk request")?;
            let url = self.requests_url(&format!("/{}", escape(id)));
            let Some(reply) = self.get_opt_at(&url, &["REQUEST_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            desk_request_parent_of(&data, id)
        })
    }

    fn create_desk_request_with_key<'a>(
        &'a self,
        input: &'a CreateDeskRequest,
        key: &'a str,
    ) -> Fut<'a, DeskRequestResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            let body = desk_request_body(input)?;
            let url = self.requests_url("");
            let reply = self.post_at(&url, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            desk_request_result_of(&data)
        })
    }

    fn get_desk_request_detail<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<DeskRequestDetail>> {
        Box::pin(async move {
            history_id(id, "desk request")?;
            let url = self.requests_url(&format!("/{}", escape(id)));
            let Some(reply) = self.get_opt_at(&url, &["REQUEST_NOT_FOUND"])? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            desk_request_detail_of(&data, id)
        })
    }

    fn act_desk_request_with_key<'a>(
        &'a self,
        id: &'a str,
        action: &'a str,
        expected_version: i64,
        note: &'a str,
        assignee_user_id: &'a str,
        purchase_order_id: &'a str,
        key: &'a str,
    ) -> Fut<'a, DeskRequestResult> {
        Box::pin(async move {
            if !valid_command_key(key) {
                return Err(invalid("Use a valid Idempotency-Key for this action."));
            }
            history_id(id, "desk request")?;
            let body = desk_request_action_body(
                action,
                expected_version,
                note,
                assignee_user_id,
                purchase_order_id,
            )?;
            let url = self.requests_url(&format!("/{}/actions", escape(id)));
            let reply = self.post_at(&url, &body, Some(key))?;
            let data = data_of(&reply.body)?;
            let done = desk_request_result_of(&data)?;
            let action = action.trim();
            if done.id != id
                || (action == "assign"
                    && expected_version.checked_add(1) != Some(done.version))
                || (action == "resolve"
                    && (expected_version.checked_add(1) != Some(done.version)
                        || !matches!(done.state.as_str(), "resolved" | "fulfilled")))
                || (action == "reject"
                    && (expected_version.checked_add(1) != Some(done.version)
                        || done.state != "rejected"))
            {
                return Err(malformed("desk request result"));
            }
            Ok(done)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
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
    struct Rec {
        log: std::sync::Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
        reply: std::sync::Arc<Result<(u16, String), String>>,
    }

    impl Rec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: std::sync::Arc::new(Mutex::new(Vec::new())),
                reply: std::sync::Arc::new(Ok((status, body.to_owned()))),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for Rec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
            ));
            match self.reply.as_ref() {
                Ok((status, body)) => Ok(TransportResponse {
                    status: *status,
                    body: body.clone(),
                }),
                Err(message) => Err(message.clone()),
            }
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                format!("POST {body}"),
                url.to_owned(),
                headers.to_vec(),
            ));
            match self.reply.as_ref() {
                Ok((status, body)) => Ok(TransportResponse {
                    status: *status,
                    body: body.clone(),
                }),
                Err(message) => Err(message.clone()),
            }
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.post(url, headers, body)
        }
    }

    struct BytesRec {
        log: std::sync::Arc<Mutex<Vec<(String, Vec<(String, String)>, Vec<u8>)>>>,
        reply: TransportResponse,
    }

    impl BytesTransport for BytesRec {
        fn put_bytes(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &[u8],
        ) -> Result<TransportResponse, String> {
            self.log
                .lock()
                .expect("log lock")
                .push((url.to_owned(), headers.to_vec(), body.to_vec()));
            Ok(TransportResponse {
                status: self.reply.status,
                body: self.reply.body.clone(),
            })
        }
    }

    fn ctx() -> Context {
        Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
    }

    fn http(transport: Rec) -> HttpSupportPort<Rec> {
        HttpSupportPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            transport,
        )
        .with_context(ctx())
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    const SET_BODY: &str = r#"{"data":{"id":"set-1","targetType":"support_ticket","targetId":"t1","componentKind":"action","componentRef":"support-evidence:internal_evidence","purposeKey":"internal_evidence","expectedTargetVersion":4,"policyVersion":1,"classification":"restricted","requiredCount":1,"maxFiles":5,"state":"draft","createdAt":10,"updatedAt":10,"links":[]}}"#;

    #[test]
    fn http_create_evidence_set_request_and_result() {
        let rec = Rec::new(201, SET_BODY);
        let port = http(rec.clone());
        let set = run(port.create_evidence_set_with_key(
            "t1",
            &EvidencePurpose::Internal,
            4,
            "support-evidence-create-001",
        ))
        .expect("create set");
        assert_eq!(set.id, "set-1");
        assert_eq!(set.purpose_key, "internal_evidence");
        assert_eq!(set.expected_target_version, 4);
        assert!(set.links.is_empty());
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.contains(r#""targetType":"support_ticket""#), "{}", calls[0].0);
        assert!(calls[0].0.contains(r#""targetId":"t1""#), "{}", calls[0].0);
        assert!(calls[0].0.contains(r#""componentKind":"action""#), "{}", calls[0].0);
        assert!(
            calls[0].0.contains(r#""componentRef":"support-evidence:internal_evidence""#),
            "{}",
            calls[0].0
        );
        assert!(calls[0].0.contains(r#""purposeKey":"internal_evidence""#), "{}", calls[0].0);
        assert!(calls[0].0.contains(r#""expectedTargetVersion":4"#), "{}", calls[0].0);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/support-attachments/attachment-sets"
        );
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("support-evidence-create-001")
        );
        assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    }

    #[test]
    fn http_context_user_stamp_reaches_tickets_and_incidents_once() {
        let rec = Rec::new(200, r#"{"data":{"items":[]}}"#);
        let port = HttpSupportPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ],
            rec.clone(),
        )
        .with_context(ctx())
        .with_context_user("u-1");
        run(port.list_tickets()).expect("ticket list");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0]
                .2
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                .count(),
            1
        );
        assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("u-1"));
        assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
        let rec = Rec::new(200, r#"{"data":{"items":[]}}"#);
        let port = HttpSupportPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            rec.clone(),
        )
        .with_context(ctx())
        .with_context_user("u-1");
        run(port.list_incidents()).expect("incident list");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("u-1"));
        let rec = Rec::new(200, r#"{"data":{"items":[]}}"#);
        let port = HttpSupportPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
            rec.clone(),
        )
        .with_context(ctx())
        .with_context_user("");
        run(port.list_tickets()).expect("ticket list without current user");
        let calls = rec.calls();
        assert_eq!(header(&calls[0].2, "x-erpx-context-user"), None);
    }

    #[test]
    fn http_context_user_rejected_second_stamp_clears_prior_actor() {
        for rejected in ["".to_owned(), "u\u{7f}1".to_owned(), "x".repeat(257)] {
            let rec = Rec::new(200, r#"{"data":{"items":[]}}"#);
            let port = HttpSupportPort::new(
                "http://127.0.0.1:4100",
                "acme",
                vec![
                    ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
                    ("authorization".to_owned(), "Bearer current".to_owned()),
                ],
                rec.clone(),
            )
            .with_context(ctx())
            .with_context_user("u-1")
            .with_context_user(rejected);
            run(port.list_tickets()).expect("ticket list after rejected stamp");
            let calls = rec.calls();
            assert_eq!(calls.len(), 1);
            assert_eq!(header(&calls[0].2, "x-erpx-context-user"), None);
            assert_eq!(
                calls[0]
                    .2
                    .iter()
                    .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                    .count(),
                0
            );
            assert_eq!(header(&calls[0].2, "authorization"), Some("Bearer current"));
        }
        let rec = Rec::new(200, r#"{"data":{"items":[]}}"#);
        let port = HttpSupportPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
            rec.clone(),
        )
        .with_context_user("u-1")
        .with_context(ctx());
        run(port.list_tickets()).expect("ticket list with preserved actor");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0]
                .2
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                .count(),
            1
        );
        assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("u-1"));
        assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    }

    #[test]
    fn scope_stamp_tracks_actor_company_assignment_branch_and_revisions() {
        fn ctx(
            company: &str,
            assignment: &str,
            revision: u64,
            version: u64,
            branch: Option<&str>,
            department: Option<&str>,
        ) -> Context {
            Context::new(
                company.to_owned(),
                assignment.to_owned(),
                revision,
                version,
                branch.map(str::to_owned),
                department.map(str::to_owned),
            )
            .expect("context")
        }
        fn build(
            slug: &str,
            context: Option<Context>,
            user: Option<&str>,
        ) -> HttpSupportPort<Rec> {
            let rec = Rec::new(200, r#"{"data":{"items":[]}}"#);
            let mut port = HttpSupportPort::new("http://127.0.0.1:4100", slug, vec![], rec);
            if let Some(context) = context {
                port = port.with_context(context);
            }
            if let Some(user) = user {
                port = port.with_context_user(user);
            }
            port
        }
        let base = build(
            "acme",
            Some(ctx("co1", "asg1", 7, 3, Some("bkk"), None)),
            Some("u-1"),
        );
        let same = build(
            "acme",
            Some(ctx("co1", "asg1", 7, 3, Some("bkk"), None)),
            Some("u-1"),
        );
        assert_eq!(base.scope_stamp(), same.scope_stamp());
        assert_ne!(
            base.scope_stamp(),
            build(
                "other",
                Some(ctx("co1", "asg1", 7, 3, Some("bkk"), None)),
                Some("u-1"),
            )
            .scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build(
                "acme",
                Some(ctx("co2", "asg1", 7, 3, Some("bkk"), None)),
                Some("u-1"),
            )
            .scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build(
                "acme",
                Some(ctx("co1", "asg2", 7, 3, Some("bkk"), None)),
                Some("u-1"),
            )
            .scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build(
                "acme",
                Some(ctx("co1", "asg1", 8, 3, Some("bkk"), None)),
                Some("u-1"),
            )
            .scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build(
                "acme",
                Some(ctx("co1", "asg1", 7, 4, Some("bkk"), None)),
                Some("u-1"),
            )
            .scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build(
                "acme",
                Some(ctx("co1", "asg1", 7, 3, Some("other"), None)),
                Some("u-1"),
            )
            .scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build(
                "acme",
                Some(ctx("co1", "asg1", 7, 3, None, None)),
                Some("u-1"),
            )
            .scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build(
                "acme",
                Some(ctx("co1", "asg1", 7, 3, Some("bkk"), Some("ops"))),
                Some("u-1"),
            )
            .scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build(
                "acme",
                Some(ctx("co1", "asg1", 7, 3, Some("bkk"), None)),
                Some("u-2"),
            )
            .scope_stamp()
        );
        assert_ne!(
            base.scope_stamp(),
            build("acme", Some(ctx("co1", "asg1", 7, 3, Some("bkk"), None)), None)
                .scope_stamp()
        );
        assert_ne!(base.scope_stamp(), build("acme", None, Some("u-1")).scope_stamp());
        assert_ne!(base.scope_stamp(), build("acme", None, None).scope_stamp());
        assert_eq!(build("acme", None, None).scope_stamp(), "4:acme|0|");
        assert_ne!(
            build("acme", None, None).scope_stamp(),
            build("other", None, None).scope_stamp()
        );
    }

    #[test]
    fn scope_stamp_binds_effective_requested_company_selector() {
        fn build(headers: Vec<(String, String)>) -> HttpSupportPort<Rec> {
            HttpSupportPort::new(
                "http://127.0.0.1:4100",
                "acme",
                headers,
                Rec::new(200, r#"{"data":{"items":[]}}"#),
            )
        }
        fn selector(value: &str) -> Vec<(String, String)> {
            vec![("x-erpx-requested-company".to_owned(), value.to_owned())]
        }
        assert_eq!(build(vec![]).scope_stamp(), "4:acme|0|");
        for headers in [
            selector(""),
            selector("co-a"),
            selector("co-b"),
            selector("a|1|1:b;"),
            selector("0|"),
            vec![("X-ERPX-REQUESTED-COMPANY".to_owned(), "co-a".to_owned())],
            vec![
                ("x-erpx-requested-company".to_owned(), "co-a".to_owned()),
                ("x-erpx-requested-company".to_owned(), "co-b".to_owned()),
            ],
            vec![("authorization".to_owned(), "Bearer secret".to_owned())],
        ] {
            let port = build(headers);
            assert!(port
                .send_headers()
                .iter()
                .all(|(name, _)| !name.eq_ignore_ascii_case("x-erpx-requested-company")));
            assert_eq!(port.scope_stamp(), "4:acme|0|");
        }
        assert_eq!(
            build(selector("co-a")).scope_stamp(),
            build(selector("co-b")).scope_stamp()
        );
        let with_raw = build(selector("co-a")).with_context(ctx()).with_context_user("u-1");
        let without_raw = build(vec![]).with_context(ctx()).with_context_user("u-1");
        assert_eq!(with_raw.scope_stamp(), without_raw.scope_stamp());
        assert_ne!(
            with_raw.scope_stamp(),
            build(selector("co-a")).with_context(ctx()).with_context_user("u-2").scope_stamp()
        );
        assert_ne!(with_raw.scope_stamp(), build(vec![]).scope_stamp());
        let framed_slug = HttpSupportPort::new(
            "http://127.0.0.1:4100",
            "4:acme|0|",
            vec![],
            Rec::new(200, r#"{"data":{"items":[]}}"#),
        );
        assert_eq!(framed_slug.scope_stamp(), "9:4:acme|0||0|");
        assert_ne!(framed_slug.scope_stamp(), build(vec![]).scope_stamp());
        let colliding_slug = HttpSupportPort::new(
            "http://127.0.0.1:4100",
            "x|1|1:a;",
            vec![],
            Rec::new(200, r#"{"data":{"items":[]}}"#),
        );
        let colliding_selector = HttpSupportPort::new(
            "http://127.0.0.1:4100",
            "x",
            selector("a"),
            Rec::new(200, r#"{"data":{"items":[]}}"#),
        );
        assert_eq!(colliding_slug.scope_stamp(), "8:x|1|1:a;|0|");
        assert_eq!(colliding_selector.scope_stamp(), "1:x|0|");
        assert_ne!(
            colliding_slug.scope_stamp(),
            colliding_selector.scope_stamp()
        );
        let owned = |headers: &[(&str, &str)]| -> Vec<(String, String)> {
            headers
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect()
        };
        assert_eq!(
            ContextIdentity::stamp_with_selector("base", &owned(&[])),
            "4:base|0|"
        );
        assert_ne!(
            ContextIdentity::stamp_with_selector("base", &owned(&[])),
            ContextIdentity::stamp_with_selector(
                "base",
                &owned(&[("x-erpx-requested-company", "")]),
            )
        );
        assert_ne!(
            ContextIdentity::stamp_with_selector("x|1|1:a;", &owned(&[])),
            ContextIdentity::stamp_with_selector(
                "x",
                &owned(&[("x-erpx-requested-company", "a")]),
            )
        );
    }

    #[test]
    fn scope_stamp_guard_discards_pending_success_and_error_replies() {
        let old = HttpSupportPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Rec::new(
                500,
                r#"{"error":{"code":"INTERNAL","message":"co1-only ticket detail"}}"#,
            ),
        )
        .with_context(ctx())
        .with_context_user("u-1");
        let started = old.scope_stamp();
        let reply = run(old.list_tickets());
        assert!(matches!(&reply, Err(SupportError::Unavailable(message)) if message.contains("co1-only ticket detail")));
        let switched = HttpSupportPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Rec::new(200, r#"{"data":{"items":[]}}"#),
        )
        .with_context(ctx())
        .with_context_user("u-2");
        assert_ne!(started, switched.scope_stamp());
        assert!(started != switched.scope_stamp());
        let current = run(switched.list_tickets()).expect("current scope read");
        assert!(current.items.is_empty());
        let old_ok = HttpSupportPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![],
            Rec::new(200, r#"{"data":{"items":[]}}"#),
        )
        .with_context(ctx())
        .with_context_user("u-1");
        let started_ok = old_ok.scope_stamp();
        let page = run(old_ok.list_tickets()).expect("prior scope read");
        assert!(page.items.is_empty());
        assert_ne!(started_ok, switched.scope_stamp());
    }

    #[test]
    fn http_stale_authority_headers_never_reach_transport() {
        let stale: Vec<(String, String)> = [
            ("x-erpx-context-company", "stale-co"),
            ("x-erpx-context-assignment", "stale-asg"),
            ("x-erpx-context-revision", "99"),
            ("x-erpx-context-assignment-version", "99"),
            ("x-erpx-workspace-branch", "stale-branch"),
            ("x-erpx-workspace-department", "stale-dept"),
            ("x-erpx-context-module", "stale-module"),
            ("x-erpx-context-destination", "stale-dest"),
            ("x-erpx-context-proof", "stale-proof"),
            ("x-erpx-context-role", "stale-role"),
            ("x-erpx-context-roles", "stale-roles"),
            ("x-erpx-requested-company", "stale-req"),
            ("x-erpx-context-user", "stale-user"),
            ("X-ERPX-CONTEXT-COMPANY", "stale-co-2"),
            ("authorization", "Bearer current"),
            ("host", "acme.jesadakorn.com"),
            ("x-custom", "kept"),
        ]
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
        let identity = [
            "x-erpx-context-company",
            "x-erpx-context-assignment",
            "x-erpx-context-revision",
            "x-erpx-context-assignment-version",
            "x-erpx-workspace-branch",
            "x-erpx-workspace-department",
            "x-erpx-context-module",
            "x-erpx-context-destination",
            "x-erpx-context-proof",
            "x-erpx-context-role",
            "x-erpx-context-roles",
            "x-erpx-requested-company",
            "x-erpx-context-user",
        ];
        let count = |sent: &[(String, String)], name: &str| {
            sent.iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .count()
        };
        let rec = Rec::new(200, r#"{"data":{"items":[]}}"#);
        let port = HttpSupportPort::new(
            "http://127.0.0.1:4100",
            "acme",
            stale.clone(),
            rec.clone(),
        );
        run(port.list_tickets()).expect("ticket list scoped");
        let sent = rec.calls()[0].2.clone();
        for name in identity {
            assert_eq!(count(&sent, name), 0, "{name}");
        }
        assert_eq!(header(&sent, "authorization"), Some("Bearer current"));
        assert_eq!(header(&sent, "host"), Some("acme.jesadakorn.com"));
        assert_eq!(header(&sent, "x-custom"), Some("kept"));
        let rec = Rec::new(200, r#"{"data":{"items":[]}}"#);
        let port = HttpSupportPort::new(
            "http://127.0.0.1:4100",
            "acme",
            stale,
            rec.clone(),
        )
        .with_context(ctx())
        .with_context_user("u-1");
        run(port.list_tickets()).expect("ticket list stamped");
        let sent = rec.calls()[0].2.clone();
        assert_eq!(count(&sent, "x-erpx-context-company"), 1);
        assert_eq!(header(&sent, "x-erpx-context-company"), Some("co1"));
        assert_eq!(count(&sent, "x-erpx-workspace-branch"), 1);
        assert_eq!(header(&sent, "x-erpx-workspace-branch"), Some("bkk"));
        assert_eq!(count(&sent, "x-erpx-workspace-department"), 0);
        assert_eq!(count(&sent, "x-erpx-context-user"), 1);
        assert_eq!(header(&sent, "x-erpx-context-user"), Some("u-1"));
        for name in [
            "x-erpx-context-module",
            "x-erpx-context-destination",
            "x-erpx-context-proof",
            "x-erpx-context-role",
            "x-erpx-context-roles",
            "x-erpx-requested-company",
        ] {
            assert_eq!(count(&sent, name), 0, "{name}");
        }
        assert_eq!(header(&sent, "authorization"), Some("Bearer current"));
        assert_eq!(header(&sent, "host"), Some("acme.jesadakorn.com"));
        assert_eq!(header(&sent, "x-custom"), Some("kept"));
    }

    #[test]
    fn http_stale_context_record_never_reaches_transport() {
        let base = || {
            vec![
                ("x-erpx-context-record".to_owned(), "stale-1".to_owned()),
                ("X-ERPX-CONTEXT-RECORD".to_owned(), "stale-2".to_owned()),
                ("x-erpx-context-company".to_owned(), "stale-co".to_owned()),
                ("authorization".to_owned(), "Bearer current".to_owned()),
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                ("x-custom".to_owned(), "kept".to_owned()),
            ]
        };
        let count = |sent: &[(String, String)], name: &str| {
            sent.iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .count()
        };
        let rec = Rec::new(200, r#"{"data":{"items":[]}}"#);
        let port = HttpSupportPort::new("http://127.0.0.1:4100", "acme", base(), rec.clone())
            .with_context(ctx())
            .with_context_user("u-1");
        run(port.list_tickets()).expect("ticket list");
        let sent = rec.calls()[0].2.clone();
        assert_eq!(count(&sent, "x-erpx-context-record"), 0);
        assert_eq!(count(&sent, "x-erpx-context-company"), 1);
        assert_eq!(header(&sent, "x-erpx-context-company"), Some("co1"));
        assert_eq!(count(&sent, "x-erpx-context-user"), 1);
        assert_eq!(header(&sent, "x-erpx-context-user"), Some("u-1"));
        assert_eq!(header(&sent, "authorization"), Some("Bearer current"));
        let rec = Rec::new(
            201,
            r#"{"data":{"id":"ticket-support-record-post-001","status":"open","version":1}}"#,
        );
        let port = HttpSupportPort::new("http://127.0.0.1:4100", "acme", base(), rec.clone())
            .with_context(ctx())
            .with_context_user("u-1");
        run(port.create_ticket_with_key(
            &CreateTicket::General {
                title: "Printer down".to_owned(),
                issue: "Printer is down".to_owned(),
            },
            "support-record-post-001",
        ))
        .expect("create ticket");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.starts_with("POST {"), "{}", calls[0].0);
        assert_eq!(count(&calls[0].2, "x-erpx-context-record"), 0);
        assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
        assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("u-1"));
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("support-record-post-001")
        );
        assert_eq!(header(&calls[0].2, "authorization"), Some("Bearer current"));
        let rec = Rec::new(200, CUSTOMER_PORTAL_BODY);
        let port = HttpSupportPort::new("http://127.0.0.1:4100", "acme", base(), rec.clone())
            .with_context(ctx())
            .with_context_user("u-1");
        run(port.customer_portal_workspace()).expect("customer portal");
        let sent = rec.calls()[0].2.clone();
        assert_eq!(count(&sent, "x-erpx-context-record"), 0);
        assert_eq!(count(&sent, "x-erpx-context-company"), 0);
        assert_eq!(count(&sent, "x-erpx-context-user"), 0);
        assert_eq!(header(&sent, "authorization"), Some("Bearer current"));
        assert_eq!(header(&sent, "x-custom"), Some("kept"));
        let rec = Rec::new(200, ACK_BODY);
        let port = HttpSupportPort::new("http://127.0.0.1:4100", "acme", base(), rec.clone())
            .with_context(ctx())
            .with_context_user("u-1");
        run(port.acknowledge_customer_portal_with_key(
            "pb1",
            &ack_input(),
            "support-customer-ack-001",
        ))
        .expect("customer ack");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.starts_with("POST {"), "{}", calls[0].0);
        assert_eq!(count(&calls[0].2, "x-erpx-context-record"), 0);
        assert_eq!(count(&calls[0].2, "x-erpx-context-company"), 0);
        assert_eq!(count(&calls[0].2, "x-erpx-context-user"), 0);
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("support-customer-ack-001")
        );
        assert_eq!(header(&calls[0].2, "authorization"), Some("Bearer current"));
    }

    #[test]
    fn http_create_evidence_set_rejects_mismatched_reply() {
        let rec = Rec::new(
            201,
            r#"{"data":{"id":"set-1","targetType":"support_ticket","targetId":"t1","componentKind":"action","componentRef":"support-evidence:customer_shareable","purposeKey":"customer_shareable","expectedTargetVersion":4,"requiredCount":1,"maxFiles":5,"state":"draft","links":[]}}"#,
        );
        let port = http(rec);
        let err = run(port.create_evidence_set_with_key(
            "t1",
            &EvidencePurpose::Internal,
            4,
            "support-evidence-create-001",
        ))
        .expect_err("mismatched purpose must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    }

    #[test]
    fn http_ticket_mutations_reject_mismatched_success() {
        let change = TicketChangeInput::Start {
            expected_version: 2,
            reason: "Accepted and starting work".to_owned(),
        };
        for body in [
            r#"{"data":{"id":"t1","status":"in_progress","version":2}}"#,
            r#"{"data":{"id":"t9","status":"in_progress","version":3}}"#,
        ] {
            let port = http(Rec::new(200, body));
            let err = run(port.change_ticket("t1", &change))
                .expect_err("mismatched change success must fail");
            assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        }
        let port = http(Rec::new(
            200,
            r#"{"data":{"id":"t1","status":"in_progress","version":3}}"#,
        ));
        let done = run(port.change_ticket("t1", &change)).expect("bound change result");
        assert_eq!(done.id, "t1");
        assert_eq!(done.version, 3);
        let port = http(Rec::new(
            201,
            r#"{"data":{"id":"t1","status":"open","version":2}}"#,
        ));
        let input = CreateTicket::General {
            title: "Printer unavailable".to_owned(),
            issue: "Printer down in branch".to_owned(),
        };
        let err = run(port.create_ticket_with_key(&input, "support-ticket-create-001"))
            .expect_err("mismatched create success must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    }

    #[test]
    fn http_create_with_key_binds_ack_to_held_key_support_create_ack_key_bind_01() {
        let ticket = CreateTicket::General {
            title: "Printer unavailable".to_owned(),
            issue: "Printer down in branch".to_owned(),
        };
        let port = http(Rec::new(
            201,
            r#"{"data":{"id":"ticket-support-ticket-create-001","status":"open","version":1}}"#,
        ));
        let done = run(port.create_ticket_with_key(&ticket, "support-ticket-create-001"))
            .expect("bound ticket ack");
        assert_eq!(done.id, "ticket-support-ticket-create-001");
        let port = http(Rec::new(
            201,
            r#"{"data":{"id":"t1","status":"open","version":1}}"#,
        ));
        let err = run(port.create_ticket_with_key(&ticket, "support-ticket-create-001"))
            .expect_err("foreign ticket ack must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        let incident = CreateIncident {
            ticket_id: "t1".to_owned(),
            ticket_version: 2,
            title: "Branch outage".to_owned(),
            impact: "Branch offline during trading".to_owned(),
            severity: "high".to_owned(),
            owner_id: "u2".to_owned(),
            due_date: "2026-12-21".to_owned(),
        };
        let port = http(Rec::new(
            201,
            r#"{"data":{"id":"incident-support-incident-create-001","status":"investigating","version":1}}"#,
        ));
        let done = run(port.create_incident_with_key(&incident, "support-incident-create-001"))
            .expect("bound incident ack");
        assert_eq!(done.id, "incident-support-incident-create-001");
        let port = http(Rec::new(
            201,
            r#"{"data":{"id":"i1","status":"investigating","version":1}}"#,
        ));
        let err = run(port.create_incident_with_key(&incident, "support-incident-create-001"))
            .expect_err("foreign incident ack must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        let session = CreateSession {
            ticket_id: "t1".to_owned(),
            ticket_version: 2,
            requested_for: "u9".to_owned(),
            expires_at: 1_800_000_000_000,
            reason: "Guide the customer by phone".to_owned(),
        };
        let port = http(Rec::new(
            201,
            r#"{"data":{"id":"support-session-support-session-create-001","status":"pending","version":1}}"#,
        ));
        let done = run(port.create_session_with_key(&session, "support-session-create-001"))
            .expect("bound session ack");
        assert_eq!(done.id, "support-session-support-session-create-001");
        let port = http(Rec::new(
            201,
            r#"{"data":{"id":"s1","status":"pending","version":1}}"#,
        ));
        let err = run(port.create_session_with_key(&session, "support-session-create-001"))
            .expect_err("foreign session ack must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    }

    #[test]
    fn http_resolve_and_reply_reject_mismatched_success() {
        let resolve = TicketChangeInput::Resolve {
            expected_version: 2,
            reason: "Fixed and verified".to_owned(),
        };
        let port = http(Rec::new(
            200,
            r#"{"data":{"id":"t1","status":"in_progress","version":3}}"#,
        ));
        let err = run(port.change_ticket("t1", &resolve))
            .expect_err("unresolved success must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        let port = http(Rec::new(
            200,
            r#"{"data":{"id":"t1","status":"resolved","version":3}}"#,
        ));
        let done = run(port.change_ticket("t1", &resolve)).expect("bound resolve result");
        assert_eq!(done.status, "resolved");
        let reply = PortalRespond {
            expected_binding_version: 2,
            expected_response_version: 1,
            message: "We replaced the fuser.".to_owned(),
            reason: "Verified fix".to_owned(),
        };
        for body in [
            r#"{"data":{"id":"resp-9","bindingId":"pb1","version":2,"status":"published","message":"We replaced the fuser.","publishedAt":10}}"#,
            r#"{"data":{"id":"support-portal-response-support-reply-001","bindingId":"pb1","version":2,"status":"draft","message":"We replaced the fuser.","publishedAt":10}}"#,
        ] {
            let port = http(Rec::new(201, body));
            let err = run(port.respond_portal_with_key("pb1", &reply, "support-reply-001"))
                .expect_err("mismatched reply success must fail");
            assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        }
        let port = http(Rec::new(
            201,
            r#"{"data":{"id":"support-portal-response-support-reply-001","bindingId":"pb1","version":2,"status":"published","message":"We replaced the fuser.","publishedAt":10}}"#,
        ));
        let done = run(port.respond_portal_with_key("pb1", &reply, "support-reply-001"))
            .expect("bound reply result");
        assert_eq!(done.id, "support-portal-response-support-reply-001");
        assert_eq!(done.status, "published");
    }

    #[test]
    fn http_reopen_rejects_mismatched_success() {
        let reopen = TicketChangeInput::Reopen {
            expected_version: 4,
            reason: "Customer reports the fault again".to_owned(),
        };
        let port = http(Rec::new(
            200,
            r#"{"data":{"id":"t1","status":"closed","version":5}}"#,
        ));
        let err = run(port.change_ticket("t1", &reopen))
            .expect_err("unreopened success must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        let port = http(Rec::new(
            200,
            r#"{"data":{"id":"t1","status":"in_progress","version":5}}"#,
        ));
        let done = run(port.change_ticket("t1", &reopen)).expect("bound reopen result");
        assert_eq!(done.status, "in_progress");
    }

    #[test]
    fn http_reassign_rejects_mismatched_success() {
        let reassign = TicketChangeInput::Reassign {
            expected_version: 4,
            reason: "Coverage moves to the on-call colleague".to_owned(),
            owner_id: "u9".to_owned(),
            due_date: "2026-12-24".to_owned(),
        };
        let port = http(Rec::new(
            200,
            r#"{"data":{"id":"t1","status":"closed","version":5}}"#,
        ));
        let err = run(port.change_ticket("t1", &reassign))
            .expect_err("closed success must fail for reassignment");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        let port = http(Rec::new(
            200,
            r#"{"data":{"id":"t1","status":"in_progress","version":5}}"#,
        ));
        let done = run(port.change_ticket("t1", &reassign)).expect("bound reassign result");
        assert_eq!(done.status, "in_progress");
    }

    #[test]
    fn http_triage_rejects_mismatched_success() {
        let triage = TicketChangeInput::Triage {
            expected_version: 2,
            reason: "Branch queue owns printing".to_owned(),
            owner_id: "u2".to_owned(),
            due_date: "2026-12-21".to_owned(),
        };
        let port = http(Rec::new(
            200,
            r#"{"data":{"id":"t1","status":"triage","version":3}}"#,
        ));
        let err = run(port.change_ticket("t1", &triage))
            .expect_err("untriaged success must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        let port = http(Rec::new(
            200,
            r#"{"data":{"id":"t1","status":"open","version":3}}"#,
        ));
        let done = run(port.change_ticket("t1", &triage)).expect("bound triage result");
        assert_eq!(done.status, "open");
    }

    #[test]
    fn http_reserve_evidence_file_request_and_result() {
        let rec = Rec::new(
            201,
            r#"{"data":{"upload_intent_id":"upload-1","attachment_link_id":"link-1","expires_at":999,"replay":false}}"#,
        );
        let port = http(rec.clone());
        let reservation = run(port.reserve_evidence_file_with_key(
            "set-1",
            "photo.jpg",
            "image/jpeg",
            1234,
            "support-evidence-reserve-001",
        ))
        .expect("reserve");
        assert_eq!(reservation.upload_intent_id, "upload-1");
        assert_eq!(reservation.attachment_link_id, "link-1");
        assert!(!reservation.replay);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.contains(r#""filename":"photo.jpg""#), "{}", calls[0].0);
        assert!(calls[0].0.contains(r#""mediaType":"image/jpeg""#), "{}", calls[0].0);
        assert!(calls[0].0.contains(r#""bytes":1234"#), "{}", calls[0].0);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/support-attachments/attachment-sets/set-1/files"
        );
    }

    #[test]
    fn http_upload_evidence_file_puts_bytes_and_bounds_reply() {
        let bytes = BytesRec {
            log: std::sync::Arc::new(Mutex::new(Vec::new())),
            reply: TransportResponse {
                status: 202,
                body: r#"{"data":{"uploadIntentId":"upload-1","attachmentLinkId":"link-1","attachmentSetId":"set-1","sourceId":"source-1","state":"quarantined","status":"scan_pending","scan":{"attempts":0,"lastResult":null},"replay":false}}"#
                    .to_owned(),
            },
        };
        let log = bytes.log.clone();
        let rec = Rec::new(200, r#"{"data":{}}"#);
        let port = http(rec).with_upload_transport(std::sync::Arc::new(bytes));
        assert!(port.evidence_upload_available());
        let reservation = EvidenceReservation {
            upload_intent_id: "upload-1".to_owned(),
            attachment_link_id: "link-1".to_owned(),
            expires_at: 999,
            replay: false,
        };
        let done = run(port.upload_evidence_file(
            "set-1",
            &reservation,
            "image/jpeg",
            b"jpeg-bytes",
        ))
        .expect("upload");
        assert_eq!(done.source_id, "source-1");
        assert_eq!(done.status, "scan_pending");
        let calls = log.lock().expect("log lock").clone();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].0,
            "http://127.0.0.1:4100/api/v1/holdings/acme/support-attachments/uploads/upload-1/content"
        );
        assert_eq!(header(&calls[0].1, "content-type"), Some("image/jpeg"));
        assert_eq!(calls[0].2, b"jpeg-bytes".to_vec());
    }

    #[test]
    fn http_upload_evidence_file_without_bytes_transport_is_unavailable() {
        let rec = Rec::new(200, r#"{"data":{}}"#);
        let port = http(rec);
        assert!(!port.evidence_upload_available());
        let reservation = EvidenceReservation {
            upload_intent_id: "upload-1".to_owned(),
            attachment_link_id: "link-1".to_owned(),
            expires_at: 999,
            replay: false,
        };
        let err = run(port.upload_evidence_file(
            "set-1",
            &reservation,
            "image/jpeg",
            b"jpeg-bytes",
        ))
        .expect_err("upload must fail closed without bytes transport");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    }

    #[test]
    fn http_scan_evidence_upload_request_and_result() {
        let rec = Rec::new(200, r#"{"data":{"sourceId":"source-1","state":"available"}}"#);
        let port = http(rec.clone());
        let scan = run(
            port.scan_evidence_upload_with_key("upload-1", "support-evidence-scan-001"),
        )
        .expect("scan");
        assert_eq!(scan.source_id, "source-1");
        assert_eq!(scan.state, "available");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.starts_with("POST "), "{}", calls[0].0);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/support-attachments/uploads/upload-1/scan"
        );
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("support-evidence-scan-001")
        );
    }

    #[test]
    fn evidence_stage_validation_stays_local() {
        let rec = Rec::new(201, SET_BODY);
        let port = http(rec.clone());
        let err = run(port.create_evidence_set_with_key(
            "t1",
            &EvidencePurpose::Internal,
            4,
            "short",
        ))
        .expect_err("bad key must fail locally");
        assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
        let err = run(port.create_evidence_set_with_key(
            "t1",
            &EvidencePurpose::Internal,
            0,
            "support-evidence-create-001",
        ))
        .expect_err("bad version must fail locally");
        assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
        let err = run(port.reserve_evidence_file_with_key(
            "set-1",
            "notes.txt",
            "text/plain",
            10,
            "support-evidence-reserve-001",
        ))
        .expect_err("unsupported media must fail locally");
        assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
        let err = run(port.reserve_evidence_file_with_key(
            "set-1",
            "photo.jpg",
            "image/jpeg",
            0,
            "support-evidence-reserve-001",
        ))
        .expect_err("empty file must fail locally");
        assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
        let err = run(port.scan_evidence_upload_with_key("", "support-evidence-scan-001"))
            .expect_err("missing upload must fail locally");
        assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn purpose_keys_and_evidence_media_match_server_contract() {
        assert_eq!(EvidencePurpose::Internal.as_str(), "internal_evidence");
        assert_eq!(
            EvidencePurpose::Internal.component_ref(),
            "support-evidence:internal_evidence"
        );
        assert_eq!(
            EvidencePurpose::CustomerShareable.as_str(),
            "customer_shareable"
        );
        assert_eq!(
            EvidencePurpose::CustomerShareable.component_ref(),
            "support-evidence:customer_shareable"
        );
        assert_eq!(
            EvidencePurpose::from_key("customer_shareable"),
            Some(EvidencePurpose::CustomerShareable)
        );
        assert_eq!(EvidencePurpose::from_key("support_evidence"), None);
        assert!(evidence_media_ok("image/heic"));
        assert!(evidence_media_ok("application/pdf"));
        assert!(!evidence_media_ok("text/plain"));
        assert!(!evidence_media_ok("application/zip"));
    }

    const POLICY_BODY: &str = r#"{"data":{"id":"support-policy-1","company_id":"co1","name":"Standard support","policy_json":{"targetMinutes":60,"pauseWhileWaiting":true,"calendar":{"timezone":"Asia/Bangkok","weekdays":[1,2,3,4,5],"opensAtMinute":540,"closesAtMinute":1020,"holidays":[]}},"status":"draft","version":1,"created_by":"creator","approved_by":null,"approved_at":null,"created_at":1793757000000,"updated_at":1793757600000}}"#;

    const POLICY_WORK_BODY: &str = r#"{"data":[{"id":"support-policy-1","type":"support_policy","title":"Resolution-time policy · Standard support","detail":"Review the proposed working calendar and target before use.","href":"/support/sla","status":"draft","updatedAt":1793757600000,"queue":"todo","canAct":true,"responsibleQueue":"Independent Company Support manager","nextAction":"Review or retire the proposed policy","blocker":null,"relationships":["approval"]},{"id":"support-policy-2","type":"support_policy","title":"Resolution-time policy · Weekend cover","detail":"Review the proposed working calendar and target before use.","href":"/support/sla","status":"draft","updatedAt":1793757000000,"queue":"waiting","canAct":false,"responsibleQueue":"Independent Company Support manager","nextAction":"Review or retire the proposed policy","blocker":"No independent eligible Company Support manager; administrator coverage is required","relationships":["team"]}]}"#;

    #[test]
    fn http_get_sla_policy_request_and_result() {
        let rec = Rec::new(200, POLICY_BODY);
        let port = http(rec.clone());
        let detail = run(port.get_sla_policy("support-policy-1"))
            .expect("policy detail")
            .expect("policy present");
        assert_eq!(detail.id, "support-policy-1");
        assert_eq!(detail.name, "Standard support");
        assert_eq!(detail.status, "draft");
        assert_eq!(detail.version, 1);
        assert_eq!(detail.created_by, "creator");
        assert_eq!(detail.approved_by, "");
        assert_eq!(detail.approved_at, None);
        assert_eq!(detail.created_at, 1_793_757_000_000);
        assert_eq!(detail.updated_at, 1_793_757_600_000);
        assert_eq!(detail.spec.target_minutes, 60);
        assert!(detail.spec.pause_while_waiting);
        assert_eq!(detail.spec.calendar.timezone, "Asia/Bangkok");
        assert_eq!(detail.spec.calendar.weekdays, vec![1, 2, 3, 4, 5]);
        assert_eq!(detail.spec.calendar.opens_at_minute, 540);
        assert_eq!(detail.spec.calendar.closes_at_minute, 1020);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/support/sla/policies/support-policy-1"
        );
        assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    }

    #[test]
    fn http_get_sla_policy_not_found_denied_and_mismatch() {
        let rec = Rec::new(
            404,
            r#"{"error":{"code":"SUPPORT_POLICY_NOT_FOUND","message":"Policy not found in this Company."}}"#,
        );
        let port = http(rec);
        assert_eq!(run(port.get_sla_policy("support-policy-9")).expect("missing policy"), None);
        let rec = Rec::new(
            403,
            r#"{"error":{"code":"SUPPORT_READ_REQUIRED","message":"A current Support read assignment is required."}}"#,
        );
        let port = http(rec);
        let err = run(port.get_sla_policy("support-policy-1")).expect_err("denied policy");
        assert!(
            matches!(err, SupportError::Denied(ref message) if message.contains("Support read")),
            "{err:?}"
        );
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"support-policy-2","company_id":"co1","name":"Other","policy_json":{"targetMinutes":60,"pauseWhileWaiting":true,"calendar":{"timezone":"Asia/Bangkok","weekdays":[1],"opensAtMinute":540,"closesAtMinute":1020,"holidays":[]}},"status":"draft","version":1,"created_by":"creator","approved_by":null,"approved_at":null,"created_at":1,"updated_at":2}}"#,
        );
        let port = http(rec);
        let err = run(port.get_sla_policy("support-policy-1")).expect_err("mismatched policy");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    }

    #[test]
    fn http_get_sla_policy_validation_stays_local() {
        let rec = Rec::new(200, POLICY_BODY);
        let port = http(rec.clone());
        for bad in ["", "policy\nid"] {
            let err = run(port.get_sla_policy(bad)).expect_err("invalid policy id");
            assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
        }
        let long = "p".repeat(201);
        let err = run(port.get_sla_policy(&long)).expect_err("oversized policy id");
        assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
        assert!(rec.calls().is_empty());
    }

    const FIELD_BODY: &str = r#"{"data":{"row":{"id":"t1","company_id":"co1","source_kind":"field_service","title":"Pump down","issue":"Pump stopped","status":"in_progress","version":3},"history":[{"id":"e1","ticket_id":"t1","action":"create","version":1,"actor_id":"u1","reason":"Reported","owner_id":null,"due_date":null,"status":"triage","created_at":10,"evidence_json":null}],"managedInFieldService":true,"canWork":false,"canManage":false,"canReport":false,"canConfirm":false,"canReopen":false,"slaPolicies":[],"canChange":false,"canShare":false}}"#;

    #[test]
    fn http_get_field_support_request_and_result() {
        let rec = Rec::new(200, FIELD_BODY);
        let port = http(rec.clone());
        let read = run(port.get_field_support("t1"))
            .expect("field support read")
            .expect("field support present");
        assert_eq!(read.id, "t1");
        assert_eq!(read.title, "Pump down");
        assert_eq!(read.issue, "Pump stopped");
        assert_eq!(read.status, "in_progress");
        assert_eq!(read.source_kind, "field_service");
        assert_eq!(read.version, 3);
        assert!(read.managed);
        assert_eq!(read.history.len(), 1);
        assert_eq!(read.history[0].action, "create");
        assert_eq!(read.history[0].ticket_id, "t1");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/field-service/support/t1"
        );
        assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    }

    #[test]
    fn http_get_field_support_not_found_denied_and_mismatch() {
        let rec = Rec::new(
            404,
            r#"{"error":{"code":"SUPPORT_TICKET_NOT_FOUND","message":"Ticket not found in this scope."}}"#,
        );
        let port = http(rec);
        assert_eq!(run(port.get_field_support("t9")).expect("missing ticket"), None);
        let rec = Rec::new(
            403,
            r#"{"error":{"code":"SUPPORT_SCOPE_REQUIRED","message":"Use the current Company."}}"#,
        );
        let port = http(rec);
        let err = run(port.get_field_support("t1")).expect_err("denied readback");
        assert!(
            matches!(err, SupportError::Denied(ref message) if message.contains("current Company")),
            "{err:?}"
        );
        for body in [
            FIELD_BODY.replace(r#""id":"t1""#, r#""id":"t2""#),
            FIELD_BODY.replace(r#""canWork":false"#, r#""canWork":true"#),
            FIELD_BODY.replace(r#""managedInFieldService":true"#, r#""managedInFieldService":false"#),
            FIELD_BODY.replace(r#""company_id":"co1""#, r#""company_id":"co2""#),
            FIELD_BODY.replace(r#""source_kind":"field_service""#, r#""source_kind":"unknown""#),
            FIELD_BODY.replace(r#""ticket_id":"t1""#, r#""ticket_id":"t2""#),
        ] {
            let rec = Rec::new(200, &body);
            let port = http(rec);
            let err = run(port.get_field_support("t1")).expect_err("malformed readback");
            assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        }
    }

    #[test]
    fn http_get_field_support_validation_stays_local() {
        let rec = Rec::new(200, FIELD_BODY);
        let port = http(rec.clone());
        for bad in ["", "ticket\n1"] {
            let err = run(port.get_field_support(bad)).expect_err("invalid ticket id");
            assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
        }
        let long = "t".repeat(201);
        let err = run(port.get_field_support(&long)).expect_err("oversized ticket id");
        assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn field_support_default_fails_closed_without_http_port() {
        let err = run(Bare.get_field_support("t1")).expect_err("default readback");
        assert_eq!(
            err,
            SupportError::Unavailable(
                "field support readback is unavailable in this port".into()
            )
        );
    }

    #[test]
    fn http_sla_policy_work_request_and_result() {
        let rec = Rec::new(200, POLICY_WORK_BODY);
        let port = http(rec.clone());
        let items = run(port.sla_policy_work()).expect("policy work");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "support-policy-1");
        assert_eq!(items[0].kind, "support_policy");
        assert_eq!(items[0].queue, "todo");
        assert!(items[0].can_act);
        assert_eq!(items[0].blocker, "");
        assert_eq!(items[0].relationships, vec!["approval".to_owned()]);
        assert_eq!(items[0].updated_at, 1_793_757_600_000);
        assert_eq!(items[1].queue, "waiting");
        assert!(!items[1].can_act);
        assert!(items[1].blocker.contains("administrator coverage"));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/support/sla/policies/work"
        );
    }

    #[test]
    fn http_sla_policy_work_malformed_is_unavailable() {
        let rec = Rec::new(200, r#"{"data":{"items":[]}}"#);
        let port = http(rec);
        let err = run(port.sla_policy_work()).expect_err("object work payload");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        let rec = Rec::new(
            200,
            r#"{"data":[{"id":"support-policy-1","type":"support_policy","title":"T","detail":"D","href":"/support/sla","status":"draft","updatedAt":1,"canAct":true,"responsibleQueue":"Q","nextAction":"N","blocker":null,"relationships":[]}]}"#,
        );
        let port = http(rec);
        let err = run(port.sla_policy_work()).expect_err("work item without queue");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    }

    #[test]
    fn http_sla_workspace_request_result_and_missing_collections() {
        let rec = Rec::new(
            200,
            r#"{"data":{"canManage":true,"canCreate":true,"now":1793757600000,"policies":[],"alerts":[],"items":[]}}"#,
        );
        let port = http(rec.clone());
        let workspace = run(port.sla_workspace()).expect("sla workspace");
        assert!(workspace.can_manage);
        assert!(workspace.can_create);
        assert_eq!(workspace.now, 1_793_757_600_000);
        assert!(workspace.policies.is_empty());
        assert!(workspace.alerts.is_empty());
        assert!(workspace.items.is_empty());
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/support/sla"
        );
        let port = http(Rec::new(200, r#"{"data":{"canManage":true}}"#));
        let workspace = run(port.sla_workspace()).expect("missing collections");
        assert!(workspace.policies.is_empty());
        assert!(workspace.alerts.is_empty());
        assert!(workspace.items.is_empty());
        assert_eq!(workspace.now, 0);
    }

    #[test]
    fn http_ticket_workspace_rejects_present_malformed_sources() {
        for body in [
            r#"{"data":{"items":[],"sources":{},"canCreate":true,"canCreateOrder":true,"ownReportsOnly":false}}"#,
            r#"{"data":{"items":[],"sources":"none","canCreate":true,"canCreateOrder":true,"ownReportsOnly":false}}"#,
        ] {
            let port = http(Rec::new(200, body));
            let err = run(port.ticket_workspace()).expect_err("malformed ticket workspace");
            assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        }
        let port = http(Rec::new(
            200,
            r#"{"data":{"items":[],"canCreate":true,"canCreateOrder":false,"ownReportsOnly":true}}"#,
        ));
        let workspace = run(port.ticket_workspace()).expect("ticket workspace");
        assert!(workspace.sources.is_empty());
        assert!(workspace.can_create);
        assert!(workspace.own_reports_only);
    }

    #[test]
    fn http_ticket_workspace_rejects_non_owner_source_kind() {
        for kind in ["service_request", "unknown"] {
            let body = format!(
                r#"{{"data":{{"items":[{{"id":"t1","title":"Desk","issue":"Help","status":"open","source_kind":"{kind}","version":1}}],"sources":[],"canCreate":true,"canCreateOrder":false,"ownReportsOnly":false}}}}"#
            );
            let port = http(Rec::new(200, &body));
            let err = run(port.ticket_workspace()).expect_err("non-owner source kind");
            assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        }
        let port = http(Rec::new(
            200,
            r#"{"data":{"items":[{"id":"t1","title":"Desk","issue":"Help","status":"open","source_kind":"general","version":1}],"sources":[],"canCreate":true,"canCreateOrder":false,"ownReportsOnly":false}}"#,
        ));
        let ws = run(port.ticket_workspace()).expect("general desk ticket");
        assert_eq!(ws.items.len(), 1);
        assert_eq!(ws.items[0].source_kind, "general");
    }

    #[test]
    fn http_sla_workspace_rejects_present_malformed_collections() {
        for body in [
            r#"{"data":{"canManage":true,"policies":{}}}"#,
            r#"{"data":{"canManage":true,"alerts":"none"}}"#,
            r#"{"data":{"canManage":true,"items":{}}}"#,
            r#"{"data":{"canManage":true,"now":"soon"}}"#,
            r#"{"data":{"canManage":true,"items":[{"id":7}]}}"#,
        ] {
            let port = http(Rec::new(200, body));
            let err = run(port.sla_workspace()).expect_err("malformed sla workspace");
            assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        }
    }

    #[test]
    fn http_sla_workspace_parses_populated_rows() {
        let rec = Rec::new(
            200,
            r#"{"data":{"canManage":true,"canCreate":false,"now":1793757600000,"policies":[{"id":"support-policy-1","name":"Standard support","version":2,"status":"draft","createdBy":"creator","canApprove":true,"policy":{"targetMinutes":60,"pauseWhileWaiting":true,"calendar":{"timezone":"Asia/Bangkok","weekdays":[1,2,3,4,5],"opensAtMinute":540,"closesAtMinute":1020,"holidays":["2026-11-05"]}}}],"alerts":[{"id":"alert-1","ticket_id":"t1","title":"Clock breached","breached_at":1793757000000,"acknowledged_by":null,"reason":null,"recipients":2,"can_ack":1,"version":3}],"items":[{"id":"t1","title":"Printer offline","status":"open","ownerId":"u1","policyId":"support-policy-1","policyVersion":2,"clock":{"state":"running","dueAt":1793758200000,"breachedAt":null}}]}}"#,
        );
        let port = http(rec);
        let workspace = run(port.sla_workspace()).expect("populated sla workspace");
        assert!(workspace.can_manage);
        assert!(!workspace.can_create);
        assert_eq!(workspace.now, 1_793_757_600_000);
        assert_eq!(workspace.policies.len(), 1);
        let policy = &workspace.policies[0];
        assert_eq!(policy.id, "support-policy-1");
        assert_eq!(policy.name, "Standard support");
        assert_eq!(policy.version, 2);
        assert_eq!(policy.status, "draft");
        assert_eq!(policy.created_by, "creator");
        assert!(policy.can_approve);
        assert_eq!(policy.spec.target_minutes, 60);
        assert!(policy.spec.pause_while_waiting);
        assert_eq!(policy.spec.calendar.timezone, "Asia/Bangkok");
        assert_eq!(policy.spec.calendar.weekdays, vec![1, 2, 3, 4, 5]);
        assert_eq!(policy.spec.calendar.opens_at_minute, 540);
        assert_eq!(policy.spec.calendar.closes_at_minute, 1020);
        assert_eq!(policy.spec.calendar.holidays, vec!["2026-11-05"]);
        assert_eq!(workspace.alerts.len(), 1);
        let alert = &workspace.alerts[0];
        assert_eq!(alert.id, "alert-1");
        assert_eq!(alert.ticket_id, "t1");
        assert_eq!(alert.title, "Clock breached");
        assert_eq!(alert.breached_at, 1_793_757_000_000);
        assert_eq!(alert.acknowledged_by, "");
        assert_eq!(alert.reason, "");
        assert_eq!(alert.recipients, 2);
        assert!(alert.can_ack);
        assert_eq!(alert.version, 3);
        assert_eq!(workspace.items.len(), 1);
        let item = &workspace.items[0];
        assert_eq!(item.id, "t1");
        assert_eq!(item.title, "Printer offline");
        assert_eq!(item.status, "open");
        assert_eq!(item.owner_id, "u1");
        assert_eq!(item.policy_id, "support-policy-1");
        assert_eq!(item.policy_version, 2);
        assert_eq!(item.clock_state, "running");
        assert_eq!(item.due_at, Some(1_793_758_200_000));
        assert_eq!(item.breached_at, None);
    }

    #[test]
    fn http_sla_workspace_rejects_malformed_row_fields() {
        for body in [
            r#"{"data":{"canManage":true,"policies":[{"id":"p1","name":"N","version":1,"status":"draft","createdBy":"u1","canApprove":false,"policy":{"targetMinutes":60,"pauseWhileWaiting":true,"calendar":{"timezone":"Asia/Bangkok","weekdays":[1],"opensAtMinute":540,"closesAtMinute":1020,"holidays":"2026-11-05"}}}]}}"#,
            r#"{"data":{"canManage":true,"alerts":[{"id":"a1","ticket_id":"t1","breached_at":1,"version":1,"recipients":"2"}]}}"#,
            r#"{"data":{"canManage":true,"items":[{"id":"t1","policyVersion":"2"}]}}"#,
            r#"{"data":{"canManage":true,"items":[{"id":"t1","clock":{"state":"running","dueAt":"soon"}}]}}"#,
            r#"{"data":{"canManage":true,"items":[{"id":"t1","clock":{"state":7}}]}}"#,
            r#"{"data":{"canManage":true,"items":[{"id":"t1","clock":"running"}]}}"#,
        ] {
            let port = http(Rec::new(200, body));
            let err = run(port.sla_workspace()).expect_err("malformed sla row field");
            assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        }
    }

    #[test]
    fn http_session_workspace_rejects_non_array_tickets() {
        let rec = Rec::new(
            200,
            r#"{"data":{"actorId":"u1","rows":[],"tickets":[]}}"#,
        );
        let port = http(rec.clone());
        let workspace = run(port.session_workspace()).expect("session workspace");
        assert_eq!(workspace.actor_id, "u1");
        assert!(workspace.items.is_empty());
        assert!(workspace.tickets.is_empty());
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/support/sessions"
        );
        let port = http(Rec::new(
            200,
            r#"{"data":{"actorId":"u1","rows":[],"tickets":{}}}"#,
        ));
        let err = run(port.session_workspace()).expect_err("non-array tickets");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    }

    struct Bare;

    impl SupportPort for Bare {
        fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
            Box::pin(async move { Err(SupportError::Unavailable("tickets".into())) })
        }

        fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
            Box::pin(async move { Err(SupportError::Unavailable("ticket".into())) })
        }

        fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
            Box::pin(async move { Err(SupportError::Unavailable("incidents".into())) })
        }

        fn get_incident<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Incident>> {
            Box::pin(async move { Err(SupportError::Unavailable("incident".into())) })
        }
    }

    fn evidence_item(id: &str, revoked_at: Option<i64>, legal_hold: bool) -> EvidenceItem {
        EvidenceItem {
            id: id.to_owned(),
            original_name: "photo.jpg".to_owned(),
            media_type: "image/jpeg".to_owned(),
            bytes: 42,
            checksum_sha256: "abc".to_owned(),
            created_at: 1,
            created_by: "user-1".to_owned(),
            revoked_at,
            legal_hold,
        }
    }

    #[test]
    fn http_evidence_download_url_builds_content_path() {
        let port = http(Rec::new(200, "{}"));
        let item = evidence_item("attachment-1", None, false);
        assert_eq!(
            port.evidence_download_url(&item),
            Some(
                "http://127.0.0.1:4100/api/v1/holdings/acme/attachments/attachment-1/content?variant=original"
                    .to_owned()
            )
        );
        let held = evidence_item("attachment-2", None, true);
        assert_eq!(
            port.evidence_download_url(&held),
            Some(
                "http://127.0.0.1:4100/api/v1/holdings/acme/attachments/attachment-2/content?variant=original"
                    .to_owned()
            )
        );
    }

    #[test]
    fn http_evidence_download_url_rejects_withdrawn_and_bad_ids() {
        let port = http(Rec::new(200, "{}"));
        assert_eq!(
            port.evidence_download_url(&evidence_item("attachment-1", Some(9), false)),
            None
        );
        assert_eq!(
            port.evidence_download_url(&evidence_item("bad/id", None, false)),
            None
        );
        assert_eq!(port.evidence_download_url(&evidence_item("", None, false)), None);
        let long = "a".repeat(181);
        assert_eq!(
            port.evidence_download_url(&evidence_item(&long, None, false)),
            None
        );
        let blank_slug = HttpSupportPort::new(
            "http://127.0.0.1:4100",
            "  ",
            Vec::new(),
            Rec::new(200, "{}"),
        );
        assert_eq!(
            blank_slug.evidence_download_url(&evidence_item("attachment-1", None, false)),
            None
        );
    }

    #[test]
    fn evidence_download_url_fails_closed_without_http_port() {
        let bare = Bare;
        assert_eq!(
            bare.evidence_download_url(&evidence_item("attachment-1", None, false)),
            None
        );
    }

    const CONTEXT_BODY: &str = r#"{"data":{"row":{"id":"t1"},"now":1793757600000,"incidents":[{"id":"inc-1","title":"Printer outage","status":"investigating"}],"slaClock":{"snapshot":{"calendar":{"timezone":"Asia/Bangkok","weekdays":[1,2,3,4,5],"opensAtMinute":540,"closesAtMinute":1020,"holidays":[]},"targetMinutes":60,"pauseWhileWaiting":true},"remainingMs":600000,"startedAt":1793757000000,"dueAt":1793758200000,"state":"running","breachedAt":null}}}"#;

    #[test]
    fn http_ticket_context_request_and_result() {
        let rec = Rec::new(200, CONTEXT_BODY);
        let port = http(rec.clone());
        let context = run(port.ticket_context("t1"))
            .expect("context")
            .expect("ticket present");
        assert_eq!(context.now, 1793757600000);
        assert_eq!(context.incidents.len(), 1);
        assert_eq!(context.incidents[0].id, "inc-1");
        assert_eq!(context.incidents[0].title, "Printer outage");
        assert_eq!(context.incidents[0].status, "investigating");
        let clock = context.clock.expect("clock present");
        assert_eq!(clock.state, "running");
        assert_eq!(clock.due_at, Some(1793758200000));
        assert_eq!(clock.breached_at, None);
        assert_eq!(clock.timezone, "Asia/Bangkok");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/support?id=t1"
        );
    }

    #[test]
    fn http_ticket_context_without_clock_or_incidents_is_empty() {
        let rec = Rec::new(
            200,
            r#"{"data":{"row":{"id":"t1"},"now":42,"incidents":[],"slaClock":null}}"#,
        );
        let port = http(rec);
        let context = run(port.ticket_context("t1"))
            .expect("context")
            .expect("ticket present");
        assert_eq!(context.now, 42);
        assert!(context.incidents.is_empty());
        assert_eq!(context.clock, None);
    }

    #[test]
    fn http_ticket_context_rejects_mismatched_and_malformed_rows() {
        let wrong = Rec::new(
            200,
            r#"{"data":{"row":{"id":"t2"},"now":42,"incidents":[],"slaClock":null}}"#,
        );
        let err = run(http(wrong).ticket_context("t1")).expect_err("row mismatch must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        let bad_clock = Rec::new(
            200,
            r#"{"data":{"row":{"id":"t1"},"now":42,"incidents":[],"slaClock":{"state":"flying"}}}"#,
        );
        let err = run(http(bad_clock).ticket_context("t1")).expect_err("bad clock must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        let bad_incident = Rec::new(
            200,
            r#"{"data":{"row":{"id":"t1"},"now":42,"incidents":[{"id":"inc-1"}],"slaClock":null}}"#,
        );
        let err =
            run(http(bad_incident).ticket_context("t1")).expect_err("bad incident must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    }

    #[test]
    fn http_ticket_context_validation_stays_local() {
        let rec = Rec::new(200, CONTEXT_BODY);
        let port = http(rec.clone());
        let err = run(port.ticket_context("")).expect_err("empty id must fail");
        assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
        let long = "a".repeat(201);
        let err = run(port.ticket_context(&long)).expect_err("long id must fail");
        assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn ticket_context_fails_closed_without_http_port() {
        let bare = Bare;
        let err = run(bare.ticket_context("t1")).expect_err("context must fail closed");
        assert_eq!(
            err,
            SupportError::Unavailable("ticket context is unavailable in this port".to_owned())
        );
    }

    const DETAIL_BODY: &str = r#"{"data":{"row":{"id":"t1","title":"Printer down","issue":"Branch printer is down","status":"in_progress","source_kind":"general","version":3},"managedInFieldService":false,"canWork":true,"canManage":false,"canReport":false,"canConfirm":false,"canReopen":false,"recipients":[{"id":"u9","name":"Nia"}],"notes":[],"slaPolicies":[]}}"#;

    #[test]
    fn http_ticket_detail_pins_reply_to_requested_ticket() {
        let rec = Rec::new(200, DETAIL_BODY);
        let port = http(rec.clone());
        let detail = run(port.get_ticket_detail("t1"))
            .expect("ticket detail")
            .expect("ticket present");
        assert_eq!(detail.ticket.id, "t1");
        assert_eq!(detail.ticket.version, 3);
        assert_eq!(detail.recipients.len(), 1);
        assert_eq!(detail.recipients[0].id, "u9");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/support?id=t1"
        );
        let wrong = Rec::new(200, &DETAIL_BODY.replace(r#""row":{"id":"t1""#, r#""row":{"id":"t2""#));
        let err = run(http(wrong).get_ticket_detail("t1")).expect_err("mismatched ticket must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    }

    #[test]
    fn http_ticket_detail_not_found_denied_and_invalid_id() {
        let missing = Rec::new(
            404,
            r#"{"error":{"code":"SUPPORT_TICKET_NOT_FOUND","message":"Ticket not found in this scope."}}"#,
        );
        assert_eq!(
            run(http(missing).get_ticket_detail("t9")).expect("missing ticket"),
            None
        );
        let denied = Rec::new(
            403,
            r#"{"error":{"code":"SUPPORT_TICKET_NOT_FOUND","message":"Ticket not found in this scope."}}"#,
        );
        let err = run(http(denied).get_ticket_detail("t1")).expect_err("denied ticket");
        assert!(
            matches!(err, SupportError::Denied(ref message) if message.contains("not found in this scope")),
            "{err:?}"
        );
        let rec = Rec::new(200, DETAIL_BODY);
        let port = http(rec.clone());
        let err = run(port.get_ticket_detail("")).expect_err("empty ticket id");
        assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
        assert!(rec.calls().is_empty());
    }

    const INCIDENT_DETAIL_BODY: &str = r#"{"data":{"row":{"id":"inc 1","title":"Outage","impact":"Branch offline","severity":"high","status":"open","owner_id":"u1","due_date":"2026-01-10","version":4},"links":[],"recipients":[{"id":"u9","name":"Nia"}],"candidates":[],"canManage":true,"canWork":true,"canReview":false,"canReopen":false}}"#;

    #[test]
    fn http_incident_detail_pins_reply_to_requested_incident() {
        let rec = Rec::new(200, INCIDENT_DETAIL_BODY);
        let port = http(rec.clone());
        let detail = run(port.get_incident_detail("inc 1"))
            .expect("incident detail")
            .expect("incident present");
        assert_eq!(detail.incident.id, "inc 1");
        assert_eq!(detail.incident.version, 4);
        assert_eq!(detail.incident.owner_id, "u1");
        assert!(detail.can_manage);
        assert_eq!(detail.recipients.len(), 1);
        assert_eq!(detail.recipients[0].id, "u9");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/support/incidents?id=inc%201"
        );
        let wrong =
            Rec::new(200, &INCIDENT_DETAIL_BODY.replace(r#""row":{"id":"inc 1""#, r#""row":{"id":"inc 2""#));
        let err = run(http(wrong).get_incident_detail("inc 1"))
            .expect_err("foreign incident must fail even for its owner");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    }

    #[test]
    fn http_plain_reads_reject_replies_for_other_records() {
        let wrong_incident = Rec::new(
            200,
            &INCIDENT_DETAIL_BODY.replace(r#""row":{"id":"inc 1""#, r#""row":{"id":"inc 2""#),
        );
        let err = run(http(wrong_incident).get_incident("inc 1"))
            .expect_err("foreign incident must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        let wrong_link = Rec::new(
            200,
            &SOURCE_LINK_BODY.replace(r#""row":{"id":"t1""#, r#""row":{"id":"t2""#),
        );
        let err = run(http(wrong_link).ticket_source_link("t1"))
            .expect_err("foreign ticket source link must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        let wrong_parent = Rec::new(
            200,
            r#"{"data":{"request":{"id":"request-8","kind":"service","branch_id":"bkk","department_id":null},"context":{}}}"#,
        );
        let err = run(http(wrong_parent).get_desk_request_parent("request-9"))
            .expect_err("foreign desk parent must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        let wrong_ticket = Rec::new(
            200,
            r#"{"data":{"schemaAvailable":true,"available":true,"canPrepare":false,"ticket":{"id":"t2","version":2,"title":"Other","status":"open","sourceKind":"general"},"bindings":[]}}"#,
        );
        let err = run(http(wrong_ticket).portal_workspace(Some("t1")))
            .expect_err("foreign portal ticket must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        let right_ticket = Rec::new(
            200,
            r#"{"data":{"schemaAvailable":true,"available":true,"canPrepare":false,"ticket":{"id":"t1","version":2,"title":"Printer","status":"open","sourceKind":"general"},"bindings":[]}}"#,
        );
        let workspace = run(http(right_ticket).portal_workspace(Some("t1")))
            .expect("requested portal ticket");
        assert_eq!(workspace.ticket.expect("ticket").id, "t1");
        let wrong_ticket_read = Rec::new(
            200,
            &DETAIL_BODY.replace(r#""row":{"id":"t1""#, r#""row":{"id":"t2""#),
        );
        let err = run(http(wrong_ticket_read).get_ticket("t1"))
            .expect_err("foreign ticket must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        let ticket = run(http(Rec::new(200, DETAIL_BODY)).get_ticket("t1"))
            .expect("requested ticket")
            .expect("ticket present");
        assert_eq!(ticket.id, "t1");
        let portal_body = r#"{"data":{"schemaAvailable":true,"available":true,"canPrepare":true,"ticket":{"id":"t1","version":2,"title":"Cannot print","status":"open","sourceKind":"general"},"bindings":[{"id":"b1","ticketId":"t1","ticketVersion":2,"customerName":"Acme Co","email":"buyer@acme.test","subject":"Printer update","summary":"Reviewing the printer issue.","expiresAt":1800000000000,"status":"draft","version":1,"canApprove":true,"canReject":true,"canRevoke":false,"canRespond":false,"response":null,"acknowledgedAt":null}]}}"#;
        let err = run(http(Rec::new(200, portal_body)).get_portal_binding("b2"))
            .expect_err("foreign portal binding must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        let binding = run(http(Rec::new(200, portal_body)).get_portal_binding("b1"))
            .expect("requested binding")
            .expect("workspace present");
        assert_eq!(binding.bindings.len(), 1);
        assert_eq!(binding.bindings[0].id, "b1");
        let empty = Rec::new(
            200,
            r#"{"data":{"schemaAvailable":true,"available":true,"canPrepare":true,"ticket":null,"bindings":[]}}"#,
        );
        let err = run(http(empty).get_portal_binding("b1"))
            .expect_err("workspace without requested binding must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    }

    #[test]
    fn http_detail_and_context_reject_present_malformed_collections() {
        for body in [
            DETAIL_BODY.replace(r#""recipients":[{"id":"u9","name":"Nia"}]"#, r#""recipients":{"id":"u9"}"#),
            DETAIL_BODY.replace(r#""notes":[]"#, r#""notes":"none""#),
            DETAIL_BODY.replace(r#""slaPolicies":[]"#, r#""slaPolicies":{}"#),
            DETAIL_BODY.replace(
                r#""notes":[]"#,
                r#""notes":[{"id":"n1","version":1,"channel":"phone","occurred_at":"soon","body":"Called"}]"#,
            ),
            format!(
                r#"{{"data":{{"row":{{"id":"t1","title":"Printer down","issue":"Branch printer is down","status":"in_progress","source_kind":"general","version":3}},"managedInFieldService":false,"canWork":true,"recipients":[],"notes":[],"slaPolicies":[],"slaClock":"running"}}}}"#
            ),
        ] {
            let err = run(http(Rec::new(200, &body)).get_ticket_detail("t1"))
                .expect_err("malformed ticket detail must fail");
            assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        }
        for body in [
            r#"{"data":{"now":42,"incidents":[],"slaClock":null}}"#,
            r#"{"data":{"row":"t1","now":42,"incidents":[],"slaClock":null}}"#,
            r#"{"data":{"row":{},"now":42,"incidents":[],"slaClock":null}}"#,
            r#"{"data":{"row":{"id":"t1"},"now":42,"incidents":{},"slaClock":null}}"#,
        ] {
            let err = run(http(Rec::new(200, body)).ticket_context("t1"))
                .expect_err("malformed ticket context must fail");
            assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        }
        for body in [
            INCIDENT_DETAIL_BODY.replace(r#""links":[]"#, r#""links":{}"#),
            INCIDENT_DETAIL_BODY.replace(
                r#""recipients":[{"id":"u9","name":"Nia"}]"#,
                r#""recipients":"none""#,
            ),
            INCIDENT_DETAIL_BODY.replace(r#""candidates":[]"#, r#""candidates":7"#),
        ] {
            let err = run(http(Rec::new(200, &body)).get_incident_detail("inc 1"))
                .expect_err("malformed incident detail must fail");
            assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        }
        let bad_workspace = Rec::new(
            200,
            r#"{"data":{"items":[],"tickets":{},"canManage":true}}"#,
        );
        let err = run(http(bad_workspace).incident_workspace())
            .expect_err("malformed incident workspace must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    }

    const SESSION_DETAIL_BODY: &str = r#"{"data":{"row":{"id":"ses 1","ticket_id":"t1","ticket_version":3,"title":"Printer down","requested_for":"u9","status":"approved","expires_at":1767312000000,"version":2,"canReview":true,"canManage":true,"canApprove":true,"canIssueCapability":false},"capabilities":[{"id":"c1","code":"customer_order_context","status":"active","reason":"View order","issued_by":"u2","version":1}],"history":[{"id":"h1","version":2,"action":"approve","reason":"Confirmed","status":"approved"}]}}"#;

    #[test]
    fn http_session_detail_pins_reply_to_requested_session() {
        let rec = Rec::new(200, SESSION_DETAIL_BODY);
        let port = http(rec.clone());
        let detail = run(port.get_session_detail("ses 1"))
            .expect("session detail")
            .expect("session present");
        assert_eq!(detail.session.id, "ses 1");
        assert_eq!(detail.session.ticket_id, "t1");
        assert_eq!(detail.session.version, 2);
        assert!(detail.session.can_manage);
        assert_eq!(detail.capabilities.len(), 1);
        assert_eq!(detail.capabilities[0].id, "c1");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/support/sessions?id=ses%201"
        );
        let wrong =
            Rec::new(200, &SESSION_DETAIL_BODY.replace(r#""row":{"id":"ses 1""#, r#""row":{"id":"ses 2""#));
        let err = run(http(wrong).get_session_detail("ses 1"))
            .expect_err("foreign session must fail even for its manager");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    }

    #[test]
    fn http_session_detail_rejects_non_array_capabilities_and_history() {
        let bad_caps = Rec::new(
            200,
            &SESSION_DETAIL_BODY.replace(
                r#""capabilities":[{"id":"c1","code":"customer_order_context","status":"active","reason":"View order","issued_by":"u2","version":1}]"#,
                r#""capabilities":{"id":"c1"}"#,
            ),
        );
        let err = run(http(bad_caps).get_session_detail("ses 1"))
            .expect_err("non-array capabilities must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        let bad_history = Rec::new(
            200,
            &SESSION_DETAIL_BODY.replace(
                r#""history":[{"id":"h1","version":2,"action":"approve","reason":"Confirmed","status":"approved"}]"#,
                r#""history":{"id":"h1"}"#,
            ),
        );
        let err = run(http(bad_history).get_session_detail("ses 1"))
            .expect_err("non-array history must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    }

    const REVIEW_BODY: &str = r#"{"data":{"row":{"id":"s1"},"capabilities":[{"id":"c1","code":"customer_order_context","status":"active","reason":"View order","issued_by":"u2","version":1}],"history":[{"id":"h1","session_id":"s1","version":2,"action":"approve","actor_id":"u2","reason":"Confirmed","status":"approved","expires_at":1767312000000,"created_at":1767225600000}],"capabilityHistory":[{"id":"e1","capability_id":"c1","version":1,"action":"issue","actor_id":"u2","reason":"Approved access","status":"active","created_at":1767225600000}]}}"#;

    #[test]
    fn http_session_review_request_and_result() {
        let rec = Rec::new(200, REVIEW_BODY);
        let port = http(rec.clone());
        let review = run(port.get_session_review("s1"))
            .expect("review")
            .expect("session present");
        assert_eq!(review.history.len(), 1);
        assert_eq!(review.history[0].action, "approve");
        assert_eq!(review.history[0].actor_id, "u2");
        assert_eq!(review.history[0].status, "approved");
        assert_eq!(review.history[0].created_at, 1_767_225_600_000);
        assert_eq!(review.capability_history.len(), 1);
        assert_eq!(review.capability_history[0].capability_id, "c1");
        assert_eq!(review.capability_history[0].action, "issue");
        assert_eq!(review.capability_history[0].status, "active");
        assert_eq!(review.capability_history[0].actor_id, "u2");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/support/sessions?id=s1"
        );
    }

    #[test]
    fn http_session_review_without_events_is_empty() {
        let rec = Rec::new(200, r#"{"data":{"row":{"id":"s1"}}}"#);
        let port = http(rec);
        let review = run(port.get_session_review("s1"))
            .expect("review")
            .expect("session present");
        assert!(review.history.is_empty());
        assert!(review.capability_history.is_empty());
    }

    #[test]
    fn http_session_review_rejects_mismatched_and_malformed_rows() {
        let wrong = Rec::new(200, r#"{"data":{"row":{"id":"s2"},"history":[]}}"#);
        let err = run(http(wrong).get_session_review("s1")).expect_err("row mismatch must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        let bad_action = Rec::new(
            200,
            r#"{"data":{"row":{"id":"s1"},"capabilityHistory":[{"id":"e1","capability_id":"c1","version":1,"action":"grant","actor_id":"u2","reason":"Access","status":"active","created_at":1}]}}"#,
        );
        let err =
            run(http(bad_action).get_session_review("s1")).expect_err("bad action must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        let bad_shape = Rec::new(
            200,
            r#"{"data":{"row":{"id":"s1"},"capabilityHistory":{"id":"e1"}}}"#,
        );
        let err =
            run(http(bad_shape).get_session_review("s1")).expect_err("bad shape must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    }

    #[test]
    fn http_session_review_validation_stays_local() {
        let rec = Rec::new(200, REVIEW_BODY);
        let port = http(rec.clone());
        let err = run(port.get_session_review("")).expect_err("empty id must fail");
        assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
        let long = "a".repeat(201);
        let err = run(port.get_session_review(&long)).expect_err("long id must fail");
        assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_session_review_not_found_is_none() {
        let port = http(Rec::new(
            404,
            r#"{"error":{"code":"SUPPORT_SESSION_NOT_FOUND","message":"Support session not found in this scope."}}"#,
        ));
        assert_eq!(run(port.get_session_review("s9")).expect("read"), None);
    }

    #[test]
    fn session_review_fails_closed_without_http_port() {
        let bare = Bare;
        let err = run(bare.get_session_review("s1")).expect_err("review must fail closed");
        assert_eq!(
            err,
            SupportError::Unavailable(
                "support session review is unavailable in this port".to_owned()
            )
        );
    }

    const SESSION_CONTEXT_BODY: &str = r#"{"data":{"row":{"id":"s1"},"context":{"session_id":"s1","expires_at":1767312000000,"ticket_id":"t1","title":"Printer down","ticket_status":"in_progress","order_id":"o1","order_number":"SO-9","order_kind":"sales","order_state":"confirmed","due_date":"2026-01-10","currency_code":"THB","evidence":[{"id":"a1","original_name":"photo.png","media_type":"image/png","bytes":2048,"checksum_sha256":"abc123","created_at":1767225600000}]}}}"#;

    #[test]
    fn http_session_context_request_and_result() {
        let rec = Rec::new(200, SESSION_CONTEXT_BODY);
        let port = http(rec.clone());
        let context = run(port.get_session_context("s1"))
            .expect("context")
            .expect("context granted");
        assert_eq!(context.session_id, "s1");
        assert_eq!(context.ticket_id, "t1");
        assert_eq!(context.ticket_status, "in_progress");
        assert_eq!(context.order_number, "SO-9");
        assert_eq!(context.order_kind, "sales");
        assert_eq!(context.order_state, "confirmed");
        assert_eq!(context.due_date, "2026-01-10");
        assert_eq!(context.currency_code, "THB");
        assert_eq!(context.expires_at, 1_767_312_000_000);
        assert_eq!(context.evidence.len(), 1);
        assert_eq!(context.evidence[0].id, "a1");
        assert_eq!(context.evidence[0].original_name, "photo.png");
        assert_eq!(context.evidence[0].bytes, 2048);
        assert_eq!(context.evidence[0].checksum_sha256, "abc123");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/support/sessions?id=s1"
        );
    }

    #[test]
    fn http_session_context_without_grant_is_none() {
        for body in [
            r#"{"data":{"row":{"id":"s1"},"context":null}}"#,
            r#"{"data":{"row":{"id":"s1"}}}"#,
        ] {
            let port = http(Rec::new(200, body));
            assert_eq!(run(port.get_session_context("s1")).expect("read"), None);
        }
    }

    #[test]
    fn http_session_context_rejects_mismatched_and_malformed_rows() {
        let wrong = Rec::new(
            200,
            r#"{"data":{"row":{"id":"s1"},"context":{"session_id":"s2","expires_at":1,"ticket_id":"t1","ticket_status":"open","order_id":"o1"}}}"#,
        );
        let err =
            run(http(wrong).get_session_context("s1")).expect_err("session mismatch must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        let bad_evidence = Rec::new(
            200,
            r#"{"data":{"row":{"id":"s1"},"context":{"session_id":"s1","expires_at":1,"ticket_id":"t1","ticket_status":"open","order_id":"o1","evidence":[{"id":"a1","original_name":"x.png"}]}}}"#,
        );
        let err =
            run(http(bad_evidence).get_session_context("s1")).expect_err("bad evidence must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        let bad_shape = Rec::new(
            200,
            r#"{"data":{"row":{"id":"s1"},"context":{"session_id":"s1","expires_at":1,"ticket_id":"t1","ticket_status":"open","order_id":"o1","evidence":{"id":"a1"}}}}"#,
        );
        let err = run(http(bad_shape).get_session_context("s1")).expect_err("bad shape must fail");
        assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
    }

    #[test]
    fn http_session_context_validation_stays_local() {
        let rec = Rec::new(200, SESSION_CONTEXT_BODY);
        let port = http(rec.clone());
        let err = run(port.get_session_context("")).expect_err("empty id must fail");
        assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
        let long = "a".repeat(201);
        let err = run(port.get_session_context(&long)).expect_err("long id must fail");
        assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_session_context_not_found_is_none() {
        let port = http(Rec::new(
            404,
            r#"{"error":{"code":"SUPPORT_SESSION_NOT_FOUND","message":"Support session not found in this scope."}}"#,
        ));
        assert_eq!(run(port.get_session_context("s9")).expect("read"), None);
    }

    #[test]
    fn session_context_fails_closed_without_http_port() {
        let bare = Bare;
        let err = run(bare.get_session_context("s1")).expect_err("context must fail closed");
        assert_eq!(
            err,
            SupportError::Unavailable(
                "support session context is unavailable in this port".to_owned()
            )
        );
    }

    #[test]
    fn sla_policy_reads_fail_closed_without_http_port() {
        let bare = Bare;
        let err = run(bare.get_sla_policy("support-policy-1")).expect_err("detail must fail closed");
        assert_eq!(
            err,
            SupportError::Unavailable("SLA policy detail is unavailable in this port".to_owned())
        );
        let err = run(bare.sla_policy_work()).expect_err("work must fail closed");
        assert_eq!(
            err,
            SupportError::Unavailable("SLA policy work is unavailable in this port".to_owned())
        );
    }

    const TEAM_REVISIONS_BODY: &str = r##"{"data":{"owner":true,"categories":[],"nodes":[],"members":[],"teams":[{"id":"team1","name":"Helpdesk","active":1,"version":3,"configuration_json":"{}","members":[],"coverage":[],"history":[{"version":3,"configuration_json":"{\"name\":\"Helpdesk\",\"active\":true,\"expectedVersion\":3,\"members\":[{\"userId\":\"u1\",\"responsibility\":\"lead\"},{\"userId\":\"u2\",\"responsibility\":\"member\"}],\"coverage\":[{\"category\":\"it\",\"scopeKind\":\"holding\",\"scopeNodeId\":\"co1\"}]}","actor_id":"owner1","created_at":1793757600000},{"version":2,"configuration_json":"","actor_id":"owner1","created_at":1793757000000}]},{"id":"team2","name":"Field crew","active":1,"version":1,"configuration_json":"{}","members":[],"coverage":[]}]}}"##;

    #[test]
    fn http_service_team_revisions_request_and_result() {
        let rec = Rec::new(200, TEAM_REVISIONS_BODY);
        let port = http(rec.clone());
        let revisions = run(port.service_team_revisions("team1"))
            .expect("revisions")
            .expect("team present");
        assert_eq!(revisions.len(), 2);
        assert_eq!(revisions[0].version, 3);
        assert_eq!(revisions[0].actor_id, "owner1");
        assert_eq!(revisions[0].created_at, 1_793_757_600_000);
        assert_eq!(revisions[0].members, 2);
        assert_eq!(revisions[0].coverage, 1);
        assert_eq!(revisions[1].version, 2);
        assert_eq!(revisions[1].members, 0);
        assert_eq!(revisions[1].coverage, 0);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/service-teams"
        );
    }

    #[test]
    fn http_service_team_revisions_unknown_team_and_missing_history() {
        let rec = Rec::new(200, TEAM_REVISIONS_BODY);
        let port = http(rec.clone());
        assert_eq!(run(port.service_team_revisions("gone")).expect("absent"), None);
        let rec = Rec::new(200, TEAM_REVISIONS_BODY);
        let port = http(rec.clone());
        let revisions = run(port.service_team_revisions("team2"))
            .expect("revisions")
            .expect("team present");
        assert!(revisions.is_empty());
    }

    #[test]
    fn http_service_team_revisions_reject_malformed_rows() {
        let bodies = [
            r##"{"data":{"teams":[{"id":"team1","history":[{"version":0,"configuration_json":"{}","actor_id":"owner1","created_at":1}]}]}}"##,
            r##"{"data":{"teams":[{"id":"team1","history":[{"version":1,"configuration_json":"{}","actor_id":"","created_at":1}]}]}}"##,
            r##"{"data":{"teams":[{"id":"team1","history":[{"version":1,"configuration_json":"not-json","actor_id":"owner1","created_at":1}]}]}}"##,
            r##"{"data":{"teams":[{"id":"team1","history":"none"}]}}"##,
        ];
        for body in bodies {
            let rec = Rec::new(200, body);
            let port = http(rec.clone());
            let err = run(port.service_team_revisions("team1"))
                .expect_err("malformed revision must fail");
            assert!(matches!(err, SupportError::Unavailable(_)), "{err:?} for {body}");
        }
    }

    #[test]
    fn http_service_team_revisions_validation_stays_local() {
        for bad in ["", "   ", "team\n1"] {
            let rec = Rec::new(200, TEAM_REVISIONS_BODY);
            let port = http(rec.clone());
            let err = run(port.service_team_revisions(bad)).expect_err("bad id must fail");
            assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
            assert!(rec.calls().is_empty());
        }
    }

    #[test]
    fn http_service_team_preview_rejects_stale_versions() {
        let input = ServiceTeamInput {
            name: "Helpdesk".to_owned(),
            active: true,
            expected_version: 3,
            members: vec![TeamHandler {
                user_id: "u1".to_owned(),
                responsibility: "lead".to_owned(),
            }],
            coverage: vec![TeamCoverageRow {
                category: "it".to_owned(),
                scope_kind: "holding".to_owned(),
                scope_node_id: "co1".to_owned(),
            }],
        };
        for (id, body) in [
            (
                Some("team1"),
                r#"{"data":{"previousVersion":2,"newVersion":3,"warnings":[],"effect":"stale"}}"#,
            ),
            (
                Some("team1"),
                r#"{"data":{"previousVersion":3,"newVersion":5,"warnings":[],"effect":"stale"}}"#,
            ),
            (
                None,
                r#"{"data":{"previousVersion":3,"newVersion":4,"warnings":[],"effect":"stale"}}"#,
            ),
        ] {
            let port = http(Rec::new(200, body));
            let err = run(port.preview_service_team(id, &input))
                .expect_err("stale preview must fail");
            assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        }
        let port = http(Rec::new(
            200,
            r#"{"data":{"previousVersion":3,"newVersion":4,"warnings":[],"effect":"ok"}}"#,
        ));
        let preview = run(port.preview_service_team(Some("team1"), &input)).expect("fresh preview");
        assert_eq!(preview.previous_version, 3);
        assert_eq!(preview.new_version, 4);
        let port = http(Rec::new(
            200,
            r#"{"data":{"previousVersion":0,"newVersion":1,"warnings":[],"effect":"ok"}}"#,
        ));
        let preview = run(port.preview_service_team(None, &input)).expect("create preview");
        assert_eq!(preview.previous_version, 0);
        assert_eq!(preview.new_version, 1);
    }

    #[test]
    fn service_team_revisions_fail_closed_without_http_port() {
        let bare = Bare;
        let err = run(bare.service_team_revisions("team1")).expect_err("revisions must fail closed");
        assert_eq!(
            err,
            SupportError::Unavailable(
                "service team revisions are unavailable in this port".to_owned()
            )
        );
    }

    const SOURCE_LINK_BODY: &str = r#"{"data":{"row":{"id":"t1","source_kind":"pos_sale","source_record_json":"{\"kind\":\"pos_sale\",\"id\":\"sale-9\",\"version\":3,\"companyId\":\"co1\"}"},"managedInFieldService":false}}"#;

    const SOURCE_LINK_OBJECT_BODY: &str = r#"{"data":{"row":{"id":"t1","source_kind":"asset","source_record_json":{"kind":"asset","id":"asset-2","version":1,"companyId":"co1"}},"managedInFieldService":false}}"#;

    #[test]
    fn http_ticket_source_link_request_and_result() {
        let rec = Rec::new(200, SOURCE_LINK_BODY);
        let port = http(rec.clone());
        let link = run(port.ticket_source_link("t1"))
            .expect("source link")
            .expect("linked source present");
        assert_eq!(link.kind, "pos_sale");
        assert_eq!(link.id, "sale-9");
        assert_eq!(link.version, 3);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/support?id=t1"
        );
    }

    #[test]
    fn http_ticket_source_link_object_shape() {
        let port = http(Rec::new(200, SOURCE_LINK_OBJECT_BODY));
        let link = run(port.ticket_source_link("t1"))
            .expect("source link")
            .expect("linked source present");
        assert_eq!(link.kind, "asset");
        assert_eq!(link.id, "asset-2");
        assert_eq!(link.version, 1);
    }

    #[test]
    fn http_ticket_source_link_without_source_is_none() {
        for body in [
            r#"{"data":{"row":{"id":"t1","source_kind":"general","source_record_json":null},"managedInFieldService":false}}"#,
            r#"{"data":{"row":{"id":"t1","source_kind":"sales_order"},"managedInFieldService":false}}"#,
        ] {
            let port = http(Rec::new(200, body));
            assert_eq!(run(port.ticket_source_link("t1")).expect("read"), None);
        }
    }

    #[test]
    fn http_ticket_source_link_rejects_malformed_rows() {
        for body in [
            r#"{"data":{"row":{"id":"t1","source_record_json":"{\"kind\":\"order\",\"id\":\"o1\",\"version\":1}"},"managedInFieldService":false}}"#,
            r#"{"data":{"row":{"id":"t1","source_record_json":"{\"kind\":\"asset\",\"id\":\"\",\"version\":1}"},"managedInFieldService":false}}"#,
            r#"{"data":{"row":{"id":"t1","source_record_json":"{\"kind\":\"asset\",\"id\":\"a1\",\"version\":0}"},"managedInFieldService":false}}"#,
            r#"{"data":{"row":{"id":"t1","source_record_json":"not json"},"managedInFieldService":false}}"#,
            r#"{"data":{"row":{"id":"t1","source_record_json":7},"managedInFieldService":false}}"#,
            r#"{"data":{"managedInFieldService":false}}"#,
        ] {
            let port = http(Rec::new(200, body));
            let err = run(port.ticket_source_link("t1")).expect_err("malformed must fail");
            assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        }
    }

    #[test]
    fn http_ticket_source_link_validation_stays_local() {
        let rec = Rec::new(200, SOURCE_LINK_BODY);
        let port = http(rec.clone());
        let err = run(port.ticket_source_link("")).expect_err("empty id must fail");
        assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_ticket_source_link_not_found_is_none() {
        let port = http(Rec::new(
            404,
            r#"{"error":{"code":"SUPPORT_TICKET_NOT_FOUND","message":"Support ticket not found in this scope."}}"#,
        ));
        assert_eq!(run(port.ticket_source_link("t9")).expect("read"), None);
        let denied = http(Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
        ));
        let err = run(denied.ticket_source_link("t9")).expect_err("denied must fail");
        assert!(matches!(err, SupportError::Denied(_)), "{err:?}");
    }

    #[test]
    fn ticket_source_link_fails_closed_without_http_port() {
        let bare = Bare;
        let err = run(bare.ticket_source_link("t1")).expect_err("source link must fail closed");
        assert_eq!(
            err,
            SupportError::Unavailable(
                "linked source record is unavailable in this port".to_owned()
            )
        );
    }

    const CUSTOMER_PORTAL_BODY: &str = r#"{"data":{"schemaAvailable":true,"contextKey":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","items":[{"id":"pb1","ticketId":"t1","subject":"Printer updates","summary":"Printer is down on floor 3","customerName":"Acme Co","version":2,"expiresAt":1767225600000,"response":{"id":"resp1","version":1,"message":"We replaced the fuser.","publishedAt":1767225600000},"acknowledgedAt":null,"sharedFiles":[{"linkId":"link1","label":"Printer photo","previewAvailable":true}]}]}}"#;

    fn ack_input() -> PortalAcknowledge {
        PortalAcknowledge {
            expected_binding_version: 2,
            response_id: "resp1".to_owned(),
            response_version: 1,
            note: "Thanks".to_owned(),
        }
    }

    #[test]
    fn http_customer_portal_request_and_result() {
        let rec = Rec::new(200, CUSTOMER_PORTAL_BODY);
        let port = http(rec.clone());
        let workspace = run(port.customer_portal_workspace()).expect("customer portal");
        assert!(workspace.schema_available);
        assert_eq!(workspace.items.len(), 1);
        let item = &workspace.items[0];
        assert_eq!(item.id, "pb1");
        assert_eq!(item.ticket_id, "t1");
        assert_eq!(item.version, 2);
        assert_eq!(item.response.as_ref().expect("response").message, "We replaced the fuser.");
        assert_eq!(item.acknowledged_at, None);
        assert_eq!(item.shared_files.len(), 1);
        assert_eq!(item.shared_files[0].label, "Printer photo");
        assert!(item.shared_files[0].preview_available);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/customer-portal/acme/tickets"
        );
        assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
        assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
    }

    #[test]
    fn http_customer_portal_without_shared_files_and_response() {
        let port = http(Rec::new(
            200,
            r#"{"data":{"schemaAvailable":true,"contextKey":"ctx-1","items":[{"id":"pb2","ticketId":"t2","subject":"VPN","summary":"Slow","customerName":"Beta","version":1,"expiresAt":1767225600000,"response":null,"acknowledgedAt":null}]}}"#,
        ));
        let workspace = run(port.customer_portal_workspace()).expect("customer portal");
        assert!(workspace.items[0].shared_files.is_empty());
        assert_eq!(workspace.items[0].response, None);
    }

    #[test]
    fn http_customer_portal_rejects_malformed_rows() {
        for body in [
            r#"{"data":{"schemaAvailable":true,"contextKey":"ctx","items":[{"id":"pb1","ticketId":"t1","subject":"S","summary":"Sum","customerName":"C","version":0,"expiresAt":10,"response":null,"acknowledgedAt":null,"sharedFiles":[]}]}}"#,
            r#"{"data":{"schemaAvailable":true,"contextKey":"ctx","items":[{"id":"pb1","ticketId":"t1","subject":"S","summary":"Sum","customerName":"C","version":1,"expiresAt":-1,"response":null,"acknowledgedAt":null,"sharedFiles":[]}]}}"#,
            r#"{"data":{"schemaAvailable":true,"contextKey":"ctx","items":[{"id":"","ticketId":"t1","subject":"S","summary":"Sum","customerName":"C","version":1,"expiresAt":10,"response":null,"acknowledgedAt":null,"sharedFiles":[]}]}}"#,
            r#"{"data":{"schemaAvailable":true,"contextKey":"ctx","items":[{"id":"pb1","ticketId":"t1","subject":"S","summary":"Sum","customerName":"C","version":1,"expiresAt":10,"response":null,"acknowledgedAt":-5,"sharedFiles":[]}]}}"#,
            r#"{"data":{"schemaAvailable":true,"contextKey":"ctx","items":[{"id":"pb1","ticketId":"t1","subject":"S","summary":"Sum","customerName":"C","version":1,"expiresAt":10,"response":null,"acknowledgedAt":null,"sharedFiles":[{"linkId":"l1","label":"Photo","previewAvailable":false}]}]}}"#,
            r#"{"data":{"schemaAvailable":true,"contextKey":"ctx","items":[{"id":"pb1","ticketId":"t1","subject":"S","summary":"Sum","customerName":"C","version":1,"expiresAt":10,"response":null,"acknowledgedAt":null,"sharedFiles":"no"}]}}"#,
            r#"{"data":{"schemaAvailable":true,"items":[]}}"#,
        ] {
            let port = http(Rec::new(200, body));
            let err = run(port.customer_portal_workspace()).expect_err("malformed must fail");
            assert!(matches!(err, SupportError::Unavailable(_)), "{err:?} for {body}");
        }
    }

    #[test]
    fn http_customer_portal_denied_and_unauthorized_stay_typed() {
        let denied = http(Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
        ));
        let err = run(denied.customer_portal_workspace()).expect_err("denied must fail");
        assert!(matches!(err, SupportError::Denied(_)), "{err:?}");
        let anonymous = http(Rec::new(
            401,
            r#"{"error":{"code":"UNAUTHORIZED","message":"Sign in"}}"#,
        ));
        let err = run(anonymous.customer_portal_workspace()).expect_err("unauthorized must fail");
        assert_eq!(err, SupportError::Unauthorized);
    }

    #[test]
    fn http_auth_codes_map_unauthorized_on_any_status() {
        for (status, code) in [
            (401, "UNAUTHENTICATED"),
            (403, "AUTH_REQUIRED"),
            (409, "SESSION_EXPIRED"),
            (503, "SESSION_REVOKED"),
        ] {
            let body = format!(r#"{{"error":{{"code":"{code}","message":"Sign in"}}}}"#);
            let port = http(Rec::new(status, &body));
            let err = run(port.ticket_workspace()).expect_err("expired session must fail");
            assert_eq!(err, SupportError::Unauthorized, "{status} {code}");
        }
        let port = http(Rec::new(
            409,
            r#"{"error":{"code":"VERSION_CONFLICT","message":"Stale version."}}"#,
        ));
        let err = run(port.ticket_workspace()).expect_err("conflict must fail");
        assert_eq!(err, SupportError::Conflict("Stale version.".to_owned()));
        let port = http(Rec::new(
            503,
            r#"{"error":{"code":"SESSION_EXPIRED","message":"Sign in"}}"#,
        ));
        let err = run(port.acknowledge_customer_portal_with_key(
            "pb1",
            &ack_input(),
            "support-customer-ack-001",
        ))
        .expect_err("expired session must fail");
        assert_eq!(err, SupportError::Unauthorized);
    }

    const ACK_BODY: &str = r#"{"data":{"id":"support-portal-ack-support-customer-ack-001","bindingId":"pb1","responseId":"resp1","responseVersion":1,"status":"acknowledged","createdAt":1767225600000}}"#;

    #[test]
    fn http_ack_customer_portal_request_and_result() {
        let rec = Rec::new(200, ACK_BODY);
        let port = http(rec.clone());
        let result = run(
            port.acknowledge_customer_portal_with_key(
                "pb1",
                &ack_input(),
                "support-customer-ack-001",
            ),
        )
        .expect("ack result");
        assert_eq!(result.binding_id, "pb1");
        assert_eq!(result.response_id, "resp1");
        assert_eq!(result.response_version, 1);
        assert_eq!(result.status, "acknowledged");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/customer-portal/acme/tickets/pb1/acknowledgements"
        );
        assert!(calls[0].0.starts_with("POST {"), "{}", calls[0].0);
        for needle in [
            "\"expectedBindingVersion\":2",
            "\"responseId\":\"resp1\"",
            "\"responseVersion\":1",
            "\"note\":\"Thanks\"",
        ] {
            assert!(calls[0].0.contains(needle), "missing {needle} in {}", calls[0].0);
        }
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("support-customer-ack-001")
        );
        assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
    }

    #[test]
    fn http_ack_customer_portal_rejects_mismatched_reply() {
        for body in [
            r#"{"data":{"id":"support-portal-ack-support-customer-ack-001","bindingId":"pb9","responseId":"resp1","responseVersion":1,"status":"acknowledged","createdAt":10}}"#,
            r#"{"data":{"id":"support-portal-ack-support-customer-ack-001","bindingId":"pb1","responseId":"resp1","responseVersion":2,"status":"acknowledged","createdAt":10}}"#,
            r#"{"data":{"id":"support-portal-ack-support-customer-ack-001","bindingId":"pb1","responseId":"resp1","responseVersion":1,"status":"published","createdAt":10}}"#,
            r#"{"data":{"id":"other","bindingId":"pb1","responseId":"resp1","responseVersion":1,"status":"acknowledged","createdAt":10}}"#,
        ] {
            let port = http(Rec::new(200, body));
            let err = run(
                port.acknowledge_customer_portal_with_key(
                    "pb1",
                    &ack_input(),
                    "support-customer-ack-001",
                ),
            )
            .expect_err("mismatched ack must fail");
            assert!(matches!(err, SupportError::Unavailable(_)), "{err:?}");
        }
    }

    #[test]
    fn http_ack_customer_portal_validation_stays_local() {
        let long_note = "x".repeat(501);
        let cases: Vec<(&str, PortalAcknowledge, &str)> = vec![
            ("", ack_input(), "support-customer-ack-001"),
            ("pb\n1", ack_input(), "support-customer-ack-001"),
            ("pb1", ack_input(), ""),
            ("pb1", PortalAcknowledge { response_version: 0, ..ack_input() }, "support-customer-ack-001"),
            ("pb1", PortalAcknowledge { response_id: "  ".to_owned(), ..ack_input() }, "support-customer-ack-001"),
            ("pb1", PortalAcknowledge { note: long_note, ..ack_input() }, "support-customer-ack-001"),
        ];
        for (binding, input, key) in cases {
            let rec = Rec::new(200, ACK_BODY);
            let port = http(rec.clone());
            let err = run(port.acknowledge_customer_portal_with_key(binding, &input, key))
                .expect_err("bad ack must fail locally");
            assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
            assert!(rec.calls().is_empty());
        }
    }

    #[test]
    fn customer_portal_fails_closed_without_http_port() {
        let bare = Bare;
        let err = run(bare.customer_portal_workspace()).expect_err("workspace must fail closed");
        assert_eq!(
            err,
            SupportError::Unavailable("customer portal is unavailable in this port".to_owned())
        );
        let err = run(
            bare.acknowledge_customer_portal_with_key("pb1", &ack_input(), "support-customer-ack-001"),
        )
        .expect_err("ack must fail closed");
        assert_eq!(
            err,
            SupportError::Unavailable(
                "customer acknowledgements with a held key are unavailable in this port".to_owned()
            )
        );
        let err = run(bare.acknowledge_customer_portal_with_key("pb1", &ack_input(), ""))
            .expect_err("bad key must fail");
        assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
    }

    fn desk_input() -> CreateDeskRequest {
        CreateDeskRequest {
            kind: "purchase".to_owned(),
            category: "purchasing".to_owned(),
            title: "  Laptops  ".to_owned(),
            description: "Two laptops".to_owned(),
            location: "Bangkok office".to_owned(),
            impact: "normal".to_owned(),
            branch_id: Some(" bkk ".to_owned()),
            department_id: None,
            needed_date: "2026-12-30".to_owned(),
            currency: "THB".to_owned(),
            items: vec![DeskRequestItem {
                description: "Laptop".to_owned(),
                quantity: "2".to_owned(),
                unit: "each".to_owned(),
                estimated_cost: "900.00".to_owned(),
            }],
            parent_request_id: None,
        }
    }

    #[test]
    fn desk_request_body_matches_server_wire_and_bounds() {
        let body = desk_request_body(&desk_input()).expect("body");
        let value: Value = serde_json::from_str(&body).expect("json");
        assert_eq!(value["kind"], "purchase");
        assert_eq!(value["title"], "Laptops");
        assert_eq!(value["branchId"], "bkk");
        assert_eq!(value["expectedVersion"], 1);
        assert!(value.get("departmentId").is_none());
        assert!(value.get("parentRequestId").is_none());
        assert_eq!(value["items"][0]["estimatedCost"], "900.00");
        let mut bad = desk_input();
        bad.currency = "thb".to_owned();
        assert!(matches!(
            desk_request_body(&bad),
            Err(SupportError::Invalid(_))
        ));
        let mut bad = desk_input();
        bad.items[0].quantity = "1.0001".to_owned();
        assert!(desk_request_body(&bad).is_err());
        let mut bad = desk_input();
        bad.kind = "ticket".to_owned();
        assert!(desk_request_body(&bad).is_err());
        let mut bad = desk_input();
        bad.needed_date = "2026-13-01".to_owned();
        assert!(desk_request_body(&bad).is_err());
    }

    #[test]
    fn http_desk_request_create_posts_with_key_and_parses_state() {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"request-1","version":1,"state":"draft"},"context":{}}"#,
        );
        let port = http(rec.clone());
        let done = run(port.create_desk_request_with_key(&desk_input(), "support-desk-req-001"))
            .expect("create");
        assert_eq!(done.id, "request-1");
        assert_eq!(done.state, "draft");
        assert_eq!(done.version, 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/requests"
        );
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("support-desk-req-001")
        );
        assert!(calls[0].0.contains("\"expectedVersion\":1"));
    }

    #[test]
    fn http_desk_request_detail_and_submit_action_round_trip() {
        let rec = Rec::new(
            200,
            r#"{"data":{"request":{"id":"req-9","kind":"service","state":"draft","version":1,"title":"Fix pump"},"actions":["edit","submit","cancel"]},"context":{}}"#,
        );
        let port = http(rec.clone());
        let detail = run(port.get_desk_request_detail("req-9"))
            .expect("detail")
            .expect("row");
        assert_eq!(detail.id, "req-9");
        assert_eq!(detail.kind, "service");
        assert_eq!(detail.state, "draft");
        assert_eq!(detail.version, 1);
        assert_eq!(detail.title, "Fix pump");
        assert_eq!(detail.actions, vec!["edit", "submit", "cancel"]);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/requests/req-9"
        );
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"req-9","state":"awaiting_approval","version":2},"context":{}}"#,
        );
        let port = http(rec.clone());
        let done = run(port.act_desk_request_with_key(
            "req-9",
            "submit",
            1,
            "",
            "",
            "",
            "support-desk-act-001",
        ))
        .expect("submit");
        assert_eq!(done.id, "req-9");
        assert_eq!(done.state, "awaiting_approval");
        assert_eq!(done.version, 2);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/requests/req-9/actions"
        );
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("support-desk-act-001")
        );
        assert!(calls[0].0.contains(r#""action":"submit""#), "{}", calls[0].0);
        assert!(
            calls[0].0.contains(r#""expectedVersion":1"#),
            "{}",
            calls[0].0
        );
        assert!(!calls[0].0.contains("assigneeUserId"), "{}", calls[0].0);
        assert!(!calls[0].0.contains("purchaseOrderId"), "{}", calls[0].0);
        let missing = Rec::new(
            404,
            r#"{"error":{"code":"REQUEST_NOT_FOUND","message":"gone"}}"#,
        );
        let port = http(missing);
        assert!(run(port.get_desk_request_detail("req-9"))
            .expect("none")
            .is_none());
        let bad = http(Rec::new(
            200,
            r#"{"data":{"request":{"id":"req-9","kind":"service","state":"draft","version":1,"title":"Fix pump"},"actions":"submit"},"context":{}}"#,
        ));
        assert!(matches!(
            run(bad.get_desk_request_detail("req-9")),
            Err(SupportError::Unavailable(_))
        ));
        let rec = Rec::new(
            200,
            r#"{"data":{"request":{"id":"req-9","kind":"service","state":"draft","version":1,"title":"Fix pump"},"actions":["submit"]},"context":{}}"#,
        );
        let port = http(rec.clone());
        let err = run(port.act_desk_request_with_key("req-9", "submit", 1, "", "", "", ""))
            .expect_err("bad key must fail");
        assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_desk_request_assign_posts_handler_and_resolve_requires_receipt() {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"req-9","state":"queued","version":2},"context":{}}"#,
        );
        let port = http(rec.clone());
        let assigned = run(port.act_desk_request_with_key(
            "req-9",
            "assign",
            1,
            "",
            " user-1 ",
            "",
            "support-desk-act-002",
        ))
        .expect("assign");
        assert_eq!(assigned.id, "req-9");
        assert_eq!(assigned.state, "queued");
        assert_eq!(assigned.version, 2);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/requests/req-9/actions"
        );
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("support-desk-act-002")
        );
        assert!(
            calls[0].0.contains(r#""assigneeUserId":"user-1""#),
            "{}",
            calls[0].0
        );
        assert!(!calls[0].0.contains("purchaseOrderId"), "{}", calls[0].0);
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"req-9","state":"queued","version":2},"context":{}}"#,
        );
        let port = http(rec.clone());
        let err = run(port.act_desk_request_with_key(
            "req-9",
            "assign",
            1,
            "",
            "  ",
            "",
            "support-desk-act-003",
        ))
        .expect_err("assign without handler must fail");
        assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
        assert!(rec.calls().is_empty());
        let stale = Rec::new(
            200,
            r#"{"data":{"id":"req-9","state":"queued","version":1},"context":{}}"#,
        );
        let err = run(http(stale).act_desk_request_with_key(
            "req-9",
            "assign",
            1,
            "",
            "user-1",
            "",
            "support-desk-act-002",
        ))
        .expect_err("stale assign receipt");
        assert!(matches!(err, SupportError::Unavailable(_)));
        for state in ["resolved", "fulfilled"] {
            let body = format!(
                r#"{{"data":{{"id":"req-9","state":"{state}","version":2}},"context":{{}}}}"#
            );
            let rec = Rec::new(200, &body);
            let port = http(rec.clone());
            let done = run(port.act_desk_request_with_key(
                "req-9",
                "resolve",
                1,
                " pump replaced ",
                "user-ignored",
                "",
                "support-desk-act-004",
            ))
            .expect("resolve");
            assert_eq!(done.state, state);
            let calls = rec.calls();
            assert_eq!(calls.len(), 1);
            assert!(
                !calls[0].0.contains("assigneeUserId"),
                "{}",
                calls[0].0
            );
            assert!(
                calls[0].0.contains(r#""note":"pump replaced""#),
                "{}",
                calls[0].0
            );
        }
        let plain = Rec::new(
            200,
            r#"{"data":{"id":"req-9","state":"in_progress","version":2},"context":{}}"#,
        );
        let err = run(http(plain).act_desk_request_with_key(
            "req-9",
            "resolve",
            1,
            "pump replaced",
            "",
            "",
            "support-desk-act-004",
        ))
        .expect_err("unresolved receipt must fail");
        assert!(matches!(err, SupportError::Unavailable(_)));
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"req-9","state":"resolved","version":2},"context":{}}"#,
        );
        let port = http(rec.clone());
        let err = run(port.act_desk_request_with_key(
            "req-9",
            "resolve",
            1,
            " x ",
            "",
            "",
            "support-desk-act-004",
        ))
        .expect_err("resolve without a note must fail locally");
        assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_desk_request_link_order_posts_purchase_order() {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"req-9","state":"in_progress","version":3},"context":{}}"#,
        );
        let port = http(rec.clone());
        let linked = run(port.act_desk_request_with_key(
            "req-9",
            "link-order",
            2,
            " ",
            "",
            " order-7 ",
            "support-desk-act-005",
        ))
        .expect("link order");
        assert_eq!(linked.state, "in_progress");
        assert_eq!(linked.version, 3);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(
            calls[0].0.contains(r#""purchaseOrderId":"order-7""#),
            "{}",
            calls[0].0
        );
        assert!(!calls[0].0.contains("assigneeUserId"), "{}", calls[0].0);
        let err = run(port.act_desk_request_with_key(
            "req-9",
            "link-order",
            2,
            "",
            "",
            " ",
            "support-desk-act-006",
        ))
        .expect_err("link order needs an order");
        assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
        assert_eq!(rec.calls().len(), 1);
    }

    #[test]
    fn http_desk_request_detail_reads_deduped_handlers() {
        let body = r#"{"data":{"request":{"id":"req-9","kind":"service","state":"queued","version":1,"title":"Fix pump"},"actions":["assign"],"handlers":[{"user_id":"user-1","responsibility":"lead","name":"Ada"},{"user_id":"user-1","responsibility":"lead","name":"Ada"},{"user_id":"user-2","responsibility":"member","name":"Ben"}]},"context":{}}"#;
        let detail = run(http(Rec::new(200, body)).get_desk_request_detail("req-9"))
            .expect("detail")
            .expect("row");
        assert_eq!(detail.handlers.len(), 2);
        assert_eq!(detail.handlers[0].user_id, "user-1");
        assert_eq!(detail.handlers[0].name, "Ada");
        assert_eq!(detail.handlers[1].user_id, "user-2");
        let absent = run(http(Rec::new(
            200,
            r#"{"data":{"request":{"id":"req-9","kind":"service","state":"draft","version":1,"title":"Fix pump"},"actions":["submit"]},"context":{}}"#,
        ))
        .get_desk_request_detail("req-9"))
        .expect("detail")
        .expect("row");
        assert!(absent.handlers.is_empty());
        let detail_with = |handlers: &str| {
            http(Rec::new(
                200,
                &format!(
                    r#"{{"data":{{"request":{{"id":"req-9","kind":"service","state":"queued","version":1,"title":"Fix pump"}},"actions":["assign"],"handlers":{handlers}}},"context":{{}}}}"#
                ),
            ))
        };
        for bad in [
            r#""Ada""#,
            r#"[{"user_id":"user-1","name":" "}]"#,
            r#"[{"user_id":" ","name":"Ada"}]"#,
            r#"[{"name":"Ada"}]"#,
        ] {
            assert!(matches!(
                run(detail_with(bad).get_desk_request_detail("req-9")),
                Err(SupportError::Unavailable(_))
            ));
        }
    }

    #[test]
    fn http_desk_request_reject_requires_note_and_rejected_receipt() {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"req-9","state":"rejected","version":4},"context":{}}"#,
        );
        let port = http(rec.clone());
        let done = run(port.act_desk_request_with_key(
            "req-9",
            "reject",
            3,
            " Not defensible ",
            "",
            "",
            "support-desk-reject-001",
        ))
        .expect("reject");
        assert_eq!(done.state, "rejected");
        assert_eq!(done.version, 4);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.contains(r#""action":"reject""#), "{}", calls[0].0);
        assert!(
            calls[0].0.contains(r#""note":"Not defensible""#),
            "{}",
            calls[0].0
        );
        assert!(!calls[0].0.contains("assigneeUserId"), "{}", calls[0].0);
        assert!(!calls[0].0.contains("purchaseOrderId"), "{}", calls[0].0);
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("support-desk-reject-001")
        );
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"req-9","state":"rejected","version":4},"context":{}}"#,
        );
        let port = http(rec.clone());
        assert!(matches!(
            run(port.act_desk_request_with_key(
                "req-9",
                "reject",
                3,
                " x ",
                "",
                "",
                "support-desk-reject-002",
            )),
            Err(SupportError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
        for reply in [
            r#"{"data":{"id":"req-9","state":"returned","version":4},"context":{}}"#,
            r#"{"data":{"id":"req-9","state":"rejected","version":3},"context":{}}"#,
            r#"{"data":{"id":"req-9","state":"rejected","version":5},"context":{}}"#,
        ] {
            let port = http(Rec::new(200, reply));
            assert!(matches!(
                run(port.act_desk_request_with_key(
                    "req-9",
                    "reject",
                    3,
                    "Not defensible",
                    "",
                    "",
                    "support-desk-reject-003",
                )),
                Err(SupportError::Unavailable(_))
            ));
        }
    }

    #[test]
    fn http_desk_parent_reads_row_and_nowhere_maps_not_found_to_none() {
        let rec = Rec::new(
            200,
            r#"{"data":{"request":{"id":"request-9","kind":"service","branch_id":"bkk","department_id":null}},"context":{}}"#,
        );
        let port = http(rec.clone());
        let parent = run(port.get_desk_request_parent("request-9"))
            .expect("parent")
            .expect("row");
        assert_eq!(parent.kind, "service");
        assert_eq!(parent.branch_id.as_deref(), Some("bkk"));
        assert_eq!(
            rec.calls()[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/requests/request-9"
        );
        let missing = Rec::new(
            404,
            r#"{"error":{"code":"REQUEST_NOT_FOUND","message":"gone"}}"#,
        );
        let port = http(missing);
        assert!(run(port.get_desk_request_parent("request-9"))
            .expect("none")
            .is_none());
    }

    #[test]
    fn http_desk_options_read_intake_scope_and_currency() {
        let rec = Rec::new(
            200,
            r#"{"data":{"kind":"service_request","options":{"nodes":[{"id":"bkk","kind":"branch","display_name":"Bangkok","branch_id":null},{"id":"chi","kind":"branch","display_name":"Chiang Mai","branch_id":null},{"id":"eng","kind":"department","display_name":"Engineering","branch_id":"chi"}],"branchId":"chi","departmentId":"eng","companyId":"co1","userId":"u1","assignmentId":"asg1","currency":"THB"}},"context":{}}"#,
        );
        let port = http(rec.clone());
        let options = run(port.desk_request_options()).expect("options");
        assert_eq!(options.nodes.len(), 3);
        assert_eq!(options.nodes[0].display_name, "Bangkok");
        assert!(options.nodes[0].branch_id.is_none());
        assert_eq!(options.nodes[2].branch_id.as_deref(), Some("chi"));
        assert_eq!(options.branch_id.as_deref(), Some("chi"));
        assert_eq!(options.department_id.as_deref(), Some("eng"));
        assert_eq!(options.currency, "THB");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/work/intake?kind=service_request"
        );
        let bad = http(Rec::new(
            200,
            r#"{"data":{"kind":"service_request"},"context":{}}"#,
        ));
        assert!(matches!(
            run(bad.desk_request_options()),
            Err(SupportError::Unavailable(_))
        ));
    }

    #[test]
    fn desk_request_defaults_fail_closed_without_http_port() {
        let bare = Bare;
        let err = run(bare.create_desk_request_with_key(&desk_input(), "support-desk-req-001"))
            .expect_err("create must fail closed");
        assert_eq!(
            err,
            SupportError::Unavailable(
                "desk requests with a held key are unavailable in this port".to_owned()
            )
        );
        let err = run(bare.create_desk_request_with_key(&desk_input(), ""))
            .expect_err("bad key must fail");
        assert!(matches!(err, SupportError::Invalid(_)), "{err:?}");
        let err = run(bare.get_desk_request_parent("request-1")).expect_err("parent must fail");
        assert_eq!(
            err,
            SupportError::Unavailable(
                "desk request parents are unavailable in this port".to_owned()
            )
        );
    }

    #[test]
    fn http_desk_request_detail_rejects_empty_fields_and_dedupes_actions() {
        let detail = |request: &str, actions: &str| {
            http(Rec::new(
                200,
                &format!(r#"{{"data":{{"request":{request},"actions":{actions}}},"context":{{}}}}"#),
            ))
        };
        let ok = r#"{"id":"req-9","kind":"service","state":"draft","version":1,"title":"Fix pump"}"#;
        let got = run(detail(ok, r#"["submit"," submit ","submit","cancel"]"#)
            .get_desk_request_detail("req-9"))
            .expect("detail")
            .expect("row");
        assert_eq!(got.actions, vec!["submit", "cancel"]);
        for bad in [
            r#"{"id":"req-9","kind":" ","state":"draft","version":1,"title":"Fix pump"}"#,
            r#"{"id":"req-9","kind":"service","state":"","version":1,"title":"Fix pump"}"#,
            r#"{"id":"req-9","kind":"service","state":"draft","version":1,"title":"  "}"#,
        ] {
            assert!(matches!(
                run(detail(bad, r#"["submit"]"#).get_desk_request_detail("req-9")),
                Err(SupportError::Unavailable(_))
            ));
        }
        assert!(matches!(
            run(detail(ok, r#"["submit"," "]"#).get_desk_request_detail("req-9")),
            Err(SupportError::Unavailable(_))
        ));
        let bad_result = http(Rec::new(
            200,
            r#"{"data":{"id":"req-9","state":"submitted","version":0},"context":{}}"#,
        ));
        assert!(matches!(
            run(bad_result.act_desk_request_with_key(
                "req-9",
                "submit",
                1,
                "",
                "",
                "",
                "support-desk-act-001",
            )),
            Err(SupportError::Unavailable(_))
        ));
    }
}
