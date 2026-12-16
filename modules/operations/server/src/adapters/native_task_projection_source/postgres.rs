//! Native task projection source read: owner-local SQL execution with sqlx.
//!
//! This is the native successor of the TypeScript `native-operations-read`
//! `RD_TASK_PROJECTION_SOURCE` read. Unlike the former, which returned SQL
//! text for TypeScript to prepare and execute on its own unit, this
//! implementation executes the statement directly on the owner's Holding
//! PostgreSQL pool and returns typed rows.
//!
//! The statement itself is the owner port that already backs the native
//! caller-unit read (`workflow_projection_source`); this module only runs it
//! on the Holding pool. No SQL is planned for, or returned to, TypeScript.

use super::application::{TaskProjectionSourceRead, TaskProjectionSourceReadFuture};
use crate::adapters::workflow_projection_source::task_projection_source;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

type Error = PgTransactionError<BusinessError>;

fn unavailable_business() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "OPERATIONS_TASK_PROJECTION_SOURCE_UNAVAILABLE",
        "The native Operations task projection source read service is unavailable.",
    )
}

/// sqlx-backed owner reader. It is the only layer that prepares and executes
/// the statement; there is no TypeScript fallback and no plan-only reply.
#[derive(Clone)]
pub struct PgTaskProjectionSourceRead {
    pool: DatabasePool,
}

impl PgTaskProjectionSourceRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl TaskProjectionSourceRead for PgTaskProjectionSourceRead {
    fn read<'a>(&'a self, id: &'a str) -> TaskProjectionSourceReadFuture<'a> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let id = id.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let id = id.clone();
                Box::pin(async move {
                    task_projection_source(connection, id.as_str())
                        .await
                        .map_err(Error::from)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable_business(),
            })
        })
    }
}

// The owner statement itself is asserted by the owner port
// (`workflow_projection_source`) and by the PostgreSQL integration test
// `tests/integration/operations/rust-workflow-projection-source-postgres.test.rs`.
