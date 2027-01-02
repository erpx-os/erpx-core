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

fn values48(source_id: &str, amount: i64) -> Vec<Value> {
    let mut values = money_values(source_id);
    values[7] = json!(amount);
    values[8] = json!(amount);
    values
}

async fn exec_on48(
    connection: &mut PgConnection,
    kind: &str,
    values: Vec<Value>,
    key: &str,
    user: &str,
    assignment: &str,
) -> Result<u64, PgTransactionError<BusinessError>> {
    let mut repository =
        PgFinanceOwnerWriteRepository::new(connection, CompanyId::new("co").unwrap());
    repository
        .set_actor(user, assignment)
        .map_err(PgTransactionError::Business)?;
    let outcome = execute_command(kind, values, key, 10, &mut repository)
        .await
        .map_err(PgTransactionError::Business)?;
    Ok(outcome.rows)
}

async fn exec48(
    pool: &DatabasePool,
    kind: &str,
    values: Vec<Value>,
    key: &str,
    user: &str,
    assignment: &str,
) -> Result<u64, PgTransactionError<BusinessError>> {
    let kind = kind.to_owned();
    let key = key.to_owned();
    let user = user.to_owned();
    let assignment = assignment.to_owned();
    let result: Result<u64, PgTransactionError<BusinessError>> = PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let kind = kind.clone();
            let values = values.clone();
            let key = key.clone();
            let user = user.clone();
            let assignment = assignment.clone();
            Box::pin(
                async move { exec_on48(connection, &kind, values, &key, &user, &assignment).await },
            )
        })
        .await;
    result
}

async fn count48(pool: &DatabasePool, source_id: &str) -> i64 {
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::query_scalar("SELECT count(*) FROM money_transaction_snapshots WHERE source_id=$1")
        .bind(source_id)
        .fetch_one(&mut *conn)
        .await
        .unwrap()
}

async fn totals48(pool: &DatabasePool, company: &str) -> (i64, String) {
    let mut conn = pool.raw().acquire().await.unwrap();
    let row = sqlx::query(
        "SELECT count(*) AS n, coalesce(sum(amount_units),0)::text AS amount \
         FROM money_transaction_snapshots WHERE company_id=$1",
    )
    .bind(company)
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    let n: i64 = row.get("n");
    let amount: String = row.get("amount");
    (n, amount)
}

async fn ledger48(pool: &DatabasePool, key: &str) -> (i64, i64, i64) {
    let mut conn = pool.raw().acquire().await.unwrap();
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
    (receipts, audit, outbox)
}

fn assert_unavailable48<T>(result: &Result<T, PgTransactionError<BusinessError>>) {
    match result {
        Err(PgTransactionError::Business(error)) => {
            assert_eq!(error.code, "FINANCE_OWNER_WRITE_UNAVAILABLE");
        }
        _ => panic!("money snapshot write must fail closed as unavailable"),
    }
}

#[tokio::test]
async fn money_snapshot_actor_company_binding_four_kinds_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
             ('other48','company','other48','Other48 Co',NULL,'other48',NULL,'active',1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::raw_sql(
            "INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at) VALUES \
             ('other48','rollback0300_snapshot','actorbind48-foreign-src','amount','2026-01-01','USD',2,100,100,NULL,false,10)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let snap_source = "actorbind48-snap";
        let snap_key = "actorbind48-snap-key";
        let noactor_values = values48("actorbind48-noactor", 100);
        for (user, assignment) in [("", "assign-maker"), ("maker-1", ""), ("", "")] {
            let result = exec48(
                &pool,
                "money_snapshot_insert",
                noactor_values.clone(),
                "actorbind48-noactor-key",
                user,
                assignment,
            )
            .await;
            match result {
                Err(PgTransactionError::Business(error)) => {
                    assert_eq!(error.kind, FailureKind::Unauthenticated, "{user}/{assignment}");
                    assert_eq!(error.code, "FINANCE_ACTOR_SESSION_REQUIRED");
                }
                _ => panic!("incomplete actor must fail before execution"),
            }
        }
        assert_eq!(count48(&pool, "actorbind48-noactor").await, 0);
        assert_eq!(ledger48(&pool, "actorbind48-noactor-key").await, (0, 0, 0));
        assert_eq!(totals48(&pool, "co").await, (0, "0".to_owned()));
        assert_eq!(totals48(&pool, "other48").await, (1, "100".to_owned()));
        let mut snap_values = values48(snap_source, 100);
        snap_values[0] = json!("foreign-co");
        assert_eq!(
            exec48(
                &pool,
                "money_snapshot_insert",
                snap_values.clone(),
                snap_key,
                "maker-1",
                "assign-maker"
            )
            .await
            .unwrap(),
            1
        );
        assert_eq!(counts(&pool, snap_key, snap_source).await, (1, 1, 1, 1));
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let company: String = sqlx::query_scalar(
                "SELECT company_id FROM money_transaction_snapshots WHERE source_id=$1",
            )
            .bind(snap_source)
            .fetch_one(&mut *conn)
            .await
            .unwrap();
            assert_eq!(company, "co");
            let pair: (String, String) = sqlx::query_as(
                "SELECT actor_id, assignment_id FROM audit_events WHERE command_id=$1",
            )
            .bind(snap_key)
            .fetch_one(&mut *conn)
            .await
            .unwrap();
            assert_eq!(pair, ("maker-1".to_owned(), "assign-maker".to_owned()));
        }
        let mut carry_values = values48("actorbind48-carry", 40);
        carry_values[0] = json!("foreign-co");
        carry_values.push(json!(SOURCE_TYPE));
        carry_values.push(json!(snap_source));
        carry_values.push(json!(AMOUNT_KIND));
        carry_values.push(json!(0));
        assert_eq!(
            exec48(
                &pool,
                "money_snapshot_insert2",
                carry_values,
                "actorbind48-carry-key",
                "maker-1",
                "assign-maker"
            )
            .await
            .unwrap(),
            1
        );
        assert_eq!(count48(&pool, "actorbind48-carry").await, 1);
        let mut reversal_values = values48("actorbind48-rev", -25);
        reversal_values[0] = json!("foreign-co");
        reversal_values.push(json!(SOURCE_TYPE));
        reversal_values.push(json!("actorbind48-carry"));
        reversal_values.push(json!(AMOUNT_KIND));
        assert_eq!(
            exec48(
                &pool,
                "money_snapshot_insert3",
                reversal_values,
                "actorbind48-rev-key",
                "maker-1",
                "assign-maker"
            )
            .await
            .unwrap(),
            1
        );
        assert_eq!(count48(&pool, "actorbind48-rev").await, 1);
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let amount: String = sqlx::query_scalar(
                "SELECT amount_units::text FROM money_transaction_snapshots WHERE source_id=$1",
            )
            .bind("actorbind48-rev")
            .fetch_one(&mut *conn)
            .await
            .unwrap();
            assert_eq!(amount, "-25");
        }
        let mut batch_values = values48("actorbind48-batch-1", 10);
        batch_values[0] = json!("foreign-co");
        let mut batch_second = values48("actorbind48-batch-2", 20);
        batch_second[0] = json!("foreign-co");
        batch_values.extend(batch_second);
        let rollback_first = batch_values.clone();
        let rollback_second = batch_values.clone();
        let rollback_keys = ("actorbind48-batch-rollback-key", "actorbind48-batch-rollback-key-2");
        let rollback_result: Result<u64, PgTransactionError<BusinessError>> =
            PgUnitOfWork::new(pool.clone())
                .run(TransactionOptions::default(), move |connection| {
                    let rollback_first = rollback_first.clone();
                    let rollback_second = rollback_second.clone();
                    Box::pin(async move {
                        exec_on48(
                            connection,
                            "money_snapshot_batch_insert",
                            rollback_first,
                            rollback_keys.0,
                            "maker-1",
                            "assign-maker",
                        )
                        .await?;
                        exec_on48(
                            connection,
                            "money_snapshot_batch_insert",
                            rollback_second,
                            rollback_keys.1,
                            "maker-1",
                            "assign-maker",
                        )
                        .await?;
                        Ok(2_u64)
                    })
                })
                .await;
        assert!(matches!(rollback_result, Err(PgTransactionError::Business(_))));
        assert_eq!(count48(&pool, "actorbind48-batch-1").await, 0);
        assert_eq!(count48(&pool, "actorbind48-batch-2").await, 0);
        assert_eq!(ledger48(&pool, "actorbind48-batch-rollback-key").await, (0, 0, 0));
        assert_eq!(ledger48(&pool, "actorbind48-batch-rollback-key-2").await, (0, 0, 0));
        assert_eq!(
            exec48(
                &pool,
                "money_snapshot_batch_insert",
                batch_values,
                "actorbind48-batch-key",
                "maker-1",
                "assign-maker"
            )
            .await
            .unwrap(),
            2
        );
        assert_eq!(count48(&pool, "actorbind48-batch-1").await, 1);
        assert_eq!(count48(&pool, "actorbind48-batch-2").await, 1);
        assert_eq!(totals48(&pool, "co").await, (5, "145".to_owned()));
        assert_eq!(totals48(&pool, "foreign-co").await, (0, "0".to_owned()));
        assert_eq!(totals48(&pool, "other48").await, (1, "100".to_owned()));
        let before_foreign = totals48(&pool, "co").await;
        let mut foreign_carry = values48("actorbind48-foreign-carry", 40);
        foreign_carry.push(json!(SOURCE_TYPE));
        foreign_carry.push(json!("actorbind48-foreign-src"));
        foreign_carry.push(json!(AMOUNT_KIND));
        foreign_carry.push(json!(0));
        let foreign_carry_result = exec48(
            &pool,
            "money_snapshot_insert2",
            foreign_carry,
            "actorbind48-foreign-carry-key",
            "maker-1",
            "assign-maker",
        )
        .await;
        assert_unavailable48(&foreign_carry_result);
        let mut foreign_reversal = values48("actorbind48-foreign-rev", -25);
        foreign_reversal.push(json!(SOURCE_TYPE));
        foreign_reversal.push(json!("actorbind48-foreign-src"));
        foreign_reversal.push(json!(AMOUNT_KIND));
        let foreign_reversal_result = exec48(
            &pool,
            "money_snapshot_insert3",
            foreign_reversal,
            "actorbind48-foreign-rev-key",
            "maker-1",
            "assign-maker",
        )
        .await;
        assert_unavailable48(&foreign_reversal_result);
        assert_eq!(count48(&pool, "actorbind48-foreign-carry").await, 0);
        assert_eq!(count48(&pool, "actorbind48-foreign-rev").await, 0);
        assert_eq!(ledger48(&pool, "actorbind48-foreign-carry-key").await, (0, 0, 0));
        assert_eq!(ledger48(&pool, "actorbind48-foreign-rev-key").await, (0, 0, 0));
        assert_eq!(totals48(&pool, "co").await, before_foreign);
        assert_eq!(totals48(&pool, "other48").await, (1, "100".to_owned()));
    })
    .await;
}

#[derive(Clone)]
struct MoneyEnv {
    source_id: &'static str,
    amount: i64,
    hash: String,
    record_id: &'static str,
    result: Value,
}

async fn money_env_once(
    connection: &mut PgConnection,
    key: &str,
    env: &MoneyEnv,
) -> Result<u64, PgTransactionError<BusinessError>> {
    let mut repository =
        PgFinanceOwnerWriteRepository::new(connection, CompanyId::new("co").unwrap());
    repository
        .set_actor("maker-1", "assign-maker")
        .map_err(PgTransactionError::Business)?;
    {
        let target = repository.envelope_mut();
        target.operation = Some("money.rate.confirm".to_owned());
        target.record_id = Some(env.record_id.to_owned());
        target.request_hash = Some(env.hash.clone());
        target.result = Some(env.result.clone());
        target.authority = Some(json!({"companyId": "co"}));
    }
    let values = values48(env.source_id, env.amount);
    let outcome = execute_command("money_snapshot_insert", values, key, 10, &mut repository)
        .await
        .map_err(PgTransactionError::Business)?;
    Ok(outcome.rows)
}

async fn money_env_unit(
    pool: &DatabasePool,
    key: &str,
    env: &MoneyEnv,
) -> Result<u64, PgTransactionError<BusinessError>> {
    let key = key.to_owned();
    let env = env.clone();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let key = key.clone();
            let env = env.clone();
            Box::pin(async move { money_env_once(connection, &key, &env).await })
        })
        .await
}

async fn money_race(
    pool: &DatabasePool,
    key: &str,
    winner: &MoneyEnv,
    loser: &MoneyEnv,
) -> PgTransactionError<BusinessError> {
    let (inside_tx, mut inside_rx) = watch::channel(false);
    let (snapshot_tx, mut snapshot_rx) = watch::channel(false);
    let (release_tx, release_rx) = watch::channel(false);
    let winner_task = tokio::spawn({
        let pool = pool.clone();
        let key = key.to_owned();
        let winner = winner.clone();
        let inside_tx = inside_tx.clone();
        let release_rx = release_rx.clone();
        async move {
            PgUnitOfWork::new(pool)
                .run(TransactionOptions::default(), move |connection| {
                    let key = key.clone();
                    let winner = winner.clone();
                    let inside_tx = inside_tx.clone();
                    let mut release_rx = release_rx.clone();
                    Box::pin(async move {
                        let rows = money_env_once(connection, &key, &winner).await?;
                        let _ = inside_tx.send(true);
                        let _ = tokio::time::timeout(
                            Duration::from_secs(10),
                            release_rx.wait_for(|open| *open),
                        )
                        .await
                        .expect("money winner release exceeded bound");
                        Ok(rows)
                    })
                })
                .await
        }
    });
    tokio::time::timeout(Duration::from_secs(10), inside_rx.wait_for(|open| *open))
        .await
        .expect("money winner did not reach gate")
        .expect("winner gate closed");
    let loser_task = tokio::spawn({
        let pool = pool.clone();
        let key = key.to_owned();
        let loser = loser.clone();
        let snapshot_tx = snapshot_tx.clone();
        async move {
            PgUnitOfWork::new(pool)
                .run(TransactionOptions::default(), move |connection| {
                    let key = key.clone();
                    let loser = loser.clone();
                    let snapshot_tx = snapshot_tx.clone();
                    Box::pin(async move {
                        let seen: i64 = sqlx::query_scalar(
                            "SELECT count(*) FROM command_receipts WHERE command_id=$1",
                        )
                        .bind(key.as_str())
                        .fetch_one(&mut *connection)
                        .await
                        .expect("money loser snapshot read failed");
                        let _ = seen;
                        let _ = snapshot_tx.send(true);
                        money_env_once(connection, &key, &loser).await
                    })
                })
                .await
        }
    });
    tokio::time::timeout(Duration::from_secs(10), snapshot_rx.wait_for(|open| *open))
        .await
        .expect("money loser did not snapshot")
        .expect("loser gate closed");
    let _ = release_tx.send(true);
    let (winner_join, loser_join) = tokio::time::timeout(Duration::from_secs(30), async {
        tokio::join!(winner_task, loser_task)
    })
    .await
    .expect("money concurrent workers exceeded bound");
    let winner_result = winner_join.expect("money winner task panicked");
    let loser_result = loser_join.expect("money loser task panicked");
    match (winner_result, loser_result) {
        (Ok(1), Err(loser_error)) => loser_error,
        (Ok(rows), _) => panic!("money winner must affect one row, got {rows}"),
        (Err(error), Ok(_)) => panic!("money winner failed: {error:?}"),
        (Err(first), Err(second)) => {
            panic!("money concurrent calls both failed: {first:?} {second:?}")
        }
    }
}

fn assert_money_diff_loser_contract(error: &PgTransactionError<BusinessError>) {
    match error {
        PgTransactionError::Business(error) => {
            assert!(
                error.code == "CONFLICT"
                    || error.code == "IDEMPOTENCY_CONFLICT"
                    || error.code == "FINANCE_OWNER_WRITE_UNAVAILABLE"
                    || error.code == "FINANCE_OWNER_WRITE_SERIALIZATION_RETRYABLE",
                "unexpected money race loser code {}",
                error.code
            );
        }
        _ => panic!("money concurrent loser must fail with a business error"),
    }
}

#[tokio::test]
async fn money_envelope_concurrent_same_payload_one_effect_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let key = "mproofd48-same-key";
        let env = MoneyEnv {
            source_id: "mproofd48-same-source",
            amount: 10,
            hash: "a".repeat(64),
            record_id: "mproofd48-fx-a01",
            result: json!({"id": "mproofd48-fx-a01", "currency": "THB"}),
        };
        assert_eq!(counts(&pool, key, env.source_id).await, (0, 0, 0, 0));
        let loser_error = money_race(&pool, key, &env, &env).await;
        assert_race_loser_contract(&loser_error);
        assert_eq!(counts(&pool, key, env.source_id).await, (1, 1, 1, 1));
        assert_eq!(pref_result(&pool, key).await, Some(env.result.clone()));
        assert_eq!(
            pref_authority(&pool, key).await,
            Some(json!({"companyId": "co"}))
        );
        let retry = money_env_unit(&pool, key, &env).await;
        assert_conflict(&retry);
        assert_eq!(counts(&pool, key, env.source_id).await, (1, 1, 1, 1));
    })
    .await;
}

#[tokio::test]
async fn money_envelope_concurrent_different_payload_winner_only_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let key = "mproofd48-diff-key";
        let winner = MoneyEnv {
            source_id: "mproofd48-diff-winner",
            amount: 10,
            hash: "a".repeat(64),
            record_id: "mproofd48-fx-a02",
            result: json!({"id": "mproofd48-fx-a02", "currency": "THB", "currencyPerUsd": "36"}),
        };
        let loser = MoneyEnv {
            source_id: "mproofd48-diff-loser",
            amount: 25,
            hash: "b".repeat(64),
            record_id: "mproofd48-fx-a03",
            result: json!({"id": "mproofd48-fx-a03", "currency": "THB", "currencyPerUsd": "40"}),
        };
        assert_eq!(counts(&pool, key, winner.source_id).await, (0, 0, 0, 0));
        assert_eq!(counts(&pool, key, loser.source_id).await, (0, 0, 0, 0));
        let loser_error = money_race(&pool, key, &winner, &loser).await;
        assert_money_diff_loser_contract(&loser_error);
        assert_eq!(counts(&pool, key, winner.source_id).await, (1, 1, 1, 1));
        assert_eq!(counts(&pool, key, loser.source_id).await, (0, 1, 1, 1));
        assert_eq!(pref_result(&pool, key).await, Some(winner.result.clone()));
        assert_eq!(
            pref_authority(&pool, key).await,
            Some(json!({"companyId": "co"}))
        );
        let winner_retry = money_env_unit(&pool, key, &winner).await;
        assert_conflict(&winner_retry);
        let loser_retry = money_env_unit(&pool, key, &loser).await;
        assert_idempotency_conflict(&loser_retry);
        assert_eq!(counts(&pool, key, winner.source_id).await, (1, 1, 1, 1));
        assert_eq!(counts(&pool, key, loser.source_id).await, (0, 1, 1, 1));
    })
    .await;
}

#[tokio::test]
async fn money_envelope_rollback_then_retry_exactly_once_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let key = "mproofd48-rollback-key";
        let env = MoneyEnv {
            source_id: "mproofd48-rollback-source",
            amount: 10,
            hash: "a".repeat(64),
            record_id: "mproofd48-fx-a04",
            result: json!({"id": "mproofd48-fx-a04", "currency": "THB"}),
        };
        assert_eq!(counts(&pool, key, env.source_id).await, (0, 0, 0, 0));
        let unit_key = key.to_owned();
        let unit_env = env.clone();
        let result: Result<u64, PgTransactionError<BusinessError>> =
            PgUnitOfWork::new(pool.clone())
                .run(TransactionOptions::default(), move |connection| {
                    let unit_key = unit_key.clone();
                    let unit_env = unit_env.clone();
                    Box::pin(async move {
                        money_env_once(connection, &unit_key, &unit_env).await?;
                        money_env_once(connection, &unit_key, &unit_env).await?;
                        Ok(1_u64)
                    })
                })
                .await;
        assert_conflict(&result);
        assert_eq!(counts(&pool, key, env.source_id).await, (0, 0, 0, 0));
        assert_eq!(pref_result(&pool, key).await, None);
        assert_eq!(money_env_unit(&pool, key, &env).await.unwrap(), 1);
        assert_eq!(counts(&pool, key, env.source_id).await, (1, 1, 1, 1));
        let retry = money_env_unit(&pool, key, &env).await;
        assert_conflict(&retry);
        assert_eq!(counts(&pool, key, env.source_id).await, (1, 1, 1, 1));
    })
    .await;
}

async fn money_unit(
    pool: &DatabasePool,
    key: &str,
    source_id: &str,
) -> Result<u64, PgTransactionError<BusinessError>> {
    let key = key.to_owned();
    let values = money_values(source_id);
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let key = key.clone();
            let values = values.clone();
            Box::pin(async move { execute_once(connection, &key, values).await })
        })
        .await
}

#[tokio::test]
async fn money_snapshot_duplicate_business_row_leaves_key_reusable_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let seed_key = "mproofe48-seed-key";
        let key = "mproofe48-dup-key";
        let dup_source = "mproofe48-dup-source";
        let ok_source = "mproofe48-ok-source";
        assert_eq!(money_unit(&pool, seed_key, dup_source).await.unwrap(), 1);
        assert_eq!(counts(&pool, seed_key, dup_source).await, (1, 1, 1, 1));
        assert_eq!(counts(&pool, key, dup_source).await, (1, 0, 0, 0));
        let duplicate = money_unit(&pool, key, dup_source).await;
        match &duplicate {
            Err(PgTransactionError::Business(error)) => {
                assert_eq!(error.kind, FailureKind::Unavailable);
                assert_eq!(error.code, "FINANCE_OWNER_WRITE_UNAVAILABLE");
            }
            _ => panic!("duplicate money snapshot business row must fail as unavailable"),
        }
        assert_eq!(counts(&pool, key, dup_source).await, (1, 0, 0, 0));
        assert_eq!(counts(&pool, key, ok_source).await, (0, 0, 0, 0));
        assert_eq!(money_unit(&pool, key, ok_source).await.unwrap(), 1);
        assert_eq!(counts(&pool, key, ok_source).await, (1, 1, 1, 1));
        assert_eq!(counts(&pool, key, dup_source).await, (1, 1, 1, 1));
        assert_eq!(counts(&pool, seed_key, dup_source).await, (1, 1, 1, 1));
    })
    .await;
}

async fn exec_on56(
    connection: &mut PgConnection,
    company: &str,
    kind: &str,
    values: Vec<Value>,
    key: &str,
    user: &str,
    assignment: &str,
) -> Result<u64, PgTransactionError<BusinessError>> {
    let mut repository =
        PgFinanceOwnerWriteRepository::new(connection, CompanyId::new(company).unwrap());
    repository
        .set_actor(user, assignment)
        .map_err(PgTransactionError::Business)?;
    let outcome = execute_command(kind, values, key, 10, &mut repository)
        .await
        .map_err(PgTransactionError::Business)?;
    Ok(outcome.rows)
}

async fn exec56(
    pool: &DatabasePool,
    company: &str,
    kind: &str,
    values: Vec<Value>,
    key: &str,
    user: &str,
    assignment: &str,
) -> Result<u64, PgTransactionError<BusinessError>> {
    let company = company.to_owned();
    let kind = kind.to_owned();
    let key = key.to_owned();
    let user = user.to_owned();
    let assignment = assignment.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let company = company.clone();
            let kind = kind.clone();
            let values = values.clone();
            let key = key.clone();
            let user = user.clone();
            let assignment = assignment.clone();
            Box::pin(async move {
                exec_on56(
                    connection,
                    &company,
                    &kind,
                    values,
                    &key,
                    &user,
                    &assignment,
                )
                .await
            })
        })
        .await
}

#[tokio::test]
async fn money_snapshot_exact_key_collision_rejected_zero_mutation_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let key = "f56-collision-key";
        let accepted_key = "f56-accepted-key";
        let source_a = "f56-collision-source-a";
        let source_b = "f56-collision-source-b";
        assert_eq!(counts(&pool, key, source_a).await, (0, 0, 0, 0));
        assert_eq!(money_unit(&pool, key, source_a).await.unwrap(), 1);
        assert_eq!(counts(&pool, key, source_a).await, (1, 1, 1, 1));
        let collision = money_unit(&pool, key, source_b).await;
        assert_conflict(&collision);
        assert_eq!(counts(&pool, key, source_b).await, (0, 1, 1, 1));
        assert_eq!(counts(&pool, key, source_a).await, (1, 1, 1, 1));
        let retry = money_unit(&pool, key, source_a).await;
        assert_unavailable48(&retry);
        assert_eq!(counts(&pool, key, source_a).await, (1, 1, 1, 1));
        assert_eq!(counts(&pool, key, source_b).await, (0, 1, 1, 1));
        assert_eq!(money_unit(&pool, accepted_key, source_b).await.unwrap(), 1);
        assert_eq!(counts(&pool, accepted_key, source_b).await, (1, 1, 1, 1));
        assert_eq!(counts(&pool, key, source_a).await, (1, 1, 1, 1));
    })
    .await;
}

#[tokio::test]
async fn money_snapshot_exact_key_collision_rolls_back_owned_unit_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let key = "f56-owned-collision-key";
        let source_c = "f56-owned-source-c";
        let source_d = "f56-owned-source-d";
        let owned_key = key.to_owned();
        let owned: Result<u64, PgTransactionError<BusinessError>> = PgUnitOfWork::new(pool.clone())
            .run(TransactionOptions::default(), move |connection| {
                let key = owned_key.clone();
                Box::pin(async move {
                    execute_once(connection, &key, money_values(source_c)).await?;
                    execute_once(connection, &key, money_values(source_d)).await?;
                    Ok(1_u64)
                })
            })
            .await;
        assert_conflict(&owned);
        assert_eq!(counts(&pool, key, source_c).await, (0, 0, 0, 0));
        assert_eq!(counts(&pool, key, source_d).await, (0, 0, 0, 0));
        assert_eq!(money_unit(&pool, key, source_c).await.unwrap(), 1);
        assert_eq!(counts(&pool, key, source_c).await, (1, 1, 1, 1));
    })
    .await;
}

#[tokio::test]
async fn money_batch_exact_key_collision_zero_second_effect_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let key = "f56-batch-key";
        let accepted_key = "f56-batch-accepted-key";
        let first = "f56-batch-a1";
        let second = "f56-batch-a2";
        let third = "f56-batch-b1";
        let fourth = "f56-batch-b2";
        let mut accepted = values48(first, 10);
        accepted.extend(values48(second, 20));
        assert_eq!(
            exec48(
                &pool,
                "money_snapshot_batch_insert",
                accepted,
                key,
                "maker-1",
                "assign-maker",
            )
            .await
            .unwrap(),
            2
        );
        assert_eq!(count48(&pool, first).await, 1);
        assert_eq!(count48(&pool, second).await, 1);
        assert_eq!(ledger48(&pool, key).await, (1, 1, 1));
        assert_eq!(totals48(&pool, "co").await, (2, "30".to_owned()));
        let mut collision = values48(third, 15);
        collision.extend(values48(fourth, 25));
        let rejected = exec48(
            &pool,
            "money_snapshot_batch_insert",
            collision.clone(),
            key,
            "maker-1",
            "assign-maker",
        )
        .await;
        assert_conflict(&rejected);
        assert_eq!(count48(&pool, third).await, 0);
        assert_eq!(count48(&pool, fourth).await, 0);
        assert_eq!(count48(&pool, first).await, 1);
        assert_eq!(count48(&pool, second).await, 1);
        assert_eq!(ledger48(&pool, key).await, (1, 1, 1));
        assert_eq!(totals48(&pool, "co").await, (2, "30".to_owned()));
        assert_eq!(
            exec48(
                &pool,
                "money_snapshot_batch_insert",
                collision,
                accepted_key,
                "maker-1",
                "assign-maker",
            )
            .await
            .unwrap(),
            2
        );
        assert_eq!(count48(&pool, third).await, 1);
        assert_eq!(count48(&pool, fourth).await, 1);
        assert_eq!(ledger48(&pool, accepted_key).await, (1, 1, 1));
        assert_eq!(totals48(&pool, "co").await, (4, "70".to_owned()));
        let rollback_key = "f56-batch-rollback-key";
        let mut rollback_first = values48("f56-batch-r1", 5);
        rollback_first.extend(values48("f56-batch-r2", 7));
        let mut rollback_second = values48("f56-batch-r3", 11);
        rollback_second.extend(values48("f56-batch-r4", 13));
        let unit_key = rollback_key.to_owned();
        let rolled: Result<u64, PgTransactionError<BusinessError>> =
            PgUnitOfWork::new(pool.clone())
                .run(TransactionOptions::default(), move |connection| {
                    let key = unit_key.clone();
                    let rollback_first = rollback_first.clone();
                    let rollback_second = rollback_second.clone();
                    Box::pin(async move {
                        exec_on48(
                            connection,
                            "money_snapshot_batch_insert",
                            rollback_first,
                            &key,
                            "maker-1",
                            "assign-maker",
                        )
                        .await?;
                        exec_on48(
                            connection,
                            "money_snapshot_batch_insert",
                            rollback_second,
                            &key,
                            "maker-1",
                            "assign-maker",
                        )
                        .await?;
                        Ok(2_u64)
                    })
                })
                .await;
        assert_conflict(&rolled);
        assert_eq!(count48(&pool, "f56-batch-r1").await, 0);
        assert_eq!(count48(&pool, "f56-batch-r2").await, 0);
        assert_eq!(count48(&pool, "f56-batch-r3").await, 0);
        assert_eq!(count48(&pool, "f56-batch-r4").await, 0);
        assert_eq!(ledger48(&pool, rollback_key).await, (0, 0, 0));
        assert_eq!(totals48(&pool, "co").await, (4, "70".to_owned()));
        let mut retry = values48("f56-batch-r1", 5);
        retry.extend(values48("f56-batch-r2", 7));
        assert_eq!(
            exec48(
                &pool,
                "money_snapshot_batch_insert",
                retry,
                rollback_key,
                "maker-1",
                "assign-maker",
            )
            .await
            .unwrap(),
            2
        );
        assert_eq!(count48(&pool, "f56-batch-r1").await, 1);
        assert_eq!(count48(&pool, "f56-batch-r2").await, 1);
        assert_eq!(totals48(&pool, "co").await, (6, "82".to_owned()));
    })
    .await;
}

#[tokio::test]
async fn money_cross_kind_exact_key_collision_zero_second_effect_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let key = "f56-xkind-key";
        let base = "f56-xkind-base";
        let carry_source = "f56-xkind-carry";
        let reversal_source = "f56-xkind-rev";
        let batch_source = "f56-xkind-batch";
        assert_eq!(money_unit(&pool, key, base).await.unwrap(), 1);
        assert_eq!(counts(&pool, key, base).await, (1, 1, 1, 1));
        let mut carry = values48(carry_source, 40);
        carry.push(json!(SOURCE_TYPE));
        carry.push(json!(base));
        carry.push(json!(AMOUNT_KIND));
        carry.push(json!(0));
        let carry_result = exec48(
            &pool,
            "money_snapshot_insert2",
            carry,
            key,
            "maker-1",
            "assign-maker",
        )
        .await;
        assert_idempotency_conflict(&carry_result);
        assert_eq!(count48(&pool, carry_source).await, 0);
        assert_eq!(counts(&pool, key, carry_source).await, (0, 1, 1, 1));
        let mut reversal = values48(reversal_source, -25);
        reversal.push(json!(SOURCE_TYPE));
        reversal.push(json!(base));
        reversal.push(json!(AMOUNT_KIND));
        let reversal_result = exec48(
            &pool,
            "money_snapshot_insert3",
            reversal,
            key,
            "maker-1",
            "assign-maker",
        )
        .await;
        assert_idempotency_conflict(&reversal_result);
        assert_eq!(count48(&pool, reversal_source).await, 0);
        assert_eq!(counts(&pool, key, reversal_source).await, (0, 1, 1, 1));
        let batch_result = exec48(
            &pool,
            "money_snapshot_batch_insert",
            values48(batch_source, 10),
            key,
            "maker-1",
            "assign-maker",
        )
        .await;
        assert_idempotency_conflict(&batch_result);
        assert_eq!(count48(&pool, batch_source).await, 0);
        assert_eq!(counts(&pool, key, batch_source).await, (0, 1, 1, 1));
        assert_eq!(counts(&pool, key, base).await, (1, 1, 1, 1));
        assert_eq!(totals48(&pool, "co").await, (1, "100".to_owned()));
    })
    .await;
}

#[tokio::test]
async fn money_cross_company_exact_key_collision_zero_second_effect_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
             ('other56','company','other56','Other56 Co',NULL,'other56',NULL,'active',1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let key = "f56-xco-key";
        let accepted_key = "f56-xco-accepted-key";
        let home = "f56-xco-home";
        let away = "f56-xco-away";
        let other_actor = "f56-xco-other-actor";
        assert_eq!(money_unit(&pool, key, home).await.unwrap(), 1);
        assert_eq!(counts(&pool, key, home).await, (1, 1, 1, 1));
        let away_result = exec56(
            &pool,
            "other56",
            "money_snapshot_insert",
            money_values(away),
            key,
            "maker-1",
            "assign-maker",
        )
        .await;
        assert_conflict(&away_result);
        assert_eq!(count48(&pool, away).await, 0);
        assert_eq!(counts(&pool, key, away).await, (0, 1, 1, 1));
        assert_eq!(counts(&pool, key, home).await, (1, 1, 1, 1));
        assert_eq!(ledger48(&pool, key).await, (1, 1, 1));
        assert_eq!(totals48(&pool, "other56").await, (0, "0".to_owned()));
        let actor_result = exec48(
            &pool,
            "money_snapshot_insert",
            money_values(other_actor),
            key,
            "maker-2",
            "assign-maker",
        )
        .await;
        assert_idempotency_conflict(&actor_result);
        assert_eq!(count48(&pool, other_actor).await, 0);
        assert_eq!(counts(&pool, key, other_actor).await, (0, 1, 1, 1));
        assert_eq!(counts(&pool, key, home).await, (1, 1, 1, 1));
        assert_eq!(
            exec56(
                &pool,
                "other56",
                "money_snapshot_insert",
                money_values(away),
                accepted_key,
                "maker-1",
                "assign-maker",
            )
            .await
            .unwrap(),
            1
        );
        assert_eq!(count48(&pool, away).await, 1);
        assert_eq!(totals48(&pool, "other56").await, (1, "100".to_owned()));
        assert_eq!(totals48(&pool, "co").await, (1, "100".to_owned()));
        assert_eq!(ledger48(&pool, accepted_key).await, (1, 1, 1));
    })
    .await;
}

async fn money_key_race56(
    pool: &DatabasePool,
    key: &str,
    winner_source: &str,
    loser_source: &str,
) -> PgTransactionError<BusinessError> {
    let (inside_tx, mut inside_rx) = watch::channel(false);
    let (snapshot_tx, mut snapshot_rx) = watch::channel(false);
    let (release_tx, release_rx) = watch::channel(false);
    let winner_task = tokio::spawn({
        let pool = pool.clone();
        let key = key.to_owned();
        let winner_source = winner_source.to_owned();
        let inside_tx = inside_tx.clone();
        let release_rx = release_rx.clone();
        async move {
            PgUnitOfWork::new(pool)
                .run(TransactionOptions::default(), move |connection| {
                    let key = key.clone();
                    let winner_source = winner_source.clone();
                    let inside_tx = inside_tx.clone();
                    let mut release_rx = release_rx.clone();
                    Box::pin(async move {
                        let rows = exec_on48(
                            connection,
                            "money_snapshot_insert",
                            money_values(&winner_source),
                            &key,
                            "maker-1",
                            "assign-maker",
                        )
                        .await?;
                        let _ = inside_tx.send(true);
                        let _ = tokio::time::timeout(
                            Duration::from_secs(10),
                            release_rx.wait_for(|open| *open),
                        )
                        .await
                        .expect("money key winner release exceeded bound");
                        Ok(rows)
                    })
                })
                .await
        }
    });
    tokio::time::timeout(Duration::from_secs(10), inside_rx.wait_for(|open| *open))
        .await
        .expect("money key winner did not reach gate")
        .expect("winner gate closed");
    let loser_task = tokio::spawn({
        let pool = pool.clone();
        let key = key.to_owned();
        let loser_source = loser_source.to_owned();
        let snapshot_tx = snapshot_tx.clone();
        async move {
            PgUnitOfWork::new(pool)
                .run(TransactionOptions::default(), move |connection| {
                    let key = key.clone();
                    let loser_source = loser_source.clone();
                    let snapshot_tx = snapshot_tx.clone();
                    Box::pin(async move {
                        let seen: i64 = sqlx::query_scalar(
                            "SELECT count(*) FROM command_receipts WHERE command_id=$1",
                        )
                        .bind(key.as_str())
                        .fetch_one(&mut *connection)
                        .await
                        .expect("money key loser snapshot read failed");
                        let _ = seen;
                        let _ = snapshot_tx.send(true);
                        exec_on48(
                            connection,
                            "money_snapshot_insert",
                            money_values(&loser_source),
                            &key,
                            "maker-1",
                            "assign-maker",
                        )
                        .await
                    })
                })
                .await
        }
    });
    tokio::time::timeout(Duration::from_secs(10), snapshot_rx.wait_for(|open| *open))
        .await
        .expect("money key loser did not snapshot")
        .expect("loser gate closed");
    let _ = release_tx.send(true);
    let (winner_join, loser_join) = tokio::time::timeout(Duration::from_secs(30), async {
        tokio::join!(winner_task, loser_task)
    })
    .await
    .expect("money key concurrent workers exceeded bound");
    let winner_result = winner_join.expect("money key winner task panicked");
    let loser_result = loser_join.expect("money key loser task panicked");
    match (winner_result, loser_result) {
        (Ok(1), Err(loser_error)) => loser_error,
        (Ok(rows), _) => panic!("money key winner must affect one row, got {rows}"),
        (Err(error), Ok(_)) => panic!("money key winner failed: {error:?}"),
        (Err(first), Err(second)) => {
            panic!("money key concurrent calls both failed: {first:?} {second:?}")
        }
    }
}

#[tokio::test]
async fn money_snapshot_concurrent_exact_key_collision_one_effect_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let key = "f56-race-key";
        let winner = "f56-race-winner";
        let loser = "f56-race-loser";
        assert_eq!(counts(&pool, key, winner).await, (0, 0, 0, 0));
        assert_eq!(counts(&pool, key, loser).await, (0, 0, 0, 0));
        let loser_error = money_key_race56(&pool, key, winner, loser).await;
        assert_race_loser_contract(&loser_error);
        assert_eq!(counts(&pool, key, winner).await, (1, 1, 1, 1));
        assert_eq!(counts(&pool, key, loser).await, (0, 1, 1, 1));
        assert_eq!(count48(&pool, loser).await, 0);
        let retry = money_unit(&pool, key, loser).await;
        assert_conflict(&retry);
        assert_eq!(counts(&pool, key, loser).await, (0, 1, 1, 1));
        assert_eq!(counts(&pool, key, winner).await, (1, 1, 1, 1));
    })
    .await;
}

#[tokio::test]
async fn non_money_absent_envelope_suppressed_receipt_rolls_back_unit_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let key = "mcontrol86-neg-key";
        let values = vec![json!("co"), json!("user-1"), json!("THB"), json!(10)];
        assert_eq!(pref_counts(&pool, key).await, (0, 0, 0, 0));
        assert_eq!(pref_state(&pool).await, None);
        let unit_key = key.to_owned();
        let unit_values = values.clone();
        let result: Result<u64, PgTransactionError<BusinessError>> =
            PgUnitOfWork::new(pool.clone())
                .run(TransactionOptions::default(), move |connection| {
                    let unit_key = unit_key.clone();
                    let unit_values = unit_values.clone();
                    Box::pin(async move {
                        assert_eq!(
                            exec_on48(
                                connection,
                                "currency_preference_insert",
                                unit_values.clone(),
                                &unit_key,
                                "maker-1",
                                "assign-maker",
                            )
                            .await?,
                            1
                        );
                        assert_eq!(
                            exec_on48(
                                connection,
                                "currency_preference_insert",
                                unit_values,
                                &unit_key,
                                "maker-1",
                                "assign-maker",
                            )
                            .await?,
                            1
                        );
                        let receipts: i64 = sqlx::query_scalar(
                            "SELECT count(*) FROM command_receipts WHERE command_id=$1",
                        )
                        .bind(unit_key.as_str())
                        .fetch_one(&mut *connection)
                        .await
                        .expect("in-unit receipt count failed");
                        let audit: i64 = sqlx::query_scalar(
                            "SELECT count(*) FROM audit_events WHERE command_id=$1",
                        )
                        .bind(unit_key.as_str())
                        .fetch_one(&mut *connection)
                        .await
                        .expect("in-unit audit count failed");
                        let outbox: i64 = sqlx::query_scalar(
                            "SELECT count(*) FROM outbox_events WHERE command_id=$1",
                        )
                        .bind(unit_key.as_str())
                        .fetch_one(&mut *connection)
                        .await
                        .expect("in-unit outbox count failed");
                        let version: i64 = sqlx::query_scalar(
                            "SELECT version FROM user_currency_preferences \
                             WHERE company_id=$1 AND user_id=$2",
                        )
                        .bind("co")
                        .bind("user-1")
                        .fetch_one(&mut *connection)
                        .await
                        .expect("in-unit preference version failed");
                        assert_eq!((receipts, audit, outbox, version), (1, 2, 2, 2));
                        Err(PgTransactionError::Business(BusinessError::new(
                            FailureKind::Unavailable,
                            "FINANCE_OWNER_WRITE_UNAVAILABLE",
                            "The native Finance owner write is unavailable.",
                        )))
                    })
                })
                .await;
        match &result {
            Err(PgTransactionError::Business(error)) => {
                assert_eq!(error.code, "FINANCE_OWNER_WRITE_UNAVAILABLE");
            }
            _ => panic!("explicit rollback sentinel must surface as unavailable"),
        }
        assert_eq!(pref_counts(&pool, key).await, (0, 0, 0, 0));
        assert_eq!(pref_state(&pool).await, None);
        assert_eq!(pref_result(&pool, key).await, None);
    })
    .await;
}

fn encoded_batch_values(source_id: &str) -> Vec<Value> {
    let thai = "\u{0e01}";
    let emoji = "\u{1f600}";
    vec![
        json!("co"),
        json!(thai.repeat(100)),
        json!(source_id),
        json!(emoji.repeat(50)),
        json!("2026-11-01"),
        json!("USD"),
        json!(2),
        json!("10700"),
        json!("297"),
        Value::Null,
        json!(false),
        json!(1_000_000_000_000_i64),
    ]
}

#[tokio::test]
async fn money_batch_encoded_row_persists_retry_and_rollback_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let key = "mwpg100-batchenc-key";
        let thai = "\u{0e01}";
        let emoji = "\u{1f600}";
        let source_type = thai.repeat(100);
        let source_id = format!("0:{}", "\u{1}".repeat(190));
        let amount_kind = emoji.repeat(50);
        assert_eq!(count48(&pool, &source_id).await, 0);
        assert_eq!(ledger48(&pool, key).await, (0, 0, 0));
        assert_eq!(totals48(&pool, "co").await, (0, "0".to_owned()));
        assert_eq!(
            exec48(
                &pool,
                "money_snapshot_batch_insert",
                encoded_batch_values(&source_id),
                key,
                "maker-1",
                "assign-maker",
            )
            .await
            .unwrap(),
            1
        );
        assert_eq!(count48(&pool, &source_id).await, 1);
        assert_eq!(ledger48(&pool, key).await, (1, 1, 1));
        assert_eq!(totals48(&pool, "co").await, (1, "10700".to_owned()));
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let row = sqlx::query(
                "SELECT source_type,source_id,amount_kind,currency,transaction_date::text AS day,amount_units::text AS amount,usd_units::text AS usd,captured_at FROM money_transaction_snapshots WHERE company_id=$1 AND source_id=$2",
            )
            .bind("co")
            .bind(source_id.as_str())
            .fetch_one(&mut *conn)
            .await
            .unwrap();
            assert_eq!(row.get::<String, _>("source_type"), source_type.as_str());
            assert_eq!(row.get::<String, _>("source_id"), source_id.as_str());
            assert_eq!(row.get::<String, _>("amount_kind"), amount_kind.as_str());
            assert_eq!(row.get::<String, _>("currency"), "USD");
            assert_eq!(row.get::<String, _>("day"), "2026-11-01");
            assert_eq!(row.get::<String, _>("amount"), "10700");
            assert_eq!(row.get::<String, _>("usd"), "297");
            assert_eq!(row.get::<i64, _>("captured_at"), 1_000_000_000_000_i64);
        }
        let retry = exec48(
            &pool,
            "money_snapshot_batch_insert",
            encoded_batch_values(&source_id),
            key,
            "maker-1",
            "assign-maker",
        )
        .await;
        assert_unavailable48(&retry);
        assert_eq!(count48(&pool, &source_id).await, 1);
        assert_eq!(ledger48(&pool, key).await, (1, 1, 1));
        assert_eq!(totals48(&pool, "co").await, (1, "10700".to_owned()));
        let rollback_key = "mwpg100-batchenc-rollback-key";
        let rollback_first_id = format!("1:{}", "\u{1}".repeat(190));
        let rollback_second_id = format!("2:{}", "\u{1}".repeat(190));
        let rollback_first = encoded_batch_values(&rollback_first_id);
        let rollback_second = encoded_batch_values(&rollback_second_id);
        let unit_key = rollback_key.to_owned();
        let rolled: Result<u64, PgTransactionError<BusinessError>> =
            PgUnitOfWork::new(pool.clone())
                .run(TransactionOptions::default(), move |connection| {
                    let unit_key = unit_key.clone();
                    let rollback_first = rollback_first.clone();
                    let rollback_second = rollback_second.clone();
                    Box::pin(async move {
                        exec_on48(
                            connection,
                            "money_snapshot_batch_insert",
                            rollback_first,
                            &unit_key,
                            "maker-1",
                            "assign-maker",
                        )
                        .await?;
                        exec_on48(
                            connection,
                            "money_snapshot_batch_insert",
                            rollback_second,
                            &unit_key,
                            "maker-1",
                            "assign-maker",
                        )
                        .await?;
                        Ok(1_u64)
                    })
                })
                .await;
        assert_conflict(&rolled);
        assert_eq!(count48(&pool, &rollback_first_id).await, 0);
        assert_eq!(count48(&pool, &rollback_second_id).await, 0);
        assert_eq!(ledger48(&pool, rollback_key).await, (0, 0, 0));
        assert_eq!(totals48(&pool, "co").await, (1, "10700".to_owned()));
    })
    .await;
}

fn batch500_row(source_type: &str, amount_kind: &str, source_id: &str) -> Vec<Value> {
    vec![
        json!("co"),
        json!(source_type),
        json!(source_id),
        json!(amount_kind),
        json!("2026-11-01"),
        json!("USD"),
        json!(2),
        json!("1"),
        json!("1"),
        Value::Null,
        json!(false),
        json!(1_000_000_000_000_i64),
    ]
}

fn batch500_values(
    source_type: &str,
    amount_kind: &str,
    tail: &str,
    prefix: &str,
    rows: usize,
) -> Vec<Value> {
    let mut values = Vec::with_capacity(rows * 12);
    for index in 0..rows {
        values.extend(batch500_row(
            source_type,
            amount_kind,
            &format!("{prefix}{index}:{tail}"),
        ));
    }
    values
}

async fn batch500_type_totals(pool: &DatabasePool, source_type: &str) -> (i64, String) {
    let mut conn = pool.raw().acquire().await.unwrap();
    let row = sqlx::query(
        "SELECT count(*) AS n, coalesce(sum(amount_units),0)::text AS amount \
         FROM money_transaction_snapshots WHERE company_id=$1 AND source_type=$2",
    )
    .bind("co")
    .bind(source_type)
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    let n: i64 = row.get("n");
    let amount: String = row.get("amount");
    (n, amount)
}

async fn batch500_row_state(
    pool: &DatabasePool,
    source_id: &str,
) -> (String, String, String, String, String, String, String, i64) {
    let mut conn = pool.raw().acquire().await.unwrap();
    let row = sqlx::query(
        "SELECT source_type,source_id,amount_kind,currency,transaction_date::text AS day,amount_units::text AS amount,usd_units::text AS usd,captured_at FROM money_transaction_snapshots WHERE company_id=$1 AND source_id=$2",
    )
    .bind("co")
    .bind(source_id)
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    (
        row.get("source_type"),
        row.get("source_id"),
        row.get("amount_kind"),
        row.get("currency"),
        row.get("day"),
        row.get("amount"),
        row.get("usd"),
        row.get("captured_at"),
    )
}

#[tokio::test]
async fn money_batch_500_per_encoding_persists_retry_last_row_rollback_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let thai = "\u{0e01}".repeat(100);
        let thai_tail = "\u{0e01}".repeat(196);
        let control = "\u{1}".repeat(100);
        let control_tail = "\u{1}".repeat(190);
        let emoji = "\u{1f600}".repeat(50);
        let emoji_tail = "\u{1f600}".repeat(98);
        let segments = [
            (
                thai.as_str(),
                thai.as_str(),
                thai_tail.as_str(),
                "money-batch-thai-key",
            ),
            (
                control.as_str(),
                control.as_str(),
                control_tail.as_str(),
                "money-batch-control-key",
            ),
            (
                emoji.as_str(),
                emoji.as_str(),
                emoji_tail.as_str(),
                "money-batch-emoji-key",
            ),
        ];
        let mut batches = Vec::new();
        for (source_type, amount_kind, tail, key) in segments {
            batches.push((
                batch500_values(source_type, amount_kind, tail, "", 500),
                source_type,
                amount_kind,
                key,
            ));
        }
        assert_eq!(totals48(&pool, "co").await, (0, "0".to_owned()));
        for (values, _, _, key) in &batches {
            assert_eq!(values.len(), 6000);
            assert_eq!(ledger48(&pool, key).await, (0, 0, 0));
        }
        let thai_values = batches[0].0.clone();
        let control_values = batches[1].0.clone();
        let emoji_values = batches[2].0.clone();
        let thai_key = batches[0].3.to_owned();
        let control_key = batches[1].3.to_owned();
        let emoji_key = batches[2].3.to_owned();
        let committed: Result<u64, PgTransactionError<BusinessError>> =
            PgUnitOfWork::new(pool.clone())
                .run(TransactionOptions::default(), move |connection| {
                    let thai_values = thai_values.clone();
                    let control_values = control_values.clone();
                    let emoji_values = emoji_values.clone();
                    let thai_key = thai_key.clone();
                    let control_key = control_key.clone();
                    let emoji_key = emoji_key.clone();
                    Box::pin(async move {
                        let mut rows = 0;
                        rows += exec_on48(
                            connection,
                            "money_snapshot_batch_insert",
                            thai_values,
                            &thai_key,
                            "maker-1",
                            "assign-maker",
                        )
                        .await?;
                        rows += exec_on48(
                            connection,
                            "money_snapshot_batch_insert",
                            control_values,
                            &control_key,
                            "maker-1",
                            "assign-maker",
                        )
                        .await?;
                        rows += exec_on48(
                            connection,
                            "money_snapshot_batch_insert",
                            emoji_values,
                            &emoji_key,
                            "maker-1",
                            "assign-maker",
                        )
                        .await?;
                        Ok(rows)
                    })
                })
                .await;
        assert_eq!(committed.unwrap(), 1500);
        for (source_type, amount_kind, tail, key) in segments {
            assert_eq!(
                batch500_type_totals(&pool, source_type).await,
                (500, "500".to_owned())
            );
            assert_eq!(ledger48(&pool, key).await, (1, 1, 1));
            for index in [0, 250, 499] {
                let source_id = format!("{index}:{tail}");
                assert_eq!(count48(&pool, &source_id).await, 1);
                assert_eq!(
                    batch500_row_state(&pool, &source_id).await,
                    (
                        source_type.to_owned(),
                        source_id.clone(),
                        amount_kind.to_owned(),
                        "USD".to_owned(),
                        "2026-11-01".to_owned(),
                        "1".to_owned(),
                        "1".to_owned(),
                        1_000_000_000_000_i64,
                    )
                );
            }
        }
        assert_eq!(totals48(&pool, "co").await, (1500, "1500".to_owned()));
        for (index, (_, _, _, key)) in segments.iter().enumerate() {
            let retry = exec48(
                &pool,
                "money_snapshot_batch_insert",
                batches[index].0.clone(),
                key,
                "maker-1",
                "assign-maker",
            )
            .await;
            assert_unavailable48(&retry);
        }
        assert_eq!(totals48(&pool, "co").await, (1500, "1500".to_owned()));
        for (source_type, _, _, key) in segments {
            assert_eq!(
                batch500_type_totals(&pool, source_type).await,
                (500, "500".to_owned())
            );
            assert_eq!(ledger48(&pool, key).await, (1, 1, 1));
        }
        let rollback_key = "money-batch-rollback-key";
        let rollback_last_key = "money-batch-rollback-last-key";
        let rollback_first = batch500_values(&thai, &thai, &thai_tail, "r", 499);
        let rollback_first_id = format!("r0:{thai_tail}");
        let rollback_last = batch500_row(&thai, &thai, &rollback_first_id);
        let unit_key = rollback_key.to_owned();
        let unit_last_key = rollback_last_key.to_owned();
        let rolled: Result<u64, PgTransactionError<BusinessError>> =
            PgUnitOfWork::new(pool.clone())
                .run(TransactionOptions::default(), move |connection| {
                    let rollback_first = rollback_first.clone();
                    let rollback_last = rollback_last.clone();
                    let unit_key = unit_key.clone();
                    let unit_last_key = unit_last_key.clone();
                    Box::pin(async move {
                        exec_on48(
                            connection,
                            "money_snapshot_batch_insert",
                            rollback_first,
                            &unit_key,
                            "maker-1",
                            "assign-maker",
                        )
                        .await?;
                        exec_on48(
                            connection,
                            "money_snapshot_batch_insert",
                            rollback_last,
                            &unit_last_key,
                            "maker-1",
                            "assign-maker",
                        )
                        .await?;
                        Ok(500_u64)
                    })
                })
                .await;
        assert_unavailable48(&rolled);
        assert_eq!(count48(&pool, &rollback_first_id).await, 0);
        assert_eq!(count48(&pool, &format!("r250:{thai_tail}")).await, 0);
        assert_eq!(count48(&pool, &format!("r498:{thai_tail}")).await, 0);
        assert_eq!(ledger48(&pool, rollback_key).await, (0, 0, 0));
        assert_eq!(ledger48(&pool, rollback_last_key).await, (0, 0, 0));
        assert_eq!(
            batch500_type_totals(&pool, &thai).await,
            (500, "500".to_owned())
        );
        assert_eq!(totals48(&pool, "co").await, (1500, "1500".to_owned()));
    })
    .await;
}

const WIRE_LIMIT: usize = 512 * 1024;
const WIRE_NOW: i64 = 1_000_000_000_000;
const WIRE_BATCH_KIND: &str = "money_snapshot_batch_insert";

fn wire_body_len(values: &[Value]) -> usize {
    json!({"kind": WIRE_BATCH_KIND, "values": values.to_vec(), "now": WIRE_NOW})
        .to_string()
        .len()
}

fn wire_overhead() -> usize {
    wire_body_len(&[])
}

fn wire_chunks(values: &[Value]) -> Result<Vec<Vec<Value>>, ()> {
    if values.len() % 12 != 0 {
        return Err(());
    }
    let overhead = wire_overhead();
    let mut chunks = Vec::new();
    let mut current: Vec<Value> = Vec::new();
    let mut current_len = overhead;
    let mut current_rows = 0usize;
    for row in values.chunks_exact(12) {
        let row_len = json!(row.to_vec()).to_string().len() - 2;
        if overhead + row_len > WIRE_LIMIT {
            return Err(());
        }
        if current_rows > 0
            && (current_len + 1 + row_len > WIRE_LIMIT || current_rows == 500)
        {
            chunks.push(std::mem::take(&mut current));
            current_len = overhead;
            current_rows = 0;
        }
        current_len += row_len + usize::from(current_rows > 0);
        current.extend_from_slice(row);
        current_rows += 1;
    }
    if current_rows > 0 {
        chunks.push(current);
    }
    Ok(chunks)
}

async fn exec_wire_chunks(
    pool: &DatabasePool,
    chunks: &[Vec<Value>],
    key_prefix: &str,
) -> u64 {
    let mut rows = 0;
    for (index, chunk) in chunks.iter().enumerate() {
        rows += exec48(
            pool,
            WIRE_BATCH_KIND,
            chunk.clone(),
            &format!("{key_prefix}-{index}"),
            "maker-1",
            "assign-maker",
        )
        .await
        .unwrap();
    }
    rows
}

async fn wire_prefix_totals(pool: &DatabasePool, prefix: &str) -> (i64, String) {
    let mut conn = pool.raw().acquire().await.unwrap();
    let row = sqlx::query(
        "SELECT count(*) AS n, coalesce(sum(amount_units),0)::text AS amount \
         FROM money_transaction_snapshots WHERE company_id=$1 AND source_type=$2 AND source_id LIKE $3",
    )
    .bind("co")
    .bind("test_batch_exact")
    .bind(format!("{prefix}%"))
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    let n: i64 = row.get("n");
    let amount: String = row.get("amount");
    (n, amount)
}

#[tokio::test]
async fn wire_budget_emoji_500_rows_fit_one_statement_and_persist_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let emoji = "\u{1f600}";
        let source_type = emoji.repeat(50);
        let values = batch500_values(&source_type, &source_type, &emoji.repeat(98), "", 500);
        assert!(wire_body_len(&values) <= WIRE_LIMIT);
        let chunks = wire_chunks(&values).unwrap();
        assert_eq!(chunks.len(), 1);
        assert_eq!(exec_wire_chunks(&pool, &chunks, "wire-emoji").await, 500);
        assert_eq!(
            batch500_type_totals(&pool, &source_type).await,
            (500, "500".to_owned())
        );
        assert_eq!(totals48(&pool, "co").await, (500, "500".to_owned()));
    })
    .await;
}

#[tokio::test]
async fn wire_budget_thai_500_rows_split_by_body_budget_persist_and_retry_rejected_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let thai = "\u{0e01}";
        let source_type = thai.repeat(100);
        let values = batch500_values(&source_type, &source_type, &thai.repeat(196), "", 500);
        assert!(wire_body_len(&values) > WIRE_LIMIT);
        let chunks = wire_chunks(&values).unwrap();
        assert_eq!(chunks.len(), 2);
        for chunk in &chunks {
            assert!(wire_body_len(chunk) <= WIRE_LIMIT);
            assert!(chunk.len() <= 12 * 500);
        }
        assert_eq!(exec_wire_chunks(&pool, &chunks, "wire-thai").await, 500);
        assert_eq!(
            batch500_type_totals(&pool, &source_type).await,
            (500, "500".to_owned())
        );
        let retry = exec48(
            &pool,
            WIRE_BATCH_KIND,
            chunks[0].clone(),
            "wire-thai-retry",
            "maker-1",
            "assign-maker",
        )
        .await;
        assert_unavailable48(&retry);
        assert_eq!(
            batch500_type_totals(&pool, &source_type).await,
            (500, "500".to_owned())
        );
        assert_eq!(totals48(&pool, "co").await, (500, "500".to_owned()));
    })
    .await;
}

#[tokio::test]
async fn wire_budget_control_500_rows_split_into_three_statements_persist_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let control = "\u{1}";
        let source_type = control.repeat(100);
        let values = batch500_values(&source_type, &source_type, &control.repeat(190), "", 500);
        assert!(wire_body_len(&values) > WIRE_LIMIT);
        let chunks = wire_chunks(&values).unwrap();
        assert_eq!(chunks.len(), 3);
        for chunk in &chunks {
            assert!(wire_body_len(chunk) <= WIRE_LIMIT);
        }
        assert_eq!(exec_wire_chunks(&pool, &chunks, "wire-control").await, 500);
        assert_eq!(
            batch500_type_totals(&pool, &source_type).await,
            (500, "500".to_owned())
        );
        assert_eq!(totals48(&pool, "co").await, (500, "500".to_owned()));
    })
    .await;
}

fn wire_exact_values(tag: &str, extra: usize) -> Vec<Value> {
    let control = "\u{1}".repeat(154);
    let mut rows: Vec<Vec<Value>> = (0..500)
        .map(|index| {
            batch500_row(
                "test_batch_exact",
                "total",
                &format!("{tag}{:03}{control}", index + 1),
            )
        })
        .collect();
    let flat = |rows: &[Vec<Value>]| {
        rows.iter().flatten().cloned().collect::<Vec<Value>>()
    };
    let deficit = WIRE_LIMIT + extra - wire_body_len(&flat(&rows));
    assert!(deficit <= 500 * 46);
    let mut rest = deficit;
    for row in &mut rows {
        let take = rest.min(46);
        rest -= take;
        if take > 0 {
            let source_id = row[2].as_str().unwrap().to_owned();
            row[2] = json!(format!("{source_id}{}", "a".repeat(take)));
        }
    }
    assert_eq!(rest, 0);
    flat(&rows)
}

#[tokio::test]
async fn wire_budget_exact_body_limit_one_statement_one_byte_over_splits_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let exact = wire_exact_values("x", 0);
        assert_eq!(wire_body_len(&exact), WIRE_LIMIT);
        let exact_chunks = wire_chunks(&exact).unwrap();
        assert_eq!(exact_chunks.len(), 1);
        assert_eq!(
            exec_wire_chunks(&pool, &exact_chunks, "wire-exact").await,
            500
        );
        assert_eq!(wire_prefix_totals(&pool, "x").await, (500, "500".to_owned()));
        let over = wire_exact_values("y", 1);
        assert_eq!(wire_body_len(&over), WIRE_LIMIT + 1);
        let over_chunks = wire_chunks(&over).unwrap();
        assert_eq!(over_chunks.len(), 2);
        for chunk in &over_chunks {
            assert!(wire_body_len(chunk) <= WIRE_LIMIT);
        }
        assert_eq!(exec_wire_chunks(&pool, &over_chunks, "wire-over").await, 500);
        assert_eq!(wire_prefix_totals(&pool, "y").await, (500, "500".to_owned()));
        assert_eq!(
            batch500_type_totals(&pool, "test_batch_exact").await,
            (1000, "1000".to_owned())
        );
    })
    .await;
}

#[tokio::test]
async fn wire_budget_single_row_over_body_limit_fails_closed_without_persisting_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let values = batch500_row(
            "test_batch_pad",
            "total",
            &format!("x{}", "\n".repeat(300_000)),
        );
        assert!(wire_body_len(&values) > WIRE_LIMIT);
        assert!(wire_chunks(&values).is_err());
        let result = exec48(
            &pool,
            WIRE_BATCH_KIND,
            values,
            "wire-pad-key",
            "maker-1",
            "assign-maker",
        )
        .await;
        assert!(matches!(result, Err(PgTransactionError::Business(_))));
        assert_eq!(
            batch500_type_totals(&pool, "test_batch_pad").await,
            (0, "0".to_owned())
        );
    })
    .await;
}

#[test]
fn wire_budget_lone_surrogate_wire_form_is_rejected_by_rust_json() {
    let raw = r#"{"kind":"money_snapshot_batch_insert","values":["bad\ud800id"],"now":1000000000000}"#;
    assert!(serde_json::from_str::<Value>(raw).is_err());
}

