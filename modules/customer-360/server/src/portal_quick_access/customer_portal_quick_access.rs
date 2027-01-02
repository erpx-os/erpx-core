//! Native customer-portal quick-access ports.
//!
//! Composition verifies the customer session, resolves the Holding binding
//! id (`context_key`), reads the verified portal items and supplies the
//! existing quick-access preference owner; pins never authorize a share.
pub use crate::portal_quick_access::adapters::{
    PgPortalQuickAccessPreferences, PortalQuickAccessPreferenceStore,
};
pub use crate::portal_quick_access::application::{
    PortalQuickAccessActor, PortalQuickAccessAuthority, PortalQuickAccessFuture,
    PortalQuickAccessPreferences, PortalQuickAccessReadRequest, PortalQuickAccessSaveInput,
    PortalQuickAccessSaveRequest, PortalQuickAccessSource, PortalQuickAccessVerified,
    PortalQuickAccessVerifyRequest, portal_quick_access_get, portal_quick_access_post,
};
pub use crate::portal_quick_access::domain::{
    PortalItemWire, QUICK_ACCESS_SURFACE, QuickAccessBody, QuickAccessHeaders,
    QuickAccessPreferenceWire, valid_body, valid_reply,
};
