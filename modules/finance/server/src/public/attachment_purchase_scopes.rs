//! Owner-local PG port of the Finance attachment purchase scope
//! witness (`financeAttachmentPurchaseScopes` +
//! `authorizeFinanceAttachmentPurchase`).
//!
//! Composition calls `authorize_finance_attachment_purchase` (or
//! `finance_attachment_purchase_scopes` directly) on its
//! caller-held connection with an actor projection and an
//! `FinanceAttachmentPurchasePorts` binding (Commercial
//! purchased-access reads/checks, enforcement mode, current
//! authority, reference-capability list). Trait defaults fail
//! loud. Document-history substitution reuses the landed
//! `document_history` gate; group purchase sources execute the
//! registered group plans verbatim.
pub use crate::adapters::attachment_purchase_scopes::{
    FinanceAttachmentDocumentScope, FinanceAttachmentOperation, FinanceAttachmentPurchaseActor,
    FinanceAttachmentPurchasePorts, FinanceAttachmentPurchaseScope,
    authorize_finance_attachment_purchase, finance_attachment_capability,
    finance_attachment_purchase_scopes,
};
