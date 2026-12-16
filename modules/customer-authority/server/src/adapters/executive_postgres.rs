//! PostgreSQL execution of the native executive metric and evidence reads.
//!
//! This is the only layer that prepares or executes SQL for this family. The
//! statements are the owner-read plans from `owner_read_sql` (executable `$n`
//! form of the retired TypeScript literals, binds in the retired order); this
//! adapter never opens a connection, commits a transaction or accepts SQL.
use crate::adapters::owner_read_sql::read_statement;
use crate::application::executive::{ExecutiveFuture, ExecutiveSource};
use crate::domain::executive::{
    DUPLICATE_READ_KIND, DuplicateReviewEvidenceRow, DuplicateSearchQuery, ExecutiveMetricQuery,
    IDENTITY_READ_KIND, IdentityChangeEvidenceRow, IdentitySearchQuery, RawMetricRow, unavailable,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{Connection, PgConnection, Row};

/// Caller-owned PostgreSQL source. Composition supplies the unit of work.
pub struct PgExecutive<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgExecutive<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    fn ready(&self) -> Result<(), BusinessError> {
        if !self.connection.is_in_transaction() {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "CUSTOMER_AUTHORITY_EXECUTIVE_TRANSACTION_REQUIRED",
                "The executive evidence read requires the caller's transaction.",
            ));
        }
        Ok(())
    }

    fn statement(kind: &str) -> Result<&'static str, BusinessError> {
        read_statement(kind)
            .filter(|read| read.sql.starts_with("SELECT"))
            .map(|read| read.sql)
            .ok_or_else(unavailable)
    }

    pub async fn metric_rows(
        &mut self,
        query: &ExecutiveMetricQuery,
    ) -> Result<Vec<RawMetricRow>, BusinessError> {
        self.ready()?;
        query.validate()?;
        let sql = Self::statement(query.kind()?)?;
        let mut request = sqlx::query(sql).bind(&query.company_id);
        if query.metric == crate::domain::executive::METRIC_IDENTITY_CHANGE_EVENTS {
            request = request
                .bind(query.window.from_ms)
                .bind(query.window.to_exclusive_ms);
        }
        let rows = request
            .fetch_all(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        rows.into_iter()
            .map(|row| {
                Ok::<_, BusinessError>(RawMetricRow {
                    label: row.try_get("label").map_err(|_| unavailable())?,
                    value: row.try_get("value").map_err(|_| unavailable())?,
                })
            })
            .collect()
    }

    pub async fn duplicate_search(
        &mut self,
        query: &DuplicateSearchQuery,
    ) -> Result<Vec<DuplicateReviewEvidenceRow>, BusinessError> {
        self.ready()?;
        query.validate()?;
        let sql = Self::statement(DuplicateSearchQuery::KIND)?;
        let rows = sqlx::query(sql)
            .bind(&query.company_id)
            .bind(query.query.as_deref())
            .bind(query.query.as_deref())
            .bind(query.cursor_updated_at)
            .bind(query.cursor_updated_at)
            .bind(query.cursor_updated_at)
            .bind(query.cursor_id.as_deref())
            .bind(query.bind_limit())
            .fetch_all(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        rows.into_iter().map(|row| duplicate_row(&row)).collect()
    }

    pub async fn duplicate_read(
        &mut self,
        company_id: &str,
        id: &str,
    ) -> Result<Option<DuplicateReviewEvidenceRow>, BusinessError> {
        self.ready()?;
        let sql = Self::statement(DUPLICATE_READ_KIND)?;
        let rows = sqlx::query(sql)
            .bind(company_id)
            .bind(id)
            .fetch_all(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        rows.first().map(duplicate_row).transpose()
    }

    pub async fn identity_search(
        &mut self,
        query: &IdentitySearchQuery,
    ) -> Result<Vec<IdentityChangeEvidenceRow>, BusinessError> {
        self.ready()?;
        query.validate()?;
        let sql = Self::statement(IdentitySearchQuery::KIND)?;
        let rows = sqlx::query(sql)
            .bind(&query.company_id)
            .bind(query.window.from_ms)
            .bind(query.window.to_exclusive_ms)
            .bind(query.query.as_deref())
            .bind(query.query.as_deref())
            .bind(query.cursor_at)
            .bind(query.cursor_at)
            .bind(query.cursor_at)
            .bind(query.cursor_id.as_deref())
            .bind(query.bind_limit())
            .fetch_all(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        rows.into_iter().map(|row| identity_row(&row)).collect()
    }

    pub async fn identity_read(
        &mut self,
        company_id: &str,
        window_from_ms: i64,
        window_to_exclusive_ms: i64,
        id: &str,
    ) -> Result<Option<IdentityChangeEvidenceRow>, BusinessError> {
        self.ready()?;
        let sql = Self::statement(IDENTITY_READ_KIND)?;
        let rows = sqlx::query(sql)
            .bind(company_id)
            .bind(window_from_ms)
            .bind(window_to_exclusive_ms)
            .bind(id)
            .fetch_all(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        rows.first().map(identity_row).transpose()
    }
}

fn duplicate_row(row: &sqlx::postgres::PgRow) -> Result<DuplicateReviewEvidenceRow, BusinessError> {
    Ok(DuplicateReviewEvidenceRow {
        id: row.try_get("id").map_err(|_| unavailable())?,
        left_name: row.try_get("left_name").map_err(|_| unavailable())?,
        left_code: row.try_get("left_code").map_err(|_| unavailable())?,
        right_name: row.try_get("right_name").map_err(|_| unavailable())?,
        right_code: row.try_get("right_code").map_err(|_| unavailable())?,
        status: row.try_get("status").map_err(|_| unavailable())?,
        created_at: row.try_get("created_at").map_err(|_| unavailable())?,
        updated_at: row.try_get("updated_at").map_err(|_| unavailable())?,
        version: row.try_get("version").map_err(|_| unavailable())?,
    })
}

fn identity_row(row: &sqlx::postgres::PgRow) -> Result<IdentityChangeEvidenceRow, BusinessError> {
    Ok(IdentityChangeEvidenceRow {
        id: row.try_get("id").map_err(|_| unavailable())?,
        change_id: row.try_get("change_id").map_err(|_| unavailable())?,
        action: row.try_get("action").map_err(|_| unavailable())?,
        customer_version: row.try_get("customer_version").map_err(|_| unavailable())?,
        created_at: row.try_get("created_at").map_err(|_| unavailable())?,
        version: row.try_get("version").map_err(|_| unavailable())?,
        change_status: row.try_get("change_status").map_err(|_| unavailable())?,
        change_version: row.try_get("change_version").map_err(|_| unavailable())?,
        customer_name: row.try_get("customer_name").map_err(|_| unavailable())?,
        customer_code: row.try_get("customer_code").map_err(|_| unavailable())?,
    })
}

impl ExecutiveSource for PgExecutive<'_> {
    fn metric_rows<'a>(
        &'a mut self,
        query: &'a ExecutiveMetricQuery,
    ) -> ExecutiveFuture<'a, Vec<RawMetricRow>> {
        Box::pin(async move { self.metric_rows(query).await })
    }
    fn duplicate_search<'a>(
        &'a mut self,
        query: &'a DuplicateSearchQuery,
    ) -> ExecutiveFuture<'a, Vec<DuplicateReviewEvidenceRow>> {
        Box::pin(async move { self.duplicate_search(query).await })
    }
    fn duplicate_read<'a>(
        &'a mut self,
        company_id: &'a str,
        id: &'a str,
    ) -> ExecutiveFuture<'a, Option<DuplicateReviewEvidenceRow>> {
        Box::pin(async move { self.duplicate_read(company_id, id).await })
    }
    fn identity_search<'a>(
        &'a mut self,
        query: &'a IdentitySearchQuery,
    ) -> ExecutiveFuture<'a, Vec<IdentityChangeEvidenceRow>> {
        Box::pin(async move { self.identity_search(query).await })
    }
    fn identity_read<'a>(
        &'a mut self,
        company_id: &'a str,
        window_from_ms: i64,
        window_to_exclusive_ms: i64,
        id: &'a str,
    ) -> ExecutiveFuture<'a, Option<IdentityChangeEvidenceRow>> {
        Box::pin(async move {
            self.identity_read(company_id, window_from_ms, window_to_exclusive_ms, id)
                .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::owner_read_sql::{
        RD_EXEC_DUPLICATE_READ, RD_EXEC_DUPLICATE_SEARCH, RD_EXEC_IDENTITY_READ,
        RD_EXEC_IDENTITY_SEARCH,
    };

    #[test]
    fn statements_are_fixed_selects_with_exact_binds() {
        for (kind, binds) in [
            (DuplicateSearchQuery::KIND, 8),
            (DUPLICATE_READ_KIND, 2),
            (IdentitySearchQuery::KIND, 10),
            (IDENTITY_READ_KIND, 4),
        ] {
            let read = read_statement(kind).expect("registered read kind");
            assert_eq!(read.kind, kind);
            assert_eq!(read.bind_count, binds, "{kind}");
            assert!(read.sql.starts_with("SELECT"), "{kind}: {}", read.sql);
            assert!(!read.sql.contains('?'), "{kind} uses $n placeholders");
            for banned in ["INSERT", "DELETE FROM", "UPDATE ", "LOCK TABLE"] {
                assert!(
                    !read.sql.to_uppercase().contains(banned),
                    "{kind}: {banned}"
                );
            }
        }
        assert_eq!(RD_EXEC_DUPLICATE_SEARCH, DuplicateSearchQuery::KIND);
        assert_eq!(RD_EXEC_DUPLICATE_READ, DUPLICATE_READ_KIND);
        assert_eq!(RD_EXEC_IDENTITY_SEARCH, IdentitySearchQuery::KIND);
        assert_eq!(RD_EXEC_IDENTITY_READ, IDENTITY_READ_KIND);
    }

    #[test]
    fn metric_statements_are_fixed_selects() {
        for kind in [
            "customer_authority_rd_duplicate_reviews_pending",
            "customer_authority_rd_identity_change_events_month",
            "customer_authority_rd_identity_change_events_action",
        ] {
            let read = read_statement(kind).expect("registered read kind");
            assert!(read.sql.starts_with("SELECT"), "{kind}");
            assert!(read.sql.contains("count(*)::text value"), "{kind}");
            assert!(!read.sql.contains('?'), "{kind} uses $n placeholders");
        }
    }
}
