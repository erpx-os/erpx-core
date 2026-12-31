#![allow(dead_code)]
#[path = "support.rs"]
mod fixture;

use erpx_finance_server::public::finance_owner_write_application::execute_command;
use erpx_finance_server::public::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId};
use serde_json::{Value, json};
use sqlx::PgConnection;

const SOURCE_TYPE: &str = "rollback0300_snapshot";
const AMOUNT_KIND: &str = "amount";

async fn seed(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
         ('co','company','co','Rollback Co',NULL,'co',NULL,'active',1)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn money_values(source_id: &str) -> Vec<Value> {
    vec![
        json!("co"),
        json!(SOURCE_TYPE),
        json!(source_id),
        json!(AMOUNT_KIND),
        json!("2026-01-01"),
        json!("USD"),
        json!(2),
        json!(100),
        json!(100),
        Value::Null,
        json!(false),
        json!(10),
    ]
}

async fn execute_once(
    connection: &mut PgConnection,
    key: &str,
    values: Vec<Value>,
) -> Result<u64, PgTransactionError<BusinessError>> {
    let mut repository =
        PgFinanceOwnerWriteRepository::new(connection, CompanyId::new("co").unwrap());
    repository
        .set_actor("maker-1", "assign-maker")
        .map_err(PgTransactionError::Business)?;
    let outcome = execute_command("money_snapshot_insert", values, key, 10, &mut repository)
        .await
        .map_err(PgTransactionError::Business)?;
    Ok(outcome.rows)
}

async fn counts(pool: &DatabasePool, key: &str, source_id: &str) -> (i64, i64, i64, i64) {
    let mut conn = pool.raw().acquire().await.unwrap();
    let snapshots: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM money_transaction_snapshots WHERE company_id=$1 AND source_type=$2 AND source_id=$3 AND amount_kind=$4",
    )
    .bind("co")
    .bind(SOURCE_TYPE)
    .bind(source_id)
    .bind(AMOUNT_KIND)
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    let receipts: i64 =
        sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id=$1")
            .bind(key)
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    let audit: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE command_id=$1")
        .bind(key)
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    let outbox: i64 = sqlx::query_scalar("SELECT count(*) FROM outbox_events WHERE command_id=$1")
        .bind(key)
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    (snapshots, receipts, audit, outbox)
}

#[tokio::test]
async fn money_snapshot_commit_persists_snapshot_receipt_audit_outbox_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let key = "rollback0300-commit-key";
        let source_id = "rollback0300-commit-source";
        assert_eq!(counts(&pool, key, source_id).await, (0, 0, 0, 0));
        let values = money_values(source_id);
        let unit_key = key.to_owned();
        let result: Result<u64, PgTransactionError<BusinessError>> =
            PgUnitOfWork::new(pool.clone())
                .run(TransactionOptions::default(), move |connection| {
                    let unit_key = unit_key.clone();
                    let values = values.clone();
                    Box::pin(async move { execute_once(connection, &unit_key, values).await })
                })
                .await;
        assert_eq!(result.unwrap(), 1);
        assert_eq!(counts(&pool, key, source_id).await, (1, 1, 1, 1));
    })
    .await;
}

#[tokio::test]
async fn money_snapshot_second_write_failure_rolls_back_whole_unit_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let first_key = "rollback0300-rollback-key";
        let second_key = "rollback0300-rollback-key-2";
        let source_id = "rollback0300-rollback-source";
        assert_eq!(counts(&pool, first_key, source_id).await, (0, 0, 0, 0));
        let first_values = money_values(source_id);
        let duplicate_values = money_values(source_id);
        let first_unit_key = first_key.to_owned();
        let second_unit_key = second_key.to_owned();
        let result: Result<u64, PgTransactionError<BusinessError>> =
            PgUnitOfWork::new(pool.clone())
                .run(TransactionOptions::default(), move |connection| {
                    let first_unit_key = first_unit_key.clone();
                    let second_unit_key = second_unit_key.clone();
                    let first_values = first_values.clone();
                    let duplicate_values = duplicate_values.clone();
                    Box::pin(async move {
                        execute_once(connection, &first_unit_key, first_values).await?;
                        execute_once(connection, &second_unit_key, duplicate_values).await?;
                        Ok(1_u64)
                    })
                })
                .await;
        assert!(matches!(result, Err(PgTransactionError::Business(_))));
        assert_eq!(counts(&pool, first_key, source_id).await, (0, 0, 0, 0));
        assert_eq!(counts(&pool, second_key, source_id).await, (0, 0, 0, 0));
    })
    .await;
}
