#![allow(dead_code)]
#[path = "support.rs"]
mod fixture;

use erpx_finance_server::public::finance_owner_write_application::{
    OwnerWriteRepository, execute_command,
};
use erpx_finance_server::public::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::time::Duration;
use tokio::sync::watch;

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

async fn pref_once(
    connection: &mut PgConnection,
    key: &str,
    hash: &str,
    currency: &str,
    authority: &Value,
) -> Result<u64, PgTransactionError<BusinessError>> {
    let mut repository =
        PgFinanceOwnerWriteRepository::new(connection, CompanyId::new("co").unwrap());
    repository
        .set_actor("maker-1", "assign-maker")
        .map_err(PgTransactionError::Business)?;
    {
        let target = repository.envelope_mut();
        target.operation = Some("money.preference.set".to_owned());
        target.record_id = Some("co:user-1".to_owned());
        target.request_hash = Some(hash.to_owned());
        target.result = Some(json!({"currency": currency}));
        target.authority = Some(authority.clone());
    }
    let values = vec![json!("co"), json!("user-1"), json!(currency), json!(10)];
    let outcome = execute_command(
        "currency_preference_insert",
        values,
        key,
        10,
        &mut repository,
    )
    .await
    .map_err(PgTransactionError::Business)?;
    Ok(outcome.rows)
}

async fn pref_unit(
    pool: &DatabasePool,
    key: &str,
    hash: &str,
    currency: &str,
    authority: &Value,
) -> Result<u64, PgTransactionError<BusinessError>> {
    let key = key.to_owned();
    let hash = hash.to_owned();
    let currency = currency.to_owned();
    let authority = authority.clone();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let key = key.clone();
            let hash = hash.clone();
            let currency = currency.clone();
            let authority = authority.clone();
            Box::pin(async move { pref_once(connection, &key, &hash, &currency, &authority).await })
        })
        .await
}

fn assert_conflict<T>(result: &Result<T, PgTransactionError<BusinessError>>) {
    match result {
        Err(PgTransactionError::Business(error)) => {
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "CONFLICT");
        }
        _ => panic!("duplicate generic present envelope must fail with CONFLICT"),
    }
}

fn assert_idempotency_conflict<T>(result: &Result<T, PgTransactionError<BusinessError>>) {
    match result {
        Err(PgTransactionError::Business(error)) => {
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
        }
        _ => panic!("mismatched generic present envelope must fail with IDEMPOTENCY_CONFLICT"),
    }
}

async fn pref_counts(pool: &DatabasePool, key: &str) -> (i64, i64, i64, i64) {
    let mut conn = pool.raw().acquire().await.unwrap();
    let prefs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM user_currency_preferences WHERE company_id=$1 AND user_id=$2",
    )
    .bind("co")
    .bind("user-1")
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
    (prefs, receipts, audit, outbox)
}

async fn pref_state(pool: &DatabasePool) -> Option<(String, i64)> {
    let mut conn = pool.raw().acquire().await.unwrap();
    let row = sqlx::query(
        "SELECT display_currency, version FROM user_currency_preferences \
         WHERE company_id=$1 AND user_id=$2",
    )
    .bind("co")
    .bind("user-1")
    .fetch_optional(&mut *conn)
    .await
    .unwrap()?;
    let currency: String = row.get(0);
    let version: i64 = row.get(1);
    Some((currency, version))
}

async fn pref_result(pool: &DatabasePool, key: &str) -> Option<Value> {
    let mut conn = pool.raw().acquire().await.unwrap();
    let text: Option<String> =
        sqlx::query_scalar("SELECT result_json FROM command_receipts WHERE command_id=$1")
            .bind(key)
            .fetch_optional(&mut *conn)
            .await
            .unwrap()?;
    text.map(|value| serde_json::from_str(&value).unwrap())
}

async fn pref_authority(pool: &DatabasePool, key: &str) -> Option<Value> {
    let mut conn = pool.raw().acquire().await.unwrap();
    let text: Option<String> =
        sqlx::query_scalar("SELECT authority_json FROM command_receipts WHERE command_id=$1")
            .bind(key)
            .fetch_optional(&mut *conn)
            .await
            .unwrap()?;
    text.map(|value| serde_json::from_str(&value).unwrap())
}

#[tokio::test]
async fn generic_present_duplicate_conflicts_without_second_effect_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let key = "rtest29-dup-key";
        let hash_a = "a".repeat(64);
        let hash_b = "b".repeat(64);
        let authority = json!({"companyId": "co"});
        let other_authority = json!({"companyId": "other"});
        assert_eq!(pref_counts(&pool, key).await, (0, 0, 0, 0));
        assert_eq!(pref_unit(&pool, key, &hash_a, "THB", &authority).await.unwrap(), 1);
        assert_eq!(pref_counts(&pool, key).await, (1, 1, 1, 1));
        assert_eq!(pref_state(&pool).await, Some(("THB".to_owned(), 1)));
        assert_eq!(
            pref_result(&pool, key).await,
            Some(json!({"currency": "THB"}))
        );
        assert_eq!(pref_authority(&pool, key).await, Some(authority.clone()));
        let duplicate = pref_unit(&pool, key, &hash_a, "THB", &authority).await;
        assert_conflict(&duplicate);
        assert_eq!(pref_counts(&pool, key).await, (1, 1, 1, 1));
        assert_eq!(pref_state(&pool).await, Some(("THB".to_owned(), 1)));
        assert_eq!(
            pref_result(&pool, key).await,
            Some(json!({"currency": "THB"}))
        );
        let hash_mismatch = pref_unit(&pool, key, &hash_b, "THB", &authority).await;
        assert_idempotency_conflict(&hash_mismatch);
        let result_mismatch = pref_unit(&pool, key, &hash_a, "USD", &authority).await;
        assert_idempotency_conflict(&result_mismatch);
        let authority_mismatch = pref_unit(&pool, key, &hash_a, "THB", &other_authority).await;
        assert_idempotency_conflict(&authority_mismatch);
        assert_eq!(pref_counts(&pool, key).await, (1, 1, 1, 1));
        assert_eq!(pref_state(&pool).await, Some(("THB".to_owned(), 1)));
        assert_eq!(
            pref_result(&pool, key).await,
            Some(json!({"currency": "THB"}))
        );
    })
    .await;
}

#[tokio::test]
async fn generic_present_suppressed_receipt_rolls_back_unit_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let key = "rtest29-roll-key";
        let hash = "a".repeat(64);
        let authority = json!({"companyId": "co"});
        let unit_key = key.to_owned();
        let unit_hash = hash.clone();
        let unit_authority = authority.clone();
        let result: Result<u64, PgTransactionError<BusinessError>> =
            PgUnitOfWork::new(pool.clone())
                .run(TransactionOptions::default(), move |connection| {
                    let unit_key = unit_key.clone();
                    let unit_hash = unit_hash.clone();
                    let unit_authority = unit_authority.clone();
                    Box::pin(async move {
                        pref_once(connection, &unit_key, &unit_hash, "THB", &unit_authority).await?;
                        pref_once(connection, &unit_key, &unit_hash, "THB", &unit_authority).await?;
                        Ok(1_u64)
                    })
                })
                .await;
        assert_conflict(&result);
        assert_eq!(pref_counts(&pool, key).await, (0, 0, 0, 0));
        assert_eq!(pref_state(&pool).await, None);
        assert_eq!(pref_result(&pool, key).await, None);
        assert_eq!(pref_unit(&pool, key, &hash, "THB", &authority).await.unwrap(), 1);
        assert_eq!(pref_counts(&pool, key).await, (1, 1, 1, 1));
        assert_eq!(pref_state(&pool).await, Some(("THB".to_owned(), 1)));
        assert_eq!(
            pref_result(&pool, key).await,
            Some(json!({"currency": "THB"}))
        );
    })
    .await;
}

fn assert_race_loser_contract(error: &PgTransactionError<BusinessError>) {
    match error {
        PgTransactionError::Business(error) => {
            assert!(
                error.code == "CONFLICT"
                    || error.code == "FINANCE_OWNER_WRITE_UNAVAILABLE"
                    || error.code == "FINANCE_OWNER_WRITE_SERIALIZATION_RETRYABLE",
                "unexpected race loser code {}",
                error.code
            );
        }
        _ => panic!("concurrent loser must fail with a business error"),
    }
}

#[tokio::test]
async fn generic_present_concurrent_duplicate_one_effect_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let key = "rconc37-race-key";
        let hash = "a".repeat(64);
        let authority = json!({"companyId": "co"});
        assert_eq!(pref_counts(&pool, key).await, (0, 0, 0, 0));
        let (inside_tx, mut inside_rx) = watch::channel(false);
        let (snapshot_tx, mut snapshot_rx) = watch::channel(false);
        let (release_tx, release_rx) = watch::channel(false);
        let winner_task = tokio::spawn({
            let pool = pool.clone();
            let key = key.to_owned();
            let hash = hash.clone();
            let authority = authority.clone();
            let inside_tx = inside_tx.clone();
            let release_rx = release_rx.clone();
            async move {
                PgUnitOfWork::new(pool)
                    .run(TransactionOptions::default(), move |connection| {
                        let key = key.clone();
                        let hash = hash.clone();
                        let authority = authority.clone();
                        let inside_tx = inside_tx.clone();
                        let mut release_rx = release_rx.clone();
                        Box::pin(async move {
                            let rows =
                                pref_once(connection, &key, &hash, "THB", &authority).await?;
                            let _ = inside_tx.send(true);
                            let _ = tokio::time::timeout(
                                Duration::from_secs(10),
                                release_rx.wait_for(|open| *open),
                            )
                            .await
                            .expect("concurrent winner release exceeded bound");
                            Ok(rows)
                        })
                    })
                    .await
            }
        });
        tokio::time::timeout(Duration::from_secs(10), inside_rx.wait_for(|open| *open))
            .await
            .expect("concurrent winner did not reach gate")
            .expect("winner gate closed");
        let loser_task = tokio::spawn({
            let pool = pool.clone();
            let key = key.to_owned();
            let hash = hash.clone();
            let authority = authority.clone();
            let snapshot_tx = snapshot_tx.clone();
            async move {
                PgUnitOfWork::new(pool)
                    .run(TransactionOptions::default(), move |connection| {
                        let key = key.clone();
                        let hash = hash.clone();
                        let authority = authority.clone();
                        let snapshot_tx = snapshot_tx.clone();
                        Box::pin(async move {
                            let seen: i64 = sqlx::query_scalar(
                                "SELECT count(*) FROM command_receipts WHERE command_id=$1",
                            )
                            .bind(key.as_str())
                            .fetch_one(&mut *connection)
                            .await
                            .expect("loser snapshot read failed");
                            let _ = seen;
                            let _ = snapshot_tx.send(true);
                            pref_once(connection, &key, &hash, "THB", &authority).await
                        })
                    })
                    .await
            }
        });
        tokio::time::timeout(Duration::from_secs(10), snapshot_rx.wait_for(|open| *open))
            .await
            .expect("concurrent loser did not snapshot")
            .expect("loser gate closed");
        let _ = release_tx.send(true);
        let (winner_join, loser_join) = tokio::time::timeout(Duration::from_secs(30), async {
            tokio::join!(winner_task, loser_task)
        })
        .await
        .expect("concurrent duplicate workers exceeded bound");
        let winner_result = winner_join.expect("concurrent winner task panicked");
        let loser_result = loser_join.expect("concurrent loser task panicked");
        let (winner_rows, loser_error) = match (winner_result, loser_result) {
            (Ok(rows), Err(loser)) => (rows, loser),
            (Err(loser), Ok(rows)) => (rows, loser),
            (Ok(_), Ok(_)) => panic!("concurrent duplicates both succeeded"),
            (Err(first), Err(second)) => {
                panic!("concurrent duplicates both failed: {first:?} {second:?}")
            }
        };
        assert_eq!(winner_rows, 1);
        assert_race_loser_contract(&loser_error);
        assert_eq!(pref_counts(&pool, key).await, (1, 1, 1, 1));
        assert_eq!(pref_state(&pool).await, Some(("THB".to_owned(), 1)));
        assert_eq!(
            pref_result(&pool, key).await,
            Some(json!({"currency": "THB"}))
        );
        assert_eq!(pref_authority(&pool, key).await, Some(authority.clone()));
        let retry = pref_unit(&pool, key, &hash, "THB", &authority).await;
        assert_conflict(&retry);
        assert_eq!(pref_counts(&pool, key).await, (1, 1, 1, 1));
        assert_eq!(pref_state(&pool).await, Some(("THB".to_owned(), 1)));
        assert_eq!(
            pref_result(&pool, key).await,
            Some(json!({"currency": "THB"}))
        );
    })
    .await;
}
