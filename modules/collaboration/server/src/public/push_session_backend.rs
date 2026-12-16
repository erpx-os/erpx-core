//! Owner-local push-session HTTP backend (`LocalPushSessionBackend`):
//! actor/session + landing + seal ports over `PgPushSessionUnit` in one
//! serializable unit per operation. Composition supplies the ports and
//! the Holding pool; `fail_closed()` is the pre-mount default.
pub const CONTRACT_VERSION: &str = "collaboration.push-session.backend.v1";

pub use crate::adapters::push_session_actor::{
    HeaderPushActorPort, HoldingPushIdentityPort, PushIdentityFacts, PushIdentityPort,
    PushIdentityRequest, SessionPushActorPort, push_actor_from_facts, push_queued_from_facts,
};
pub use crate::adapters::push_session_backend::{
    AtomicPushIdPort, LocalPushSessionBackend, LocalPushSessionPorts, PushActorPort,
    PushFrontApp, PushFrontCompany, PushFrontCompanyPort, PushIdPort, PushLandingPort,
    PushLandingScope, PushPreferenceAuthorityPort, PushQueuedAuthorityFacts, PushSealPort,
    QueuedPushPreferenceAuthority, ResolvedPushActor, RoutePushLandingPort,
    StaticPushLandingPort, SystemPushClock, UnavailablePushActorPort,
    UnavailablePushFrontCompanyPort, UnavailablePushLandingPort,
    UnavailablePushPreferenceAuthority,
};
#[cfg(feature = "push-provider")]
pub use crate::adapters::push_session_backend::ProviderPushSealPort;
