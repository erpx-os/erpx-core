//! Public owner port for the native Front quick-access backend
//! (`GET|POST /api/v1/front-access/quick-access`).
//!
//! Stable re-exports for composition. The backend executes the retired
//! Front request order over composition-bound ports (verified Account
//! session, Front company catalogue, session-preference transaction);
//! composition binds one backend per registered Front Host target and
//! mounts [`native_r3_front_quick_access_router`] — exactly one Front
//! ingress, never both this and the work-projection GET-only router.

pub use crate::adapters::native_r3_front_quick_access::{
    native_r3_front_quick_access_router, FrontQuickAccessPorts, NativeR3FrontQuickAccessBackend,
};
pub use crate::domain::native_r3_front_quick_access::{
    available_ids_for_change, derive_front_scope, pin_front_preference, FrontPreference,
    FrontPreferenceScope, FrontQuickAccessChange,
};
