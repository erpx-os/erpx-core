//! Public surface for the native handover acknowledgement read. Composition
//! mounts the router; TypeScript consumers keep a strict transport, never the
//! retired `handoverAcknowledgement` SQL.

pub use crate::adapters::native_r3_handover_ack::{
    AckConfiguredTarget, AckTarget, PgHandoverAckSource, configured, router, router_for_holdings,
};
pub use crate::application::native_r3_handover_ack::{
    AckFuture, HandoverAckHandler, HandoverAckRead, HandoverPostSource,
};
pub use crate::adapters::native_r3_handover_ack::{
    ACKNOWLEDGEMENTS_HEAD, RECIPIENTS_SQL, render_acknowledgements_sql,
};
pub use crate::domain::native_r3_handover_ack::{
    not_found, project, validate_post_id, validate_user_id, HandoverAcknowledgementView,
    HandoverPostFacts,
};
