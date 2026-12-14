//! Native private-session quick-access preference command port.
//!
//! Composition owns the single serializable Control transaction; this owner
//! owns every SQL statement, the session authority and the business errors.
//! There is no TypeScript transaction, SQL, plan reply or fallback behind this
//! port: the caller receives only the rendered preference payload.

pub use crate::adapters::private_session_preferences_http::{
    SessionPreferenceActor, SessionPreferenceChange, SessionPreferenceCommand,
    SessionPreferenceCommandPort, SessionPreferenceFuture, SessionPreferenceResult,
    SessionPreferenceScope, SessionPreferenceTarget, assert_session_preference_authority,
    session_preference_command_router,
};
