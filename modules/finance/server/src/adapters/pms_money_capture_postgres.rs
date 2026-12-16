//! PostgreSQL adapter for the Finance PMS money-snapshot capture port.
//!
//! This layer executes no SQL of its own: every row goes through the
//! existing generic producer plans — `prepare_money_snapshot` (Company
//! scale, effective-date quote, USD conversion and the serializable-unit
//! witness) followed by `PreparedMoneySnapshot::persist` (the canonical
//! `money_transaction_snapshots` insert and retained-image check) — in
//! input order on the caller's connection. The caller owns the connection
//! and unit (the PMS import transaction when composed there) and takes
//! the Finance money fences (`lock_money_snapshot_sources`) on that unit
//! before the first capture; this adapter never opens a transaction,
//! locks a table or writes anything outside those plans.
use super::money_snapshot::{MoneySnapshotEvidence, MoneySnapshotInput, prepare_money_snapshot};
use crate::application::pms_money_capture::{
    FinancePmsMoneyCaptureFuture, FinancePmsMoneyCaptureRepository, validate_pms_money_capture,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId};
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

/// Finance PMS capture bound to the caller's connection (the PMS import
/// serializable unit when wired there) and the caller's clock.
pub struct PgFinancePmsMoneyCapture<'c, C> {
    connection: &'c mut PgConnection,
    clock: C,
}

impl<'c, C> PgFinancePmsMoneyCapture<'c, C> {
    pub fn new(connection: &'c mut PgConnection, clock: C) -> Self {
        Self { connection, clock }
    }

    /// The producer plans only hold their unit witness inside the
    /// caller's transaction; outside one they would quote and release at
    /// once.
    fn require_transaction(&self) -> Result<(), Error> {
        if !self.connection.is_in_transaction() {
            return Err(
                PersistenceError::new("FINANCE_PMS_MONEY_CAPTURE_TRANSACTION_REQUIRED").into(),
            );
        }
        Ok(())
    }
}

impl<C: Clock + Send + Sync + 'static> FinancePmsMoneyCaptureRepository
    for PgFinancePmsMoneyCapture<'_, C>
{
    type Error = Error;

    fn capture_money_snapshots<'a>(
        &'a mut self,
        company: &'a CompanyId,
        inputs: &'a [MoneySnapshotInput],
    ) -> FinancePmsMoneyCaptureFuture<'a, Vec<MoneySnapshotEvidence>, Self::Error> {
        Box::pin(async move {
            // The retained batch returns no plans for no inputs and the
            // adapter emits no statements; the caller guards the same way.
            if inputs.is_empty() {
                return Ok(Vec::new());
            }
            // Validate and dedupe the whole batch before the first quote,
            // mirroring `snapshotMoneyBatch`'s parse-all-first order.
            validate_pms_money_capture(inputs)?;
            self.require_transaction()?;
            let mut evidence = Vec::with_capacity(inputs.len());
            for input in inputs {
                let prepared =
                    prepare_money_snapshot(self.connection, company, input.clone(), &self.clock)
                        .await?;
                let retained = prepared.persist(self.connection).await?;
                evidence.push(retained.evidence().clone());
            }
            Ok(evidence)
        })
    }
}
