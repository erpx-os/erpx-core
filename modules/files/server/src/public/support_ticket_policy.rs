//! Native Files Support-ticket attachment policy ports: the pure
//! branch/guard decisions and the composition facts port +
//! authorize entry point. See the domain/application module docs
//! for provenance and the composition wiring contract.

pub use crate::application::support_ticket_policy::{
    SupportTicketFactsPort, UnresolvedSupportTicketFacts,
    authorize_support_ticket_attachment_target, support_ticket_context_unresolved,
};
pub use crate::domain::support_ticket_policy::{
    Operation, SupportTicketActor, SupportTicketFacts, SupportTicketScope, SupportTicketTargetKind,
    support_evidence_active, support_evidence_guard_decision, support_ticket_scope, target_kind,
};
