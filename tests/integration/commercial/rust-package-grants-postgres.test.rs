#[path = "../../support/rust-postgres.rs"]
#[allow(dead_code)]
mod fixture;
use erpx_commercial_server::public::owner_write::{PgOwnerWrite, execute_owner_write};
use erpx_commercial_server::public::purchases::*;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId, TimestampMillis, UserId,
};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

fn holding() -> HoldingId {
    HoldingId::new("holding").unwrap()
}

fn company() -> CompanyId {
    CompanyId::new("company").unwrap()
}

struct CommandClock;

impl Clock for CommandClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(2000)
    }
}

/// Synthetic current-policy sources in this leased test database. Production
/// Platform authority and owner obligation ports are composition concerns.
struct GrantPolicy {
    denied: bool,
}

impl PgPackageGrantPolicy for GrantPolicy {
    async fn prepare_sources(
        &mut self,
        _: &mut PgConnection,
        _: &GrantChange,
    ) -> Result<(), Error> {
        Ok(())
    }
    async fn authorize(
        &mut self,
        _: &mut PgConnection,
        _: &HoldingId,
        _: &CompanyId,
    ) -> Result<UserId, Error> {
        if self.denied {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "FIXTURE_GRANT_FORBIDDEN",
                "Fixture authority denied.",
            )
            .into());
        }
        UserId::new("synthetic-actor").map_err(Error::from)
    }
    async fn obligations(
        &mut self,
        _: &mut PgConnection,
        _: &CompanyId,
        _: &str,
    ) -> Result<i64, Error> {
        Ok(0)
    }
}

struct Review;

impl PgPackageBatchReview for Review {
    async fn prepare_sources(
        &mut self,
        _: &mut PgConnection,
        _: &GrantChange,
    ) -> Result<(), Error> {
        Ok(())
    }
    async fn verify(&mut self, _: &mut PgConnection, _: &GrantBatchPreview) -> Result<(), Error> {
        Ok(())
    }
    async fn retain(&mut self, _: &mut PgConnection, _: &GrantBatchPreview) -> Result<(), Error> {
        Ok(())
    }
}

async fn setup(pool: &DatabasePool) {
    let files = load_migrations(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres"),
        MigrationTrack::HoldingWrite,
    )
    .await
    .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::query(
        "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) VALUES('company','legal',1,'active',0,3000,1,'Synthetic approval','PRIVATE_GRANT_EVIDENCE',1000)",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) VALUES('event','company','legal','synthetic-actor','synthetic-hash',NULL,'{\"companyId\":\"company\",\"packageId\":\"legal\",\"packageVersion\":1,\"state\":\"active\",\"startsAt\":0,\"endsAt\":3000,\"version\":1,\"reason\":\"Synthetic approval\",\"evidence\":\"PRIVATE_GRANT_EVIDENCE\"}',1000)",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

fn current() -> CompanyPackageGrant {
    CompanyPackageGrant {
        company_id: "company".into(),
        package_id: "legal".into(),
        package_version: 1,
        state: "active".into(),
        starts_at: 0,
        ends_at: Some(3000),
        version: 1,
        reason: "Synthetic approval".into(),
        evidence: "PRIVATE_GRANT_EVIDENCE".into(),
    }
}

fn change(state: &str, version: i64, key: &str) -> GrantChange {
    GrantChange {
        grant: CompanyPackageGrant {
            state: state.into(),
            version,
            reason: format!("Reviewed transition to {state}"),
            ..current()
        },
        expected_version: version - 1,
        idempotency_key: key.into(),
    }
}

fn batch(state: &str, version: i64, key: &str) -> GrantBatch {
    let grants = [current()];
    GrantBatch {
        company_id: "company".into(),
        expected_revision: package_grant_revision("company", &grants).unwrap(),
        changes: vec![BatchChange {
            expected_version: version - 1,
            grant: CompanyPackageGrant {
                state: state.into(),
                version,
                reason: format!("Reviewed transition to {state}"),
                ..current()
            },
        }],
        idempotency_key: key.into(),
    }
}

async fn preview(pool: &DatabasePool, input: GrantChange) -> Result<GrantPreview, Error> {
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let input = input.clone();
            Box::pin(async move {
                let catalogue = current_package_catalogue()?;
                let mut policy = GrantPolicy { denied: false };
                PgPackageGrantCommands::new(
                    holding(),
                    company(),
                    connection,
                    &catalogue,
                    &mut policy,
                    &CommandClock,
                )
                .preview(&input)
                .await
            })
        })
        .await
}

async fn apply(pool: &DatabasePool, input: GrantChange) -> Result<CompanyPackageGrant, Error> {
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let input = input.clone();
            Box::pin(async move {
                let catalogue = current_package_catalogue()?;
                let mut policy = GrantPolicy { denied: false };
                PgPackageGrantCommands::new(
                    holding(),
                    company(),
                    connection,
                    &catalogue,
                    &mut policy,
                    &CommandClock,
                )
                .apply(&input)
                .await
            })
        })
        .await
}

async fn apply_denied(pool: &DatabasePool, input: GrantChange) -> Result<CompanyPackageGrant, Error> {
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let input = input.clone();
            Box::pin(async move {
                let catalogue = current_package_catalogue()?;
                let mut policy = GrantPolicy { denied: true };
                PgPackageGrantCommands::new(
                    holding(),
                    company(),
                    connection,
                    &catalogue,
                    &mut policy,
                    &CommandClock,
                )
                .apply(&input)
                .await
            })
        })
        .await
}

async fn preview_batch(pool: &DatabasePool, input: GrantBatch) -> Result<GrantBatchPreview, Error> {
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let input = input.clone();
            Box::pin(async move {
                let catalogue = current_package_catalogue()?;
                let mut policy = GrantPolicy { denied: false };
                PgPackageGrantCommands::new(
                    holding(),
                    company(),
                    connection,
                    &catalogue,
                    &mut policy,
                    &CommandClock,
                )
                .preview_batch(&input, &mut Review)
                .await
            })
        })
        .await
}

async fn apply_batch(pool: &DatabasePool, input: GrantBatch) -> Result<GrantBatchPreview, Error> {
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let input = input.clone();
            Box::pin(async move {
                let catalogue = current_package_catalogue()?;
                let mut policy = GrantPolicy { denied: false };
                PgPackageGrantCommands::new(
                    holding(),
                    company(),
                    connection,
                    &catalogue,
                    &mut policy,
                    &CommandClock,
                )
                .apply_batch(&input, &mut Review)
                .await
            })
        })
        .await
}

async fn apply_batch_denied(
    pool: &DatabasePool,
    input: GrantBatch,
) -> Result<GrantBatchPreview, Error> {
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let input = input.clone();
            Box::pin(async move {
                let catalogue = current_package_catalogue()?;
                let mut policy = GrantPolicy { denied: true };
                PgPackageGrantCommands::new(
                    holding(),
                    company(),
                    connection,
                    &catalogue,
                    &mut policy,
                    &CommandClock,
                )
                .apply_batch(&input, &mut Review)
                .await
            })
        })
        .await
}

#[tokio::test]
async fn package_grant_preview_and_apply_replay_their_exact_receipt() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;

        let batch_preview = batch("draining", 2, "native-grant-batch-001");
        let comparison = preview_batch(&pool, batch_preview.clone()).await.unwrap();
        assert_eq!(comparison.before.len(), 1);
        assert_eq!(comparison.before[0].state, "active");
        assert_eq!(comparison.after[0].state, "draining");
        assert_eq!(comparison.after[0].version, 2);

        let applied = apply_batch(&pool, batch_preview.clone()).await.unwrap();
        assert_eq!(applied.after[0].state, "draining");
        let replay = apply_batch(&pool, batch_preview.clone()).await.unwrap();
        assert_eq!(replay.after, applied.after);

        assert!(matches!(
            apply_batch_denied(&pool, batch_preview.clone()).await,
            Err(Error::Business(error)) if error.code == "FIXTURE_GRANT_FORBIDDEN"
        ));
        assert_eq!(
            sqlx::query_scalar::<_, i32>(
                "SELECT version FROM company_package_grants WHERE company_id='company'"
            )
            .fetch_one(pool.raw())
            .await
            .unwrap(),
            2
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM company_package_grant_events WHERE company_id='company'"
            )
            .fetch_one(pool.raw())
            .await
            .unwrap(),
            2
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM company_package_change_sets WHERE id='native-grant-batch-001'"
            )
            .fetch_one(pool.raw())
            .await
            .unwrap(),
            1
        );

        let mut changed = batch_preview;
        changed.changes[0].grant.reason = "A different reviewed transition".into();
        assert!(matches!(
            apply_batch(&pool, changed).await,
            Err(Error::Business(error)) if error.code == "IDEMPOTENCY_CONFLICT"
        ));

        let single_preview = change("inactive", 3, "native-grant-single-01");
        let previewed = preview(&pool, single_preview.clone()).await.unwrap();
        assert_eq!(previewed.before.as_ref().unwrap().state, "draining");
        assert_eq!(previewed.after.state, "inactive");
        assert_eq!(previewed.expected_version, 2);

        let receipt = apply(&pool, single_preview.clone()).await.unwrap();
        assert_eq!(receipt.state, "inactive");
        let replay = apply(&pool, single_preview.clone()).await.unwrap();
        assert_eq!(replay, receipt);

        assert!(matches!(
            apply_denied(&pool, single_preview.clone()).await,
            Err(Error::Business(error)) if error.code == "FIXTURE_GRANT_FORBIDDEN"
        ));
        assert_eq!(
            sqlx::query_scalar::<_, i32>(
                "SELECT version FROM company_package_grants WHERE company_id='company'"
            )
            .fetch_one(pool.raw())
            .await
            .unwrap(),
            3
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM company_package_grant_events WHERE id='native-grant-single-01'"
            )
            .fetch_one(pool.raw())
            .await
            .unwrap(),
            1
        );

        let mut changed = single_preview;
        changed.grant.reason = "A different reviewed transition".into();
        assert!(matches!(
            apply(&pool, changed).await,
            Err(Error::Business(error)) if error.code == "IDEMPOTENCY_CONFLICT"
        ));
    })
    .await;
}

async fn execute_review_evidence_plan(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    change_set_id: &str,
    key: &str,
) {
    let body = serde_json::json!({
        "kind": "review.evidence",
        "recordId": "company",
        "companyId": "company",
        "values": [
            change_set_id, "company", "synthetic-actor", "assignment-1",
            "platform_admin", 1, "0", "catalogue-hash", "review-hash",
            2000, 2000, "{}"
        ],
    });
    let command_key = CommandKey::new(key).unwrap();
    let mut repository = PgOwnerWrite::new(&mut *tx, "company");
    let result = execute_owner_write(
        "synthetic-actor",
        &body,
        Some(&command_key),
        &mut repository,
        TimestampMillis::new(2000),
    )
    .await
    .unwrap();
    assert_eq!(
        result,
        serde_json::json!({"id": "company", "kind": "review_evidence"})
    );
}

async fn insert_change_set(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, change_set_id: &str) {
    sqlx::query(
        "INSERT INTO company_package_change_sets(id,company_id,actor_id,request_hash,result_json,created_at) VALUES($1,'company','synthetic-actor',$2,'{}',2000)",
    )
    .bind(change_set_id)
    .bind("a".repeat(64))
    .execute(&mut **tx)
    .await
    .unwrap();
}

async fn count_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    sql: &'static str,
    id: &str,
) -> i64 {
    sqlx::query_scalar::<_, i64>(sql)
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .unwrap()
}

/// The review-evidence FK surfaces only inside the caller's transaction: the
/// change-set row is inserted (still uncommitted) before the plan runs on the
/// same connection, so the deferred FK is satisfied at commit; a rollback
/// leaves neither evidence nor receipt behind.
#[tokio::test]
async fn review_evidence_plan_satisfies_uncommitted_change_set_fk() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;

        // Rollback phase: plan + change-set vanish together.
        let mut tx = pool
            .raw()
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        insert_change_set(&mut tx, "review-plan-rollback-1").await;
        execute_review_evidence_plan(
            &mut tx,
            "review-plan-rollback-1",
            "review-plan-rollback-key",
        )
        .await;
        assert_eq!(
            count_in_tx(
                &mut tx,
                "SELECT count(*) FROM company_package_review_evidence WHERE change_set_id=$1",
                "review-plan-rollback-1",
            )
            .await,
            1
        );
        assert_eq!(
            count_in_tx(
                &mut tx,
                "SELECT count(*) FROM command_receipts WHERE command_id=$1",
                "owner-write:review-plan-rollback-key",
            )
            .await,
            1
        );
        tx.rollback().await.unwrap();
        let remaining: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM company_package_review_evidence WHERE change_set_id=$1",
        )
        .bind("review-plan-rollback-1")
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(remaining, 0);

        // Commit phase: evidence, change-set and receipt persist atomically.
        let mut tx = pool
            .raw()
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        insert_change_set(&mut tx, "review-plan-commit-1").await;
        execute_review_evidence_plan(&mut tx, "review-plan-commit-1", "review-plan-commit-key")
            .await;
        tx.commit().await.unwrap();
        let persisted: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM company_package_review_evidence WHERE change_set_id=$1",
        )
        .bind("review-plan-commit-1")
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(persisted, 1);
    })
    .await;
}
