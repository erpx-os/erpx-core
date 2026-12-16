//! Files-owned Brand attachment policy and composition port.
//!
//! Pure decisions live in `domain::brand_policy`; the owner fact
//! reads are the application port below, supplied by composition on
//! the caller's connection. Nothing here grants authority by itself:
//! the port implementation must execute the registered Brand guard
//! plans verbatim (`BRANCH_GUARD_SQL` / `COMPANY_GUARD_SQL` in
//! `erpx_brand_server::public::native_lane_40`) and the caller must
//! still validate the registered Files policy entry. `authorize_brand_attachment_target`
//! returns `Ok(None)` outside the three Brand types so composition
//! can fall through to the descriptor fallback, exactly as in
//! TypeScript.
pub use crate::application::brand_policy::{BrandFactsPort, authorize_brand_attachment_target};
pub use crate::domain::brand_policy::Operation as BrandOperation;
pub use crate::domain::brand_policy::{
    BrandActor, BrandScope, BrandTargetKind, brand_management_precheck,
    brand_management_required_permission, brand_read_scope, brand_write_scope, target_kind,
};
