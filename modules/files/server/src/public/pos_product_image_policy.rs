//! Files-owned POS product-image attachment policy and composition port.
//!
//! Pure decisions live in `domain::pos_product_image_policy`; the
//! owner fact read is the application port below, supplied by
//! composition on the caller's connection. Nothing here grants
//! authority by itself: the port implementation must execute the
//! registered POS product statement with the query's binds in the
//! retired order and retain its assignment/register witness, and
//! the caller must still validate the registered Files policy entry.
//! `authorize_pos_product_image_attachment_target` returns `Ok(None)`
//! outside `product` / `product_image` and whenever the
//! permission-negative branch condition does not hold, so
//! composition falls through to the generic product branch exactly
//! as in TypeScript.
pub use crate::application::pos_product_image_policy::{
    PosProductImageFactsPort, PosProductImageQuery, authorize_pos_product_image_attachment_target,
    pos_product_image_query,
};
pub use crate::domain::pos_product_image_policy::Operation as PosProductImageOperation;
pub use crate::domain::pos_product_image_policy::{
    PosProductImageActor, PosProductImageFacts, PosProductImageScope, PosProductImageTargetKind,
    pos_product_image_applies, pos_product_image_commerce_permission,
    pos_product_image_required_permission, pos_product_image_scope, target_kind,
};
