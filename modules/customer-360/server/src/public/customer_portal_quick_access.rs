//! Native customer-portal quick-access ports.
//!
//! Composition verifies the customer session, resolves the Holding binding
//! id (`context_key`), reads the verified portal items and supplies the
//! existing quick-access preference owner; pins never authorize a share.
pub use crate::adapters::portal_quick_access::{
    PgPortalQuickAccessPreferences, PortalQuickAccessPreferenceStore,
};
pub use crate::application::portal_quick_access::{
    PortalQuickAccessActor, PortalQuickAccessAuthority, PortalQuickAccessFuture,
    PortalQuickAccessPreferences, PortalQuickAccessReadRequest, PortalQuickAccessSaveInput,
    PortalQuickAccessSaveRequest, PortalQuickAccessSource, PortalQuickAccessVerified,
    PortalQuickAccessVerifyRequest, portal_quick_access_get, portal_quick_access_post,
};
pub use crate::domain::portal_quick_access::{
    PortalItemWire, QUICK_ACCESS_SURFACE, QuickAccessBody, QuickAccessHeaders,
    QuickAccessPreferenceWire, valid_body, valid_reply,
};
