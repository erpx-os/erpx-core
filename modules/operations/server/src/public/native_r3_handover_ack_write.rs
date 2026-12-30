//! Public surface for the native handover acknowledgement POST. Composition
//! mounts the router and binds the workflow ledger; TypeScript consumers keep
//! a strict transport, never the retired `acknowledgeHandover` SQL.

pub use crate::adapters::native_r3_handover_ack_write::{
    AckWriteConfiguredTarget, AckWriteTarget, PgAckWriteStore, configured, router,
    router_for_holdings,
};
pub use crate::application::native_r3_handover_ack_write::{
    AckCommit, AckCommandLedger, AckReceipt, AckRequest, AckWriteHandler, AckWriteStore,
};
pub use crate::adapters::native_r3_handover_ack_write::{
    ACK_INSERT_SQL, RECEIPT_SQL, RECIPIENT_GUARD_SQL,
};
pub use crate::domain::native_r3_handover_ack_write::{
    ACK_OPERATION, invalid_key, invalid_version, origin_forbidden, parse_version,
    recipient_required, source_changed, validate_key,
};
