//! Owner-local legacy-journal fence for Workflow flow reads.
//!
//! Exact Rust port of the retained TypeScript
//! `requireLegacyFinanceJournal` (`adapters/document-purchases.ts`):
//! a journal the native Field workflow owns (the
//! `erpx_finance_field_journal_owned` database predicate over
//! `finance_rd_document_legacy_field_journal`) is refused with
//! `NATIVE_FIELD_JOURNAL_FLOW_REQUIRED`; every other journal —
//! including a missing one, which the caller's document read then
//! 404s — passes. There is no purchase check and no access fact:
//! journal has no document decoration.
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// Retained `requireLegacyFinanceJournal(database, actor, id)` read
/// half. `actor` is narrowed to the company the predicate binds.
pub async fn require_journal_flow_read(
    connection: &mut PgConnection,
    company_id: &str,
    id: &str,
) -> TxResult<()> {
    let native: bool =
        sqlx::query_scalar("SELECT erpx_finance_field_journal_owned($1,$2) AS native")
            .bind(id)
            .bind(company_id)
            .fetch_one(&mut *connection)
            .await?;
    if native {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "NATIVE_FIELD_JOURNAL_FLOW_REQUIRED",
            "Use the native Field journal workflow.",
        )
        .into());
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
             ('chart-1','company','Main chart','THB','system',0,0);\
             INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES \
             ('period-1','company','2026-01','2026-01-01','2026-01-31',1);\
             INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,status,created_by,created_at,updated_at) VALUES \
             ('journal-manual','company','chart-1','period-1','J1','2026-01-15','THB','manual','draft','creator-user',1,1),\
             ('journal-field','company','chart-1','period-1','J2','2026-01-15','THB','field_service_parts','draft','creator-user',1,1);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn legacy_field_journal_fence() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();

            // Manual and missing journals pass (the document read
            // 404s a missing journal downstream, like the retained path).
            require_journal_flow_read(&mut transaction, "company", "journal-manual")
                .await
                .unwrap();
            require_journal_flow_read(&mut transaction, "company", "journal-missing")
                .await
                .unwrap();
            require_journal_flow_read(&mut transaction, "other-co", "journal-field")
                .await
                .unwrap();

            // Native Field-owned journals are refused loudly.
            let error = require_journal_flow_read(&mut transaction, "company", "journal-field")
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Unavailable);
                    assert_eq!(error.code, "NATIVE_FIELD_JOURNAL_FLOW_REQUIRED");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
