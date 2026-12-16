//! Native Legal access-guard contract. Callers supply only the trusted alias for
//! the visibility member guard.
pub use crate::adapters::legal_access_sources::{
    LEGAL_ACCESS_SOURCES_JSON, LegalAccessSources, legal_access_sources,
    render_legal_visibility_member_guard,
};
