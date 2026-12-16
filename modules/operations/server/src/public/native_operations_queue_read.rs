//! Public surface for the native Operations queue reads.
//!
//! Composition mounts [`router_for_holdings`] on the private service; the
//! statements execute on the owner's Holding pool and no SQL reaches a
//! TypeScript caller.

pub use crate::adapters::native_operations_queue_read::{
    ExceptionEventRow, OperationsQueueRead, OperationsQueueReadFuture, OperationsQueueReadHandler,
    OperationsQueueReadTarget, PgOperationsQueueRead, QueuePolicyRow, router, router_for_holdings,
    router_with_reader, EXCEPTION_EVENTS_SQL, QUEUE_POLICIES_SQL,
};
