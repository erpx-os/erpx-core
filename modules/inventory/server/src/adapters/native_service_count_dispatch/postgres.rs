//! Postgres writer-owner probe for the service stock-count dispatch.
//!
//! Exact Rust port of the retained TS `serviceCountWriterOwner`
//! (`adapters/service-initial-physical-stock-count-source.ts` +
//! `adapters/native-service-count-source.ts`), in retained order:
//!
//! 1. persisted-marker detection (`RD_SERVICE_COUNT_PERSISTED`,
//!    binds `[id, id]`, deliberately company-agnostic) — unmarked
//!    is `Other` and no scope is consulted;
//! 2. native source row (`RD_SERVICE_INITIAL_COUNT_ROW`, binds
//!    `[id, companyId]`) — absent is the retained workspace 404;
//! 3. scoped source proof (`RD_SERVICE_COUNT_SOURCE_PROOF`, binds
//!    `[id, companyId, branchId, branchId]`) — absent is the same
//!    retained workspace 404;
//! 4. otherwise `Service`.
//!
//! Runs on the caller's connection; no transaction is opened here
//! and no predicate is accepted from a caller. Composition calls
//! this inside the Holding unit that serves the already-wired
//! generic `GET /stock-counts/{id}` read and the generic
//! `POST /stock-counts/{id}` / `POST /stock-counts/{id}/{action}`
//! commands, branching to the field-service facts/commands only
//! for `Service`.

use crate::adapters::flow_purchase_guard::statement_sql;
use crate::adapters::native_command_sql::{
    RD_SERVICE_COUNT_PERSISTED, RD_SERVICE_COUNT_SOURCE_PROOF, RD_SERVICE_INITIAL_COUNT_ROW,
};
use crate::adapters::native_service_count_dispatch::domain::{WriterOwner, workspace_not_found};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{AssertSqlSafe, PgConnection};

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// Scope of the writer probe (retained `[id, companyId, branchId]`
/// binds; branch is bound twice for the proof's nullable predicate).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServiceCountScope<'a> {
    pub id: &'a str,
    pub company_id: &'a str,
    pub branch_id: Option<&'a str>,
}

/// Retained persisted-marker statement (`marked` boolean).
pub fn persisted_statement() -> String {
    statement_sql(RD_SERVICE_COUNT_PERSISTED)
}

/// Retained native source-row statement (presence read).
pub fn source_row_statement() -> String {
    statement_sql(RD_SERVICE_INITIAL_COUNT_ROW)
}

/// Retained scoped source-proof statement (`proof` text).
pub fn source_proof_statement() -> String {
    statement_sql(RD_SERVICE_COUNT_SOURCE_PROOF)
}

/// Classify one count id by its writer, in retained TS order.
/// A marked id outside the selected company/branch scope fails
/// with the retained 404 instead of falling through to `Other`,
/// so corrupt or foreign markers are never treated as ordinary
/// counts.
pub async fn classify_service_count_writer_pg(
    connection: &mut PgConnection,
    scope: &ServiceCountScope<'_>,
) -> TxResult<WriterOwner> {
    let marked: Option<bool> = sqlx::query_scalar(AssertSqlSafe(persisted_statement().as_str()))
        .bind(scope.id)
        .bind(scope.id)
        .fetch_optional(&mut *connection)
        .await?;
    if marked != Some(true) {
        return Ok(WriterOwner::Other);
    }
    let native: Option<i32> = sqlx::query_scalar(AssertSqlSafe(source_row_statement().as_str()))
        .bind(scope.id)
        .bind(scope.company_id)
        .fetch_optional(&mut *connection)
        .await?;
    if native.is_none() {
        return Err(workspace_not_found().into());
    }
    let proof: Option<String> =
        sqlx::query_scalar(AssertSqlSafe(source_proof_statement().as_str()))
            .bind(scope.id)
            .bind(scope.company_id)
            .bind(scope.branch_id)
            .bind(scope.branch_id)
            .fetch_optional(&mut *connection)
            .await?;
    if proof.is_none() {
        return Err(workspace_not_found().into());
    }
    Ok(WriterOwner::Service)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_command_sql::read_statement;

    #[test]
    fn probe_binds_match_retained_ts_shapes() {
        // Marker: two id binds (company-agnostic routing hint).
        let persisted = read_statement(RD_SERVICE_COUNT_PERSISTED).expect("marker plan");
        assert_eq!(persisted.bind_count, 2);
        assert_eq!(persisted.sql.matches('?').count(), 2);
        assert!(persisted.sql.contains("AS marked"), "{}", persisted.sql);
        // Native row: [id, companyId].
        let row = read_statement(RD_SERVICE_INITIAL_COUNT_ROW).expect("row plan");
        assert_eq!(row.bind_count, 2);
        // Source proof: [id, companyId, branchId, branchId].
        let proof = read_statement(RD_SERVICE_COUNT_SOURCE_PROOF).expect("proof plan");
        assert_eq!(proof.bind_count, 4);
        assert_eq!(proof.sql.matches('?').count(), 4);
        // Numbered statements keep sqlx `$n` placeholders in bind order.
        assert!(persisted_statement().contains("$1") && persisted_statement().contains("$2"));
        assert!(source_proof_statement().contains("$4"));
    }
}
