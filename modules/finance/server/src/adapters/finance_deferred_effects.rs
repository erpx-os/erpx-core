//! Owner-side executor for the retained TypeScript
//! `flushFinanceDeferredEffects` (`adapters/finance-transactions.ts`):
//! materialize deferred book effects inside the caller's transaction
//! before post-write revalidation rechecks.
//!
//! Order is load-bearing and mirrors TS exactly:
//! 1. `SET CONSTRAINTS finance_book_projection IMMEDIATE` — fire the
//!    deferred book-projection trigger now, while financial-event and
//!    final-line constraints are still deferred, so a posted header's
//!    child journal is captured complete (exactly as at commit);
//! 2. `SET CONSTRAINTS finance_book_projection DEFERRED` — restore
//!    deferral for any later book writes in the same unit;
//! 3. `SET CONSTRAINTS ALL IMMEDIATE` — fire every remaining deferred
//!    constraint trigger (including DEFERRABLE INITIALLY DEFERRED
//!    owner triggers) so violations surface here, inside the unit,
//!    while the caller can still roll back — not at COMMIT after
//!    rechecks have passed.
//!
//! Statements execute verbatim from the native finance lock-plan
//! registry (`native_finance_lock_sql`); no SQL is retyped here.
//! The caller owns the transaction: this fn opens none, commits
//! none, and propagates errors unchanged. Outside a transaction the
//! first statement fails loud (`SET CONSTRAINTS` requires one),
//! exactly as the TS statements did.
use crate::adapters::native_finance_lock_sql::{
    FINANCE_LOCK_ALL_CONSTRAINTS_IMMEDIATE, FINANCE_LOCK_BOOK_PROJECTION_DEFERRED,
    FINANCE_LOCK_BOOK_PROJECTION_IMMEDIATE, lock_statement,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

/// Retained flush statement kinds, in TS execution order.
pub const FINANCE_DEFERRED_EFFECT_KINDS: [&str; 3] = [
    FINANCE_LOCK_BOOK_PROJECTION_IMMEDIATE,
    FINANCE_LOCK_BOOK_PROJECTION_DEFERRED,
    FINANCE_LOCK_ALL_CONSTRAINTS_IMMEDIATE,
];

/// Execute the three deferred-effect statements verbatim, in
/// retained order, on the caller's connection/transaction.
pub async fn flush_finance_deferred_effects(connection: &mut PgConnection) -> Result<(), Error> {
    for kind in FINANCE_DEFERRED_EFFECT_KINDS {
        let statement = lock_statement(kind).expect("registered finance deferred effect");
        sqlx::query(sqlx::AssertSqlSafe(statement.sql))
            .execute(&mut *connection)
            .await?;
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
    use crate::adapters::native_finance_lock_sql::lock_statement;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;

    #[test]
    fn deferred_effect_plans_match_typescript_order_and_text() {
        let expected = [
            (
                FINANCE_LOCK_BOOK_PROJECTION_IMMEDIATE,
                "SET CONSTRAINTS finance_book_projection IMMEDIATE",
            ),
            (
                FINANCE_LOCK_BOOK_PROJECTION_DEFERRED,
                "SET CONSTRAINTS finance_book_projection DEFERRED",
            ),
            (
                FINANCE_LOCK_ALL_CONSTRAINTS_IMMEDIATE,
                "SET CONSTRAINTS ALL IMMEDIATE",
            ),
        ];
        assert_eq!(FINANCE_DEFERRED_EFFECT_KINDS.len(), expected.len());
        for ((kind, sql), selected) in expected.iter().zip(FINANCE_DEFERRED_EFFECT_KINDS) {
            assert_eq!(selected, *kind);
            let statement = lock_statement(kind).expect("registered finance lock plan");
            assert_eq!(statement.sql, *sql);
            assert_eq!(statement.bind_count, 0);
        }
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn deferred_violation_surfaces_at_flush_not_commit() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();

            // Success path: flush inside a unit with a pending (valid)
            // deferred-relevant write is a no-op effect.
            let mut transaction = connection.begin().await.unwrap();
            flush_finance_deferred_effects(&mut transaction).await.unwrap();
            transaction.rollback().await.unwrap();

            // Violation path: a DEFERRABLE INITIALLY DEFERRED trigger
            // that raises must surface at flush (ALL IMMEDIATE), inside
            // the unit, not at COMMIT.
            let mut transaction = connection.begin().await.unwrap();
            sqlx::raw_sql(
                "CREATE TEMP TABLE flush_probe(id INT PRIMARY KEY);\
                 CREATE FUNCTION flush_probe_fail() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'flush-probe-violation'; END $$;\
                 CREATE CONSTRAINT TRIGGER flush_probe_c AFTER INSERT ON flush_probe DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION flush_probe_fail();",
            )
            .execute(&mut *transaction)
            .await
            .unwrap();
            sqlx::query("INSERT INTO flush_probe(id) VALUES(1)")
                .execute(&mut *transaction)
                .await
                .unwrap();
            let error = flush_finance_deferred_effects(&mut transaction)
                .await
                .unwrap_err();
            match &error {
                PgTransactionError::Persistence(persistence) => {
                    // RAISE EXCEPTION surfaces as SQLSTATE P0001 at flush.
                    assert_eq!(persistence.sql_state().as_deref(), Some("P0001"), "{persistence:?}");
                }
                PgTransactionError::Business(error) => {
                    panic!("database violation must stay persistence, got {error:?}")
                }
            }
            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
