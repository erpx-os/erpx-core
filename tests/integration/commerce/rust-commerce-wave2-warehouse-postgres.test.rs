#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_commerce_server::public::wave2::{PgWarehouseSave, save_warehouse};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, TimestampMillis};
use serde_json::Value;
use sqlx::Row;

type Error = PgTransactionError<BusinessError>;
const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

fn raw() -> Value {
    serde_json::json!({"id":null,"record":"warehouse-k","companyId":"company","branchId":"branch","code":"WH1","name":"Main","status":"active","now":1000,"actorId":"u"})
}

async fn setup(pool: &DatabasePool) {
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
         ('company','company','company','Company',NULL,'company','company','active',1),\
         ('branch','branch','branch','Branch','company','company','branch','active',1);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn run_save(
    pool: &DatabasePool,
    actor: &str,
    body: Value,
    key: &str,
) -> Result<Value, Error> {
    let actor = actor.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<Value, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let body = body.clone();
            let key = key.to_owned();
            Box::pin(async move {
                let scope = body
                    .get("companyId")
                    .and_then(|value| value.as_str())
                    .unwrap_or_default()
                    .to_owned();
                let command_key = CommandKey::new(key)?;
                let mut repository = PgWarehouseSave::new(&mut *connection, &scope);
                save_warehouse(&actor, &body, Some(&command_key), &mut repository, NOW).await
            })
        })
        .await
}

async fn run_save_error(
    pool: &DatabasePool,
    actor: &str,
    body: Value,
    key: &str,
) -> BusinessError {
    match run_save(pool, actor, body, key).await {
        Err(PgTransactionError::Business(error)) => error,
        Err(error) => panic!("SAVE_FAILED error={error:?}"),
        Ok(value) => panic!("SAVE_SUCCEEDED value={value}"),
    }
}

async fn counts(pool: &DatabasePool) -> (i64, i64, i64, i64) {
    sqlx::query_as(
        "SELECT \
         (SELECT count(*) FROM commerce_warehouses WHERE id='warehouse-k'),\
         (SELECT count(*) FROM command_receipts WHERE command_id='wave2:wave2-key-1'),\
         (SELECT count(*) FROM audit_events WHERE command_id='wave2-key-1'),\
         (SELECT count(*) FROM outbox_events WHERE command_id='wave2-key-1')",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

#[tokio::test]
async fn warehouse_create_writes_receipt_audit_outbox_and_replays() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let result = run_save(&pool, "actor-1", raw(), "wave2-key-1")
            .await
            .unwrap_or_else(|error| panic!("SAVE_FAILED error={error:?}"));
        assert_eq!(result, serde_json::json!({"id":"warehouse-k","companyId":"company"}));
        assert_eq!(counts(&pool).await, (1, 1, 1, 1));
        let row = sqlx::query(
            "SELECT result_json::jsonb AS result, authority_json::jsonb AS authority FROM command_receipts WHERE command_id='wave2:wave2-key-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(row.get::<Value, _>("result")["id"], "warehouse-k");
        let payload: Value = sqlx::query_scalar(
            "SELECT payload_json::jsonb FROM outbox_events WHERE command_id='wave2-key-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(payload["recordId"], "warehouse-k");
        let replay = run_save(&pool, "actor-1", raw(), "wave2-key-1").await.unwrap();
        assert_eq!(replay, result);
        assert_eq!(counts(&pool).await, (1, 1, 1, 1));
        let denied = run_save_error(&pool, "actor-2", raw(), "wave2-key-1").await;
        assert_eq!(denied.code, "IDEMPOTENCY_CONFLICT");
        assert_eq!(counts(&pool).await, (1, 1, 1, 1));
    })
    .await;
}
