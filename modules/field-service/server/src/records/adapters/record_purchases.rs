//! PostgreSQL adapter for the Field record-purchases probes.
//!
//! Executes the owner-fixed statements from `record-probe-sources.json`
//! (resolved through [`field_record_probe`]) on the caller's already-open
//! serializable Holding transaction — the same statements the retired
//! TypeScript `record-purchases.ts` spliced into the Records fragment
//! and executed through the native-plan transport. No SQL text is
//! authored here: the scope probe is returned verbatim for the caller's
//! fragment splice, and the point probe is executed with only its `?`
//! marker converted to the Postgres positional bind (the talent-work
//! adapter conversion). A caller never supplies SQL, a relation name, or
//! a bind beyond the single record id. The caller owns the transaction;
//! this adapter never commits and never fences beyond `ready`.
//!
//! Executive history access is deliberately not implemented here: the
//! retained `nativeFieldReportAccess` resolved current IAM/report
//! availability outside SQL, so it stays the composition-bound
//! `FieldReportAccessPort` (see the application module).

use crate::records::adapters::record_probe::field_record_probe;
use crate::records::application::record_purchases::{FieldRecordPurchasesFuture, FieldRecordPurchasesRead};
use crate::records::domain::record_purchases::record_probe_unavailable;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

/// Closed probe kind of the list-scope fragment (`record-probe-sources.json`).
pub const PROBE_SOURCE_READ_SCOPE: &str = "sourceReadScopeProbe";
/// Closed probe kind of the single-record guard (binds `[id]`).
pub const PROBE_WORKSPACE_RECORD: &str = "workspaceRecordProbe";

/// Convert `?` markers to Postgres `$n` binds, in placeholder order.
/// No owner-fixed probe contains a literal `?` beyond its markers.
fn positional(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut chunks = sql.split('?');
    if let Some(first) = chunks.next() {
        out.push_str(first);
        for (index, chunk) in chunks.enumerate() {
            out.push_str(&format!("${}", index + 1));
            out.push_str(chunk);
        }
    }
    out
}

pub struct PgFieldRecordPurchases<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgFieldRecordPurchases<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    async fn ready(&mut self) -> Result<(), Error> {
        if !self.connection.is_in_transaction() {
            return Err(
                PersistenceError::new("FIELD_RECORD_PURCHASES_TRANSACTION_REQUIRED").into(),
            );
        }
        if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *self.connection)
            .await?
            != "serializable"
        {
            return Err(
                PersistenceError::new("FIELD_RECORD_PURCHASES_SERIALIZABLE_REQUIRED").into(),
            );
        }
        Ok(())
    }

    async fn matched(&mut self, id: &str) -> Result<bool, Error> {
        self.ready().await?;
        let sql = positional(field_record_probe(PROBE_WORKSPACE_RECORD));
        Ok(sqlx::query(AssertSqlSafe(sql))
            .bind(id)
            .fetch_optional(&mut *self.connection)
            .await?
            .is_some())
    }
}

impl FieldRecordPurchasesRead for PgFieldRecordPurchases<'_> {
    fn source_read_scope_probe(&self) -> &'static str {
        field_record_probe(PROBE_SOURCE_READ_SCOPE)
    }

    fn workspace_record_probe(&self) -> &'static str {
        field_record_probe(PROBE_WORKSPACE_RECORD)
    }

    fn workspace_record_probe_matched<'a>(
        &'a mut self,
        id: &'a str,
    ) -> FieldRecordPurchasesFuture<'a, bool> {
        Box::pin(async move {
            match self.matched(id).await {
                Ok(matched) => Ok(matched),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(record_probe_unavailable()),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::records::adapters::record_probe::field_record_probe;

    #[test]
    fn positional_converts_markers_in_placeholder_order() {
        assert_eq!(positional("WHERE id=?"), "WHERE id=$1");
        assert_eq!(positional("a=? AND b=?"), "a=$1 AND b=$2");
        assert_eq!(positional("SELECT 1"), "SELECT 1");
        assert_eq!(positional(""), "");
        assert_eq!(positional("?"), "$1");
    }

    #[test]
    fn probe_kinds_resolve_to_the_owner_fixed_statements() {
        let scope = field_record_probe(PROBE_SOURCE_READ_SCOPE);
        assert_eq!(
            scope,
            "SELECT 1 FROM (SELECT id FROM field_service_agreements UNION SELECT id FROM field_service_orders) native_field_record WHERE native_field_record.id=workspace_records.id"
        );
        assert_eq!(scope.matches('?').count(), 0);

        let record = field_record_probe(PROBE_WORKSPACE_RECORD);
        assert_eq!(
            record,
            "SELECT 1 FROM (SELECT id FROM field_service_agreements UNION SELECT id FROM field_service_orders) native_field_record WHERE id=?"
        );
        assert_eq!(record.matches('?').count(), 1);
        let executed = positional(record);
        assert!(
            executed.ends_with("native_field_record WHERE id=$1"),
            "{executed}"
        );
        assert!(!executed.contains('?'), "{executed}");
        for sql in [scope, executed.as_str()] {
            assert!(!sql.contains(';'), "{sql}");
            assert!(!sql.to_ascii_uppercase().contains("FOR UPDATE"), "{sql}");
            assert!(!sql.to_ascii_uppercase().contains("FOR SHARE"), "{sql}");
        }
    }
}
