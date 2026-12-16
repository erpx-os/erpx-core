//! Files-owned generic product attachment policy and composition port.
//!
//! Pure decisions live in `domain::product_policy`; the owner fact
//! read is the application port below, supplied by composition on
//! the caller's connection. Nothing here grants authority by itself:
//! the port implementation must execute the registered Commerce
//! product read (`RD_POLICY_PRODUCT` via `read_statement` in
//! `erpx_commerce_server::public::native_commerce_read_sql`) with
//! binds `[target_id, company_id]`, and the caller must still
//! validate the registered Files policy entry and try the POS
//! fallback first. `authorize_product_attachment_target` returns
//! `Ok(None)` outside `product` so composition can fall through to
//! the descriptor fallback, exactly as in TypeScript.
pub use crate::application::product_policy::{
    ProductFactsPort, authorize_product_attachment_target,
};
pub use crate::domain::product_policy::Operation as ProductOperation;
pub use crate::domain::product_policy::{
    ProductActor, ProductFacts, ProductScope, ProductTargetKind, product_permission_allowed,
    product_scope, target_kind,
};
