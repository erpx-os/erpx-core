//! Explicit Brand owner public facade. Consumers use these named exports; no
//! owner-internal path or SQL relation escapes the crate.
pub mod branding;
pub mod attachment_scope_head;
pub mod identity;
pub mod branding_http;
pub mod brand_identity_http;
pub mod brand_metric;
pub mod workspace_choices;
pub mod management_guards;
