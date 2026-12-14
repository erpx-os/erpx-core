//! sqlx execution for the R3 page-layout read. The statement is the
//! byte-identical retained TypeScript projection with `?` replaced by sqlx's
//! `$n`; it is owned by this crate and never crosses the transport.

use crate::adapters::native_r3_page_layouts_read::application::{
    PageLayoutsCommandPort, PageLayoutsReadPort, ReadFuture,
};
use crate::adapters::native_r3_page_layouts_read::domain::{
    CommandQuery, ReadQuery, idempotency_conflict, layout_json, project_snapshot, replay_snapshot,
    version_conflict,
};
use crate::adapters::page_layouts_read::{PageLayoutRow, read_page_layout_rows, select_layouts};
use crate::domain::page_layouts::PageLayoutAction;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::Row;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORK_LAYOUT_UNAVAILABLE",
        "The native Work layout is unavailable.",
    )
}

fn transaction(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Pg-backed owner reader. Composition injects one Holding-scoped pool; the
/// shared unit gives the read the same serializable snapshot as other Work
/// owner adapters. No authority is granted here.
pub struct PgPageLayoutRead {
    pool: DatabasePool,
}

impl PgPageLayoutRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl PageLayoutsReadPort for PgPageLayoutRead {
    fn read(&self, query: ReadQuery) -> ReadFuture<'_, Vec<PageLayoutRow>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = query.company;
        let page_key = query.page_key;
        let user = query.user;
        let base = query.base;
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let page_key = page_key.clone();
                let user = user.clone();
                let base = base.clone();
                Box::pin(async move {
                    read_page_layout_rows(&mut *connection, &company, &page_key, &user, &base).await
                })
            })
            .await
            .map_err(transaction)
        })
    }
}

/// Retained `wp_lock_page_layout` plan (`LOCK_PAGE_LAYOUT` in
/// `domain/native_read_registry.rs`) with `?` rewritten to `$1`.
pub const PAGE_LAYOUT_LOCK_SQL: &str = "SELECT pg_advisory_xact_lock(hashtextextended($1,0))";

/// Retained `wp_rd_page_layout_receipt` plan with `?` rewritten to `$1`.
pub const PAGE_LAYOUT_RECEIPT_SQL: &str =
    "SELECT request_hash,result_json FROM page_layout_receipts WHERE id=$1";

/// Retained `wp_page_layout_save` statement (`adapters/owner_write_postgres.rs`
/// `WP_PAGE_LAYOUT_SAVE`), including its conflict target.
pub const PAGE_LAYOUT_SAVE_SQL: &str = "INSERT INTO page_layouts(company_id,owner_id,workspace_base,page_key,layout_json,version,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(company_id,owner_id,workspace_base,page_key) DO UPDATE SET layout_json=excluded.layout_json,version=excluded.version,updated_at=excluded.updated_at";

/// Retained `wp_page_layout_receipt_save` statement
/// (`WP_PAGE_LAYOUT_RECEIPT_SAVE` in the owner-write adapter).
pub const PAGE_LAYOUT_RECEIPT_SAVE_SQL: &str = "INSERT INTO page_layout_receipts(id,request_hash,result_json,actor_id,company_id,workspace_base,page_key,action,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)";

fn action_str(action: PageLayoutAction) -> &'static str {
    match action {
        PageLayoutAction::Save => "save",
        PageLayoutAction::Reset => "reset",
        PageLayoutAction::Publish => "publish",
    }
}

fn read_query(query: &CommandQuery) -> ReadQuery {
    ReadQuery {
        company: query.company.clone(),
        page_key: query.page_key.clone(),
        user: query.user.clone(),
        base: query.base.clone(),
        allowed_widget_ids: query.allowed_widget_ids.clone(),
        can_publish: query.can_publish,
    }
}

/// Pg-backed owner writer. One transaction proves the retained holding
/// command sequence: advisory lock on `company:base:pageKey`, receipt
/// replay/conflict, expected-version fence, layout upsert, re-read and
/// receipt insert. `run_once` keeps the admitted transaction single-shot,
/// matching the retained `db.transaction` call. No authority is granted
/// here: composition resolved the verified context before dispatch.
pub struct PgPageLayoutCommand {
    pool: DatabasePool,
}

impl PgPageLayoutCommand {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl PageLayoutsCommandPort for PgPageLayoutCommand {
    fn command(
        &self,
        query: CommandQuery,
        request_hash: String,
        now: i64,
    ) -> ReadFuture<'_, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let query = query.clone();
                let request_hash = request_hash.clone();
                Box::pin(async move {
                    let scope = format!("{}:{}:{}", query.company, query.base, query.page_key);
                    sqlx::query(PAGE_LAYOUT_LOCK_SQL)
                        .bind(scope)
                        .execute(&mut *connection)
                        .await?;
                    let prior = sqlx::query(PAGE_LAYOUT_RECEIPT_SQL)
                        .bind(&query.key)
                        .fetch_optional(&mut *connection)
                        .await?;
                    if let Some(prior) = prior {
                        let prior_hash: String = prior.try_get("request_hash")?;
                        if prior_hash != request_hash {
                            return Err(idempotency_conflict().into());
                        }
                        let result_json: String = prior.try_get("result_json")?;
                        return replay_snapshot(
                            &result_json,
                            &query.allowed_widget_ids,
                            query.can_publish,
                        )
                        .map_err(PgTransactionError::from);
                    }
                    let before_rows = read_page_layout_rows(
                        &mut *connection,
                        &query.company,
                        &query.page_key,
                        &query.user,
                        &query.base,
                    )
                    .await?;
                    let (personal_row, organization_row) =
                        select_layouts(&before_rows, &query.user);
                    let publish = query.input.action == PageLayoutAction::Publish;
                    let current = if publish {
                        organization_row.map_or(0, |row| row.version)
                    } else {
                        personal_row.map_or(0, |row| row.version)
                    };
                    if current != query.input.expected_version {
                        return Err(version_conflict().into());
                    }
                    let value = if query.input.action == PageLayoutAction::Reset {
                        None
                    } else {
                        query.input.layout.as_ref().map(layout_json)
                    };
                    let owner = if publish {
                        "organization"
                    } else {
                        query.user.as_str()
                    };
                    let owner_base = if publish { "*" } else { query.base.as_str() };
                    sqlx::query(PAGE_LAYOUT_SAVE_SQL)
                        .bind(&query.company)
                        .bind(owner)
                        .bind(owner_base)
                        .bind(&query.page_key)
                        .bind(value)
                        .bind(current + 1)
                        .bind(now)
                        .execute(&mut *connection)
                        .await?;
                    let after_rows = read_page_layout_rows(
                        &mut *connection,
                        &query.company,
                        &query.page_key,
                        &query.user,
                        &query.base,
                    )
                    .await?;
                    let after = project_snapshot(&after_rows, &read_query(&query))?;
                    sqlx::query(PAGE_LAYOUT_RECEIPT_SAVE_SQL)
                        .bind(&query.key)
                        .bind(&request_hash)
                        .bind(serde_json::to_string(&after).unwrap_or_default())
                        .bind(&query.user)
                        .bind(&query.company)
                        .bind(&query.base)
                        .bind(&query.page_key)
                        .bind(action_str(query.input.action))
                        .bind(now)
                        .execute(&mut *connection)
                        .await?;
                    Ok(after)
                })
            })
            .await
            .map_err(transaction)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::page_layouts_read::PAGE_LAYOUTS_READ_SQL;

    #[test]
    fn owner_statement_is_the_retained_predicate_and_projection() {
        // The pinned literal is the TypeScript statement with `?` -> `$n`.
        assert_eq!(
            PAGE_LAYOUTS_READ_SQL,
            "SELECT owner_id,layout_json,version FROM page_layouts WHERE company_id=$1 AND page_key=$2 AND ((owner_id=$3 AND workspace_base=$4) OR (owner_id=$5 AND workspace_base=$6))"
        );
        assert_eq!(PAGE_LAYOUTS_READ_SQL.matches('$').count(), 6);
    }

    #[test]
    fn persistence_failures_are_unavailable_not_leaked_details() {
        let error = transaction(PgTransactionError::Persistence(
            erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                "pool_unavailable",
            ),
        ));
        assert_eq!(error.code, "WORK_LAYOUT_UNAVAILABLE");
    }

    #[test]
    fn command_statements_are_the_retained_owner_sql() {
        assert_eq!(
            PAGE_LAYOUT_LOCK_SQL,
            "SELECT pg_advisory_xact_lock(hashtextextended($1,0))"
        );
        assert_eq!(
            PAGE_LAYOUT_RECEIPT_SQL,
            "SELECT request_hash,result_json FROM page_layout_receipts WHERE id=$1"
        );
        assert_eq!(
            PAGE_LAYOUT_SAVE_SQL,
            "INSERT INTO page_layouts(company_id,owner_id,workspace_base,page_key,layout_json,version,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(company_id,owner_id,workspace_base,page_key) DO UPDATE SET layout_json=excluded.layout_json,version=excluded.version,updated_at=excluded.updated_at"
        );
        assert_eq!(
            PAGE_LAYOUT_RECEIPT_SAVE_SQL,
            "INSERT INTO page_layout_receipts(id,request_hash,result_json,actor_id,company_id,workspace_base,page_key,action,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)"
        );
    }

    #[test]
    fn conflicts_keep_their_retained_codes() {
        assert_eq!(idempotency_conflict().code, "IDEMPOTENCY_CONFLICT");
        assert_eq!(version_conflict().code, "VERSION_CONFLICT");
        let business = transaction(PgTransactionError::Business(version_conflict()));
        assert_eq!(business.code, "VERSION_CONFLICT");
    }
}
