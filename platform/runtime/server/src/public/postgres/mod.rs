//! Infrastructure adapter API. Portable owner cores define their own ports.
pub mod control_plane;
pub use crate::adapters::postgres::PersistenceError;
pub use crate::adapters::postgres::attestation::{
    WorkerAttestationRequest, WorkerDatabaseAttestation, attest_worker_database,
};
pub use crate::adapters::postgres::config::{DatabaseBinding, DatabaseConfig, DatabaseManifest};
pub use crate::adapters::postgres::migrations::{
    MigrationFile, MigrationRun, MigrationStatus, MigrationTrack, inspect_migrations,
    load_migrations, migrate_database,
};
pub use crate::adapters::postgres::pool::{
    BoundPools, DatabasePool, PoolLimits, connect_pool, connect_pool_lazy,
};
pub use crate::adapters::postgres::request_lease::PgRequestLease;
pub use crate::adapters::postgres::unit_of_work::{
    PgTransactionError, PgUnitOfWork, PgWorkFuture, SessionLock, TransactionOptions,
};

pub use crate::adapters::postgres::jobs::{
    ClaimedJob, DeadLetterRequeue, LeaseCompletion, claim, claim_with_prior, complete,
    complete_lease, fail, renew, requeue_dead_letter, requeue_dead_letter_with_audit,
};
pub use crate::adapters::postgres::outbox_supervisor::{
    OutboxAttestation, OutboxHandlerRegistry, OutboxHolding, OutboxHoldingOutcome,
    OutboxPassReport, OutboxRunSummary, OutboxSupervisor, OutboxSupervisorError,
    OutboxSupervisorPolicy, attest_outbox_holding, failure_log_line, orphaned_log_line,
    record_outbox_attestation, restart_log_line, run_outbox_supervisor,
};
pub use crate::adapters::postgres::worker::{
    OutboxJobHandler, WorkerFuture, WorkerOutcome, WorkerSupervisor, WorkerTarget, worker_failure,
};
pub use crate::domain::jobs::{
    DEFAULT_BUSY_POLL_MILLIS, DEFAULT_IDLE_POLL_MILLIS, DEFAULT_LEASE_MILLIS,
    DEFAULT_LEASE_REFRESH_MILLIS, DEFAULT_MAX_EVENTS_PER_PASS, DEFAULT_RESTART_BACKOFF_MILLIS,
    MAX_ATTEMPTS, MAX_EVENTS_PER_PASS_LIMIT, OutboxJob, OutboxRetrySchedule, retry_delay_millis,
    retry_schedule, truncate_error_code,
};
pub use crate::domain::outbox_families::{
    CUSTOMER_NOTIFICATION_QUEUE, CUSTOMER_NOTIFICATION_RECONCILE, CUSTOMER_NOTIFICATION_RETRY,
    FamilyClass, FamilyPredicateError, NativeFamily, REQUEST_AI_PREPARE, classify, owned_predicate,
    projection_owned_predicate,
};

pub use crate::adapters::postgres::development_lease::LeasedDevelopmentDatabase;

pub use crate::adapters::postgres::development_schema::{
    StartupMigrationInventory, verify_current_migration_inventory,
};

#[cfg(test)]
mod tests {
    use crate::public::postgres::{
        BoundPools, DatabaseConfig, DatabasePool, PoolLimits, connect_pool_lazy,
    };

    fn lazy(name: &str) -> DatabasePool {
        let url = format!("postgres://user@localhost/{name}");
        let config = DatabaseConfig::from_url(&url).unwrap();
        connect_pool_lazy(&config, PoolLimits::default()).unwrap()
    }

    #[test]
    fn bound_pools_unknown_binding_denied() {
        let a = lazy("owner_a");
        let b = lazy("owner_b");
        let pools = BoundPools::new([
            ("owner-a".to_owned(), a.clone()),
            ("owner-b".to_owned(), b.clone()),
        ])
        .unwrap();
        assert!(pools.lookup("owner-a").is_ok());
        assert!(pools.lookup("owner-b").is_ok());
        assert_eq!(
            pools.lookup("owner-c").err().unwrap().code,
            "DATABASE_BINDING_UNKNOWN"
        );
        assert_eq!(
            pools.lookup("").err().unwrap().code,
            "DATABASE_BINDING_UNKNOWN"
        );
        assert_eq!(
            BoundPools::new([])
                .unwrap()
                .lookup("owner-a")
                .err()
                .unwrap()
                .code,
            "DATABASE_BINDING_UNKNOWN"
        );
        assert_eq!(
            BoundPools::new([
                ("owner-a".to_owned(), a.clone()),
                ("owner-a".to_owned(), b.clone()),
            ])
            .err()
            .unwrap()
            .code,
            "DATABASE_BINDING_INVALID"
        );
        assert_eq!(
            BoundPools::new([("".to_owned(), a)]).err().unwrap().code,
            "DATABASE_BINDING_INVALID"
        );
    }
}
