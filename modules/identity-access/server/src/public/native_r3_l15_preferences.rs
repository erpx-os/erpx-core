//! Public surface for the native Account preferences read and command
//! (`GET` and `PATCH /api/v1/account/preferences`).
pub use crate::adapters::native_r3_l15_preferences::{
    PreferencesCommandFuture, PreferencesCommandPort, PreferencesSession, PreferencesSessionFuture,
    PreferencesTarget, account_preference_key, native_l15_preferences_router,
};
