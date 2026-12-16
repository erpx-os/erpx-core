//! Files-owned legal-item attachment policy and composition port.
//!
//! Pure decisions live in `domain::legal_item_policy`; the owner
//! access read is the application port below, supplied by
//! composition on the caller's connection. Nothing here grants
//! authority by itself: the files-side permission precheck
//! (`legal_item_precheck`) runs before the owner read, mirroring
//! the retained owner order; the port implementation must still
//! run visibility (via the registered `LEGAL_RD_VISIBLE_ITEM`
//! plans), enabled/editor gates for writes on the caller's
//! serializable unit and must retain the purchased-read witness
//! after the facts are proven, and the caller must still validate
//! the registered Files policy entry.
//! `authorize_legal_item_attachment_target` returns `Ok(None)`
//! outside `legal_item` so composition can fall through to the next
//! branch, exactly as in TypeScript.
pub use crate::application::legal_item_policy::{
    LegalItemFactsPort, LegalItemQuery, authorize_legal_item_attachment_target, legal_item_query,
};
pub use crate::domain::legal_item_policy::Operation as LegalItemOperation;
pub use crate::domain::legal_item_policy::{
    LegalItemActor, LegalItemFacts, LegalItemScope, LegalItemTargetKind, legal_item_precheck,
    legal_item_required_permission, legal_item_scope, target_kind,
};
