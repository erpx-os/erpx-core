//! sqlx unit-of-work execution for the organization readiness
//! read: one owner transaction on the holding pool, mirroring the
//! retained branch's `expenseRoute(write, ...)` call on the
//! holding write database.

use super::application::{OrgReadinessPort, readiness};
use super::domain::unavailable;
use crate::adapters::expense_route::SpendingKind;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::sync::Arc;

/// Pool + department-port runner for the readiness read.
pub struct PgOrgReadiness {
    pool: DatabasePool,
    port: Arc<dyn OrgReadinessPort>,
}

impl PgOrgReadiness {
    pub fn new(pool: DatabasePool, port: Arc<dyn OrgReadinessPort>) -> Self {
        Self { pool, port }
    }

    pub async fn readiness(
        &self,
        company_id: &str,
        user_id: &str,
        kind: SpendingKind,
        now_ms: i64,
    ) -> Result<Value, BusinessError> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let port = self.port.clone();
        let company_id = company_id.to_owned();
        let user_id = user_id.to_owned();
        unit.run::<Value, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let port = port.clone();
            let company_id = company_id.clone();
            let user_id = user_id.clone();
            Box::pin(async move {
                readiness(connection, &port, &company_id, &user_id, kind, now_ms)
                    .await
                    .map_err(PgTransactionError::Business)
            })
        })
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => unavailable(),
        })
    }
}
