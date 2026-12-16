//! Native Support ticket purchase gate (`requirePurchase` history
//! purpose) + gate-then-read helper for the Files support-ticket
//! read path. See the adapter module docs for provenance and the
//! composition binding contract (Commercial reader port,
//! fail-loud default, disabled short-circuit).

pub use crate::adapters::support_ticket_purchase::{
    CollectingSupportPurchaseObservePort, NoSupportEvidencePurchasePort,
    NoSupportIncidentsPurchasePort, NoSupportSlaPurchasePort, NoSupportTicketPurchasePort,
    NoopSupportPurchaseObservePort, SupportEvidencePurchasePort, SupportIncidentsPurchasePort,
    SupportMetricId, SupportPackageEnforcementMode, SupportPurchaseObservation,
    SupportPurchaseObservePort, SupportSlaPurchasePort, SupportTicketPurchaseCode,
    SupportTicketPurchaseDecision, SupportTicketPurchaseFacts, SupportTicketPurchasePort,
    read_incident_workspace_after_purchase_gate,
    read_incident_workspace_after_purchase_gate_with_observe,
    read_support_evidence_ticket_after_gates, read_support_evidence_ticket_after_gates_with_observe,
    read_support_ticket_after_purchase_gate, read_support_ticket_after_purchase_gate_with_observe,
    read_ticket_recipients_after_settle_gate, read_ticket_recipients_after_settle_gate_with_observe,
    require_support_evidence_purchase, require_support_evidence_purchase_with_mode,
    require_support_evidence_purchase_with_observe, require_support_incidents_purchase,
    require_support_incidents_purchase_with_mode, require_support_incidents_purchase_with_observe,
    require_support_metric_purchase_with_mode, require_support_metric_purchase_with_observe,
    require_support_recipients_settle_with_mode, require_support_recipients_settle_with_observe,
    require_support_sla_purchase, require_support_sla_purchase_with_mode,
    require_support_sla_purchase_with_observe, require_support_ticket_purchase,
    require_support_ticket_purchase_with_mode, require_support_ticket_purchase_with_observe,
    support_evidence_purchase_decision, support_evidence_settle_allowed_with_mode,
    support_evidence_settle_allowed_with_observe, support_evidence_settle_existing,
    support_incidents_new_work_allowed, support_incidents_purchase_decision,
    support_incidents_soft_history_allowed, support_incidents_soft_history_allowed_with_mode,
    support_incidents_soft_history_allowed_with_observe, support_metric_history_access_with_mode,
    support_metric_history_access_with_observe, support_package_enforcement_mode,
    support_package_enforcement_mode_with, support_purchase_observations,
    support_recipients_settle_decision, support_sla_can_ack, support_sla_can_ack_with_mode,
    support_sla_can_ack_with_observe, support_sla_purchase_decision, support_sla_soft_history_allowed,
    support_sla_soft_history_allowed_with_mode, support_sla_soft_history_allowed_with_observe,
    support_soft_history_allowed, support_ticket_purchase_decision, support_tickets_soft_history_allowed,
    support_tickets_soft_history_allowed_with_mode, support_tickets_soft_history_allowed_with_observe,
};
