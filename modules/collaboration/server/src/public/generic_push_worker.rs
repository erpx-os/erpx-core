//! Generic (non-Field) push drain for composition mount on every holding.
//! The Field partition stays in `web_push`; this surface is its exact
//! negation and reuses the same `push-provider` feature and seal env.
pub use crate::adapters::generic_push_queue::{
    GenericPushDelivery, GenericPushSubscription, SQL_GENERIC_CLAIM, SQL_GENERIC_CURSOR_ADVANCE,
    SQL_GENERIC_DEFER_QUIET, SQL_GENERIC_DELIVERY, SQL_GENERIC_MARK_DEAD, SQL_GENERIC_NEW_DELIVERIES,
    SQL_GENERIC_QUEUE_DELIVERY, SQL_GENERIC_REMOVE_SUBSCRIPTION, SQL_GENERIC_SETTLE_OWNED,
    SQL_GENERIC_SUBSCRIPTIONS, claim, defer_quiet, delivery, fanout, mark_dead, remove_subscription,
    settle, subscriptions,
};
pub use crate::adapters::generic_push_worker::{
    GenericPushTarget, GenericPushTurn, GenericPushWorker, run_once,
};
#[cfg(feature = "push-provider")]
pub use crate::adapters::generic_push_worker::configured_provider;
