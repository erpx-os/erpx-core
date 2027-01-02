//! Legal-owned `legal_item` attachment-read authorization facade.
//!
//! `authorize_legal_item_attachment_read` proves, on the caller's
//! connection, the retained `legalAccess(actor, id, "legal.read")`
//! outcome (permission + selected-work visibility) and returns the exact
//! target facts; `require_legal_item_attachment_read_current`
//! revalidates them after deferred effects. Purchase/release and
//! Files-route witnesses remain composition duties (see the adapter).
pub use crate::adapters::legal_item_attachment_read::{
    CONTRACT_VERSION, LegalItemAttachmentFactsQuery, LegalItemAttachmentReadFacts,
    PgLegalItemAttachmentFacts, REGISTERED_PURPOSES, TARGET_TYPE,
    authorize_legal_item_attachment_facts, authorize_legal_item_attachment_facts_purpose,
    authorize_legal_item_attachment_purpose, authorize_legal_item_attachment_read,
    is_registered_legal_item_attachment_purpose, registered_component_kind,
    require_legal_item_attachment_read_current,
};
