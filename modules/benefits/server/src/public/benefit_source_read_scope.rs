//! Native Benefits Records-surface source read scope (enforced
//! mode). Callers supply the actor facts and the
//! `scheduledFeaturePredicate('benefit_source.company_id', 'benefits')`
//! fragment; the owner renders the registered scope fragment and
//! binds exactly as the retained TS `benefitSourceReadScope` did.
pub use crate::adapters::benefit_source_read_scope::{
    BenefitSourceReadScopeActor, BenefitSourceReadScopeAuthority, benefit_source_read_scope_records,
};
