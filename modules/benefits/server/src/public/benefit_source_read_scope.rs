//! Native Benefits source read scope (enforced mode), records /
//! staff / inbox surfaces. Callers supply the actor facts and the
//! `scheduledFeaturePredicate('benefit_source.company_id', 'benefits')`
//! fragment; the owner renders the registered scope fragment and
//! binds exactly as the retained TS `benefitSourceReadScope` did.
pub use crate::adapters::benefit_source_read_scope::{
    BenefitSourceReadScopeActor, BenefitSourceReadScopeAuthority, benefit_source_read_scope_inbox,
    benefit_source_read_scope_records, benefit_source_read_scope_staff,
};
