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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::web_push::{PushRetry, retry};

    #[test]
    fn lost_response_retries_then_dead() {
        assert_eq!(retry(1, None, 100), PushRetry::RetryAt(2100));
        assert_eq!(retry(5, None, 100), PushRetry::Dead);
        assert_eq!(retry(2, Some(429), 100), PushRetry::RetryAt(4100));
        assert_eq!(retry(1, Some(403), 100), PushRetry::Dead);
        assert_eq!(retry(1, Some(404), 100), PushRetry::RemoveSubscription);
        assert_eq!(retry(1, Some(410), 100), PushRetry::RemoveSubscription);
    }

    #[test]
    fn lease_fence_guards_settle_after_expiry() {
        assert!(SQL_GENERIC_CLAIM.contains("j.lease_until<$3"));
        assert!(SQL_GENERIC_CLAIM.contains("attempts=attempts+1"));
        assert!(SQL_GENERIC_CLAIM.contains("FOR UPDATE SKIP LOCKED"));
        assert!(SQL_GENERIC_SETTLE_OWNED.contains("lease_token=$2 AND lease_until>=$3"));
        assert!(SQL_GENERIC_SETTLE_OWNED.contains("status='pending' AND attempts=$4"));
        assert!(SQL_GENERIC_SETTLE_OWNED.contains("NOT erpx_field_push_job(j)"));
        assert!(SQL_GENERIC_SETTLE_OWNED.contains("FOR UPDATE"));
    }
}
