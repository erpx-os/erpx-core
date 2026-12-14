//! Public surface for the native Executive report events stream stack.
//!
//! The lead mounts `executive_events_router` beside the collaboration
//! report router with a composition backend that resolves the actor and
//! supplies access, publisher and work-revision facts.
pub use crate::adapters::executive_events_http::{
    EventsTiming, ExecutiveEventsBackend, ExecutiveEventsBackendFuture, executive_events_router,
};
pub use crate::application::executive_events::{
    DISTRIBUTE_PERMISSION, EventsActor, ExecutiveEventsFuture, ExecutiveEventsPort,
    ReportAccessView, Tick, tick,
};
pub use crate::domain::executive_events::{
    HEARTBEAT_FRAME, MAX_STREAM_MS, RECONNECT_FRAME, REVOKED_FRAME, TICK_MS, denied,
    revision_frame, revision_hash, terminal_frame,
};
