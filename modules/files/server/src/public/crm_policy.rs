//! Files-owned CRM attachment policy and composition ports.
//!
//! Pure decisions live in `domain::crm_policy`; the owner fact reads
//! are the application ports below, supplied by composition on the
//! caller's connection. Nothing here grants authority by itself: each
//! port implementation must execute the registered CRM workspace read
//! (`CRM_RD_ATTACHMENT_ACCOUNT_POLICY` /
//! `CRM_RD_ATTACHMENT_OPPORTUNITY_POLICY`) with its exact binds and
//! retain the Sales-scope visibility predicate, and the caller must
//! still validate the registered Files policy entry.
//! `authorize_crm_attachment_target` returns `Ok(None)` outside
//! `crm_account` / `crm_opportunity` so composition can fall through
//! to the next branch, exactly as in TypeScript.
pub use crate::application::crm_policy::{
    CrmAccountFactsPort, CrmOpportunityFactsPort, authorize_crm_attachment_target,
};
pub use crate::domain::crm_policy::Operation as CrmOperation;
pub use crate::domain::crm_policy::{
    CrmAccountFacts, CrmActor, CrmOpportunityFacts, CrmScope, CrmTargetKind,
    crm_account_scope, crm_opportunity_scope, crm_permission_precheck, crm_required_permission,
    target_kind,
};
