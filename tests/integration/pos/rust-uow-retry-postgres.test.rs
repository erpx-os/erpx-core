#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

async fn probe(pool: &DatabasePool, sql: &'static str) -> i64 {
    sqlx::query_scalar::<_, i64>(sql)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn reset(pool: &DatabasePool) {
    sqlx::query("DELETE FROM uow_retry_probe")
        .execute(pool.raw())
        .await
        .unwrap();
}

#[tokio::test]
async fn uow_retry_attempts_roll_back_and_eventual_success_commits_once() {
    fixture::with_database(4, |pool| async move {
        sqlx::query("CREATE TABLE uow_retry_probe(id INT PRIMARY KEY, note TEXT NOT NULL)")
            .execute(pool.raw())
            .await
            .unwrap();
        let uow = PgUnitOfWork::new(pool.clone());

        let hits = Arc::new(AtomicUsize::new(0));
        let seen = hits.clone();
        let ok = uow
            .run::<i64, BusinessError, _>(
                TransactionOptions::default(),
                move |connection| {
                    let seen = seen.clone();
                    Box::pin(async move {
                        let n = seen.fetch_add(1, Ordering::SeqCst) + 1;
                        sqlx::query("INSERT INTO uow_retry_probe(id,note) VALUES($1,'probe')")
                            .bind(n as i32)
                            .execute(&mut *connection)
                            .await?;
                        if n < 3 {
                            return Err(
                                PersistenceError::serialization_failure("UOW_RETRY_TEST").into(),
                            );
                        }
                        Ok(n as i64)
                    })
                },
            )
            .await;
        assert_eq!(ok.unwrap(), 3);
        assert_eq!(hits.load(Ordering::SeqCst), 3);
        assert_eq!(
            probe(&pool, "SELECT count(*) FROM uow_retry_probe").await,
            1
        );
        reset(&pool).await;

        let hits = Arc::new(AtomicUsize::new(0));
        let seen = hits.clone();
        let err = uow
            .run::<i64, BusinessError, _>(
                TransactionOptions::default(),
                move |connection| {
                    let seen = seen.clone();
                    Box::pin(async move {
                        seen.fetch_add(1, Ordering::SeqCst);
                        sqlx::query("INSERT INTO uow_retry_probe(id,note) VALUES($1,'probe')")
                            .bind(1)
                            .execute(&mut *connection)
                            .await?;
                        Err(PersistenceError::serialization_failure("UOW_RETRY_TEST").into())
                    })
                },
            )
            .await;
        assert_eq!(hits.load(Ordering::SeqCst), 4);
        match err {
            Err(PgTransactionError::Persistence(error)) => assert!(error.retryable()),
            other => panic!("expected retryable persistence failure, got {other:?}"),
        }
        assert_eq!(
            probe(&pool, "SELECT count(*) FROM uow_retry_probe").await,
            0
        );

        let hits = Arc::new(AtomicUsize::new(0));
        let seen = hits.clone();
        let err = uow
            .run::<i64, BusinessError, _>(
                TransactionOptions::default(),
                move |connection| {
                    let seen = seen.clone();
                    Box::pin(async move {
                        seen.fetch_add(1, Ordering::SeqCst);
                        sqlx::query("INSERT INTO uow_retry_probe(id,note) VALUES($1,'probe')")
                            .bind(1)
                            .execute(&mut *connection)
                            .await?;
                        Err(BusinessError::new(
                            FailureKind::Conflict,
                            "UOW_TEST_BUSINESS",
                            "Business failure must not retry.",
                        )
                        .into())
                    })
                },
            )
            .await;
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        match err {
            Err(PgTransactionError::Business(error)) => {
                assert_eq!(error.code, "UOW_TEST_BUSINESS")
            }
            other => panic!("expected business failure, got {other:?}"),
        }
        assert_eq!(
            probe(&pool, "SELECT count(*) FROM uow_retry_probe").await,
            0
        );

        let hits = Arc::new(AtomicUsize::new(0));
        let seen = hits.clone();
        let err = uow
            .run::<i64, BusinessError, _>(
                TransactionOptions::default(),
                move |connection| {
                    let seen = seen.clone();
                    Box::pin(async move {
                        seen.fetch_add(1, Ordering::SeqCst);
                        sqlx::query("INSERT INTO uow_retry_probe(id,note) VALUES($1,'probe')")
                            .bind(1)
                            .execute(&mut *connection)
                            .await?;
                        Err(PersistenceError::new("POSTGRES_OPERATION_FAILED").into())
                    })
                },
            )
            .await;
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        match err {
            Err(PgTransactionError::Persistence(error)) => assert!(!error.retryable()),
            other => panic!("expected non-retryable persistence failure, got {other:?}"),
        }
        assert_eq!(
            probe(&pool, "SELECT count(*) FROM uow_retry_probe").await,
            0
        );

        let hits = Arc::new(AtomicUsize::new(0));
        let seen = hits.clone();
        let err = uow
            .run_once::<i64, BusinessError, _>(
                TransactionOptions::default(),
                move |connection| {
                    let seen = seen.clone();
                    Box::pin(async move {
                        seen.fetch_add(1, Ordering::SeqCst);
                        sqlx::query("INSERT INTO uow_retry_probe(id,note) VALUES($1,'probe')")
                            .bind(1)
                            .execute(&mut *connection)
                            .await?;
                        Err(PersistenceError::serialization_failure("UOW_RETRY_TEST").into())
                    })
                },
            )
            .await;
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        match err {
            Err(PgTransactionError::Persistence(error)) => assert!(error.retryable()),
            other => panic!("expected retryable persistence failure, got {other:?}"),
        }
        assert_eq!(
            probe(&pool, "SELECT count(*) FROM uow_retry_probe").await,
            0
        );

        let hits = Arc::new(AtomicUsize::new(0));
        let seen = hits.clone();
        let err = uow
            .run::<i64, BusinessError, _>(
                TransactionOptions::default(),
                move |connection| {
                    let seen = seen.clone();
                    Box::pin(async move {
                        let n = seen.fetch_add(1, Ordering::SeqCst) + 1;
                        sqlx::query("INSERT INTO uow_retry_probe(id,note) VALUES($1,'probe')")
                            .bind(n as i32)
                            .execute(&mut *connection)
                            .await?;
                        let _ = sqlx::query("SELECT pg_terminate_backend(pg_backend_pid())")
                            .execute(&mut *connection)
                            .await;
                        Ok(n as i64)
                    })
                },
            )
            .await;
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        match err {
            Err(PgTransactionError::Persistence(error)) => {
                assert_eq!(error.code, "TRANSACTION_COMMIT_AMBIGUOUS");
                assert!(!error.retryable())
            }
            other => panic!("expected ambiguous commit failure, got {other:?}"),
        }
        assert_eq!(
            probe(&pool, "SELECT count(*) FROM uow_retry_probe").await,
            0
        );
    })
    .await;
}
