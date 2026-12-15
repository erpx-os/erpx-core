//! Native legal-portal quick-access ports.
//!
//! Composition verifies the portal session, resolves the Holding binding
//! id (`context_key`), reads the verified share list and supplies the
//! existing quick-access preference owner; pins never authorize a share.
pub use crate::adapters::legal_portal_quick_access::NativeLegalPortalQuickAccess;
pub use crate::application::legal_portal_quick_access::{
    LegalPortalQuickAccessActor, LegalPortalQuickAccessAuthority, LegalPortalQuickAccessFuture,
    LegalPortalQuickAccessPreferences, LegalPortalQuickAccessReadRequest,
    LegalPortalQuickAccessSaveInput, LegalPortalQuickAccessSaveRequest,
    LegalPortalQuickAccessSource, LegalPortalQuickAccessVerified,
    LegalPortalQuickAccessVerifyRequest, legal_portal_quick_access_get,
    legal_portal_quick_access_post,
};
pub use crate::domain::legal_portal_quick_access::{
    QUICK_ACCESS_SURFACE, QuickAccessBody, QuickAccessPreferenceWire, valid_body, valid_key,
    valid_reply, valid_slug,
};
