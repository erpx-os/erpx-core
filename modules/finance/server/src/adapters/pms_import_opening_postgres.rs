//! PostgreSQL adapter for the Finance opening-facts read port.
//!
//! This is the only layer that executes SQL, and it executes none of its
//! own: every statement is resolved from the closed Finance registries —
//! the three lock reads from `native_finance_lock_sql` (`lock_statement`)
//! and the two scalar reads from `native_finance_read_sql`
//! (`read_statement`) — with their `?` binds renumbered to sqlx `$n`
//! placeholders in the original order. The caller owns the connection and
//! unit (the PMS import transaction when composed there); the `FOR SHARE`
//! lock statements therefore keep their retained lock effects on that
//! unit, and this adapter never opens a transaction or writes anything.
use crate::adapters::native_finance_lock_sql::{
    FINANCE_LOCK_INVOICES_ROWS, FINANCE_LOCK_JOURNALS_ROWS, FINANCE_LOCK_PARTIES_ROWS,
    lock_statement,
};
use crate::adapters::native_finance_read_sql::{
    FINANCE_RD_PMS_IMPORT_ACCOUNT_BALANCE, FINANCE_RD_PMS_IMPORT_RECEIVABLE_COUNT, read_statement,
};
use crate::application::pms_import_opening::{
    FinancePmsImportOpeningFactsRepository, FinancePmsImportOpeningFuture,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

/// Convert a registry statement's `?` binds into sequential sqlx
/// placeholders (`$1`, `$2`, ...), preserving bind order.
fn pg(sql: &str) -> String {
    let mut ordinal = 0usize;
    let mut out = String::with_capacity(sql.len());
    for ch in sql.chars() {
        if ch == '?' {
            ordinal += 1;
            out.push('$');
            out.push_str(&ordinal.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Resolve one closed-registry lock statement and renumber its binds.
/// The kind is always a crate constant, never caller input, so the
/// resulting string is safe to audit-wrap for sqlx execution.
fn lock_sql(kind: &str) -> String {
    pg(lock_statement(kind).expect("registered finance lock").sql)
}

/// Resolve one closed-registry read statement and renumber its binds;
/// same audit basis as [`lock_sql`].
fn read_sql(kind: &str) -> String {
    pg(read_statement(kind).expect("registered finance read").sql)
}

/// Finance opening-facts repository bound to the caller's connection (the
/// PMS import serializable unit when wired there).
pub struct PgFinancePmsImportOpeningFacts<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgFinancePmsImportOpeningFacts<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    /// The lock statements only hold their effects inside the caller's
    /// unit; outside a transaction they would lock and release at once.
    fn require_transaction(&self) -> Result<(), Error> {
        if !self.connection.is_in_transaction() {
            return Err(
                PersistenceError::new("FINANCE_PMS_IMPORT_OPENING_TRANSACTION_REQUIRED").into(),
            );
        }
        Ok(())
    }
}

impl FinancePmsImportOpeningFactsRepository for PgFinancePmsImportOpeningFacts<'_> {
    type Error = Error;

    fn customer_active_thb<'a>(
        &'a mut self,
        party_id: &'a str,
        company_id: &'a str,
    ) -> FinancePmsImportOpeningFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.require_transaction()?;
            let matched = sqlx::query(sqlx::AssertSqlSafe(lock_sql(FINANCE_LOCK_PARTIES_ROWS)))
                .bind(party_id)
                .bind(company_id)
                .fetch_optional(&mut *self.connection)
                .await?;
            Ok(matched.is_some())
        })
    }

    fn opening_journal_posted<'a>(
        &'a mut self,
        journal_id: &'a str,
        company_id: &'a str,
        chart_id: &'a str,
        business_date: &'a str,
    ) -> FinancePmsImportOpeningFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.require_transaction()?;
            let matched = sqlx::query(sqlx::AssertSqlSafe(lock_sql(FINANCE_LOCK_JOURNALS_ROWS)))
                .bind(journal_id)
                .bind(company_id)
                .bind(chart_id)
                .bind(business_date)
                .fetch_optional(&mut *self.connection)
                .await?;
            Ok(matched.is_some())
        })
    }

    fn opening_invoice_matches<'a>(
        &'a mut self,
        invoice_id: &'a str,
        company_id: &'a str,
        journal_id: &'a str,
        due_minor: i64,
        receivable_account_id: &'a str,
        party_id: &'a str,
    ) -> FinancePmsImportOpeningFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.require_transaction()?;
            // The retained statement binds the due twice (outstanding and
            // total); both binds are the guest balance.
            let matched = sqlx::query(sqlx::AssertSqlSafe(lock_sql(FINANCE_LOCK_INVOICES_ROWS)))
                .bind(invoice_id)
                .bind(company_id)
                .bind(journal_id)
                .bind(due_minor)
                .bind(due_minor)
                .bind(receivable_account_id)
                .bind(party_id)
                .fetch_optional(&mut *self.connection)
                .await?;
            Ok(matched.is_some())
        })
    }

    fn receivable_schedule_count<'a>(
        &'a mut self,
        company_id: &'a str,
        journal_id: &'a str,
    ) -> FinancePmsImportOpeningFuture<'a, i64, Self::Error> {
        Box::pin(async move {
            self.require_transaction()?;
            let count = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(read_sql(
                FINANCE_RD_PMS_IMPORT_RECEIVABLE_COUNT,
            )))
            .bind(company_id)
            .bind(journal_id)
            .fetch_one(&mut *self.connection)
            .await?;
            Ok(count)
        })
    }

    fn account_balance<'a>(
        &'a mut self,
        journal_id: &'a str,
        account_id: &'a str,
    ) -> FinancePmsImportOpeningFuture<'a, i64, Self::Error> {
        Box::pin(async move {
            self.require_transaction()?;
            // The registered statement sums to `numeric`; the outer cast
            // reads the same registry value as the retained scalar.
            let sql = format!(
                "SELECT value::bigint FROM ({}) __pms_import_opening_balance",
                read_sql(FINANCE_RD_PMS_IMPORT_ACCOUNT_BALANCE)
            );
            let balance = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql))
                .bind(journal_id)
                .bind(account_id)
                .fetch_one(&mut *self.connection)
                .await?;
            Ok(balance)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholder_translation_numbers_binds_in_order() {
        assert_eq!(pg("SELECT ? AND ?"), "SELECT $1 AND $2");
        assert_eq!(pg("SELECT 1"), "SELECT 1");
    }

    #[test]
    fn statements_are_the_registered_finance_literals_with_pg_binds() {
        // (resolver output, registered kind, expected bind count, required predicates)
        let customer = lock_sql(FINANCE_LOCK_PARTIES_ROWS);
        assert_eq!(
            customer,
            pg(lock_statement(FINANCE_LOCK_PARTIES_ROWS).unwrap().sql)
        );
        assert_eq!(
            lock_statement(FINANCE_LOCK_PARTIES_ROWS)
                .unwrap()
                .bind_count,
            2
        );
        assert!(customer.contains("kind='customer' AND currency='THB' AND status='active'"));
        assert!(customer.contains("FOR SHARE"));
        assert!(customer.contains("$1") && customer.contains("$2"));

        let journal = lock_sql(FINANCE_LOCK_JOURNALS_ROWS);
        assert_eq!(
            lock_statement(FINANCE_LOCK_JOURNALS_ROWS)
                .unwrap()
                .bind_count,
            4
        );
        assert!(journal.contains("status='posted' AND is_opening=1 AND entry_date=$4"));
        assert!(journal.contains("posted_by IS NOT NULL"));
        assert!(journal.contains("NOT iam_same_person(created_by,posted_by,company_id)"));
        assert!(journal.contains("chart_id=$3"));

        let invoice = lock_sql(FINANCE_LOCK_INVOICES_ROWS);
        assert_eq!(
            lock_statement(FINANCE_LOCK_INVOICES_ROWS)
                .unwrap()
                .bind_count,
            7
        );
        assert!(invoice.contains("source_type='opening_import'"));
        assert!(invoice.contains("status='posted'"));
        assert!(invoice.contains("outstanding_minor=$4 AND total_minor=$5"));
        assert!(invoice.contains("currency='THB' AND debit_account_id=$6 AND party_id=$7"));

        let schedules = read_sql(FINANCE_RD_PMS_IMPORT_RECEIVABLE_COUNT);
        assert_eq!(
            read_statement(FINANCE_RD_PMS_IMPORT_RECEIVABLE_COUNT)
                .unwrap()
                .bind_count,
            2
        );
        assert!(schedules.contains("count(*) count FROM finance_invoices"));
        assert!(schedules.contains("kind='receivable' AND outstanding_minor>0"));

        let balance = read_sql(FINANCE_RD_PMS_IMPORT_ACCOUNT_BALANCE);
        assert_eq!(
            read_statement(FINANCE_RD_PMS_IMPORT_ACCOUNT_BALANCE)
                .unwrap()
                .bind_count,
            2
        );
        assert!(balance.contains("COALESCE(sum(debit_minor-credit_minor),0) value"));
        assert!(
            balance.contains("FROM finance_journal_lines WHERE journal_id=$1 AND account_id=$2")
        );
    }
}
