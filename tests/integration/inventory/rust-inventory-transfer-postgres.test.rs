#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_inventory_server::public::transfers::{
    TransferAction, TransferActionInput, TransferLineInput, TransferSaveInput, TransferSavePlan,
    TransferTransitionPlan, TransferTransitionSource, apply_transfer_save,
    apply_transfer_transition, lock_transfer_sources, plan_save, plan_transition,
    read_transfer_save_source, read_transfer_transition_source,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::Connection;

const KEY: &str = "supply:transfer:save:1";
const NUMBER: &str = "TR-SUPPLY1";

fn input(expected: Option<i64>) -> TransferSaveInput {
    TransferSaveInput {
        source_warehouse_id: "warehouse".into(),
        target_warehouse_id: "warehouse-two".into(),
        transfer_date: "2026-11-13".into(),
        delivery_mode: None,
        arrival_due_date: None,
        reason: "Move replenishment stock".into(),
        expected_version: expected,
        lines: vec![TransferLineInput {
            product_id: "untracked".into(),
            quantity: "2".into(),
            allocations: Vec::new(),
        }],
    }
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        other => panic!("expected an owner business failure, got {other:?}"),
    }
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
    let mut c = pool.raw().begin().await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id)VALUES \
         ('company','company','company','Company','company');\
         INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id)VALUES \
         ('branch','branch','branch','Branch','company','company','branch'),\
         ('branch-two','branch','branch-two','Second branch','company','company','branch-two');\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name)VALUES \
         ('warehouse','company','branch','W1','Main warehouse'),\
         ('warehouse-two','company','branch-two','W2','Second warehouse');\
         INSERT INTO commerce_products(id,company_id,sku,name,price_minor,tracking_mode)VALUES \
         ('untracked','company','U1','Untracked product',1000,'none');\
         INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor)VALUES \
         ('warehouse','untracked',7000,7000);\
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,state,created_at)VALUES \
         ('period-transfer','company','FY26','2026-01-01','2026-12-31','open',0);",
    )
    .execute(&mut *c)
    .await
    .unwrap();
    c.commit().await.unwrap();
}

async fn run_save(
    pool: &DatabasePool,
    actor: &str,
    id: Option<&str>,
    value: TransferSaveInput,
) -> Result<TransferSavePlan, PgTransactionError<BusinessError>> {
    let actor = actor.to_owned();
    let id = id.map(|value| value.to_owned());
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |c| {
            let actor = actor.clone();
            let id = id.clone();
            let value = value.clone();
            Box::pin(async move {
                lock_transfer_sources(c).await?;
                let source =
                    read_transfer_save_source(c, "company", None, id.as_deref(), &value).await?;
                let plan = plan_save(
                    &source,
                    &value,
                    &actor,
                    "company",
                    &format!("transfer-{KEY}"),
                    NUMBER,
                )?;
                apply_transfer_save(c, &plan, KEY, &actor, 100, id.is_some()).await?;
                Ok(plan)
            })
        })
        .await
}

async fn run_save_error(
    pool: &DatabasePool,
    actor: &str,
    id: Option<&str>,
    value: TransferSaveInput,
) -> BusinessError {
    run_save(pool, actor, id, value)
        .await
        .map_err(business)
        .unwrap_err()
}

async fn run_transition(
    pool: &DatabasePool,
    actor: &str,
    action: TransferAction,
    expected: i64,
    key: &str,
    at: i64,
) -> Result<TransferTransitionPlan, PgTransactionError<BusinessError>> {
    let id = format!("transfer-{KEY}");
    let actor = actor.to_owned();
    let key = key.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |c| {
            let id = id.clone();
            let actor = actor.clone();
            let key = key.clone();
            Box::pin(async move {
                lock_transfer_sources(c).await?;
                let source =
                    read_transfer_transition_source(c, "company", None, &id, action).await?;
                let value = TransferActionInput {
                    expected_version: expected,
                    reason: Some("Independent receipt review".into()),
                    attachment_set_ids: Vec::new(),
                };
                let plan = plan_transition(&source, &value, action, &actor)?;
                apply_transfer_transition(c, &plan, &key, &actor, at).await?;
                Ok(plan)
            })
        })
        .await
}

async fn run_transition_error(
    pool: &DatabasePool,
    actor: &str,
    action: TransferAction,
    expected: i64,
    key: &str,
    at: i64,
) -> BusinessError {
    run_transition(pool, actor, action, expected, key, at)
        .await
        .map_err(business)
        .unwrap_err()
}

async fn run_read(pool: &DatabasePool, action: TransferAction) -> TransferTransitionSource {
    let id = format!("transfer-{KEY}");
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |c| {
            let id = id.clone();
            Box::pin(async move {
                lock_transfer_sources(c).await?;
                let source =
                    read_transfer_transition_source(c, "company", None, &id, action).await?;
                Ok(source)
            })
        })
        .await
        .unwrap()
}

async fn counts(pool: &DatabasePool, id: &str) -> (i64, i64, i64, i64, i64) {
    let mut connection = pool.raw().acquire().await.unwrap();
    sqlx::query_as(
        "SELECT \
         (SELECT count(*) FROM inventory_transfers WHERE id=$1),\
         (SELECT count(*) FROM inventory_transfer_lines WHERE transfer_id=$1),\
         (SELECT count(*) FROM inventory_transfer_lot_allocations a JOIN inventory_transfer_lines l ON l.id=a.transfer_line_id WHERE l.transfer_id=$1),\
         (SELECT count(*) FROM inventory_transfer_moves WHERE transfer_id=$1),\
         (SELECT count(*) FROM inventory_transfer_decisions WHERE transfer_id=$1)",
    )
    .bind(id)
    .fetch_one(&mut *connection)
    .await
    .unwrap()
}

async fn stock(pool: &DatabasePool, warehouse: &str) -> (i64, i64) {
    sqlx::query_as(
        "SELECT quantity_milli,value_minor FROM commerce_stock \
         WHERE warehouse_id=$1 AND product_id='untracked'",
    )
    .bind(warehouse)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

#[tokio::test]
async fn transfer_create_read_conflict_and_denied_actor() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let id = format!("transfer-{KEY}");

        assert_eq!(counts(&pool, &id).await, (0, 0, 0, 0, 0));

        let plan = run_save(&pool, "maker", None, input(None)).await.unwrap();
        assert_eq!(plan.id, id);
        assert_eq!(plan.version, 1);
        assert_eq!(plan.total_value_minor, 2_000);
        assert_eq!(plan.lines.len(), 1);
        assert_eq!(plan.lines[0].product_id, "untracked");
        assert_eq!(plan.lines[0].quantity_milli, 2_000);
        assert_eq!(plan.lines[0].value_minor, 2_000);
        assert_eq!(counts(&pool, &id).await, (1, 1, 0, 0, 0));

        let mut connection = pool.raw().acquire().await.unwrap();
        let row: (String, String, String, String, String, String, i64, i64, String, String, String) =
            sqlx::query_as(
                "SELECT source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,\
                 number,status,version,total_value_minor,created_by,prepared_by,delivery_mode \
                 FROM inventory_transfers WHERE id=$1",
            )
            .bind(&id)
            .fetch_one(&mut *connection)
            .await
            .unwrap();
        assert_eq!(
            row,
            (
                "warehouse".into(),
                "warehouse-two".into(),
                "branch".into(),
                "branch-two".into(),
                NUMBER.into(),
                "draft".into(),
                1,
                2_000,
                "maker".into(),
                "maker".into(),
                "direct".into(),
            )
        );
        let line: (String, i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT product_id,quantity_milli,value_minor,source_quantity_milli,source_value_minor,ordinal \
             FROM inventory_transfer_lines WHERE transfer_id=$1",
        )
        .bind(&id)
        .fetch_one(&mut *connection)
        .await
        .unwrap();
        assert_eq!(line, ("untracked".into(), 2_000, 2_000, 7_000, 7_000, 0));
        drop(connection);
        assert_eq!(stock(&pool, "warehouse").await, (7_000, 7_000));

        let read = run_read(&pool, TransferAction::Submit).await;
        assert_eq!(read.transfer.id, id);
        assert_eq!(read.transfer.status, "draft");
        assert_eq!(read.transfer.version, 1);
        assert_eq!(read.transfer.created_by, "maker");
        assert_eq!(read.lines.len(), 1);
        assert_eq!(read.lines[0].product_id, "untracked");
        assert_eq!(read.lines[0].quantity_milli, 2_000);
        assert_eq!(read.lines[0].value_minor, 2_000);
        assert_eq!(read.lines[0].source_quantity_milli, 7_000);
        assert_eq!(read.lines[0].source_value_minor, 7_000);

        assert_eq!(
            run_save_error(&pool, "outsider", Some(id.as_str()), input(Some(1)))
                .await
                .code,
            "TRANSFER_LOCKED"
        );
        assert_eq!(counts(&pool, &id).await, (1, 1, 0, 0, 0));

        assert_eq!(
            run_transition_error(&pool, "outsider", TransferAction::Submit, 1, "supply-transfer-submit-denied", 101)
                .await
                .code,
            "TRANSFER_ACTION_FORBIDDEN"
        );
        assert_eq!(counts(&pool, &id).await, (1, 1, 0, 0, 0));

        assert_eq!(
            run_save_error(&pool, "maker", Some(id.as_str()), input(Some(99)))
                .await
                .code,
            "TRANSFER_VERSION_CHANGED"
        );
        assert_eq!(
            run_save_error(&pool, "maker", Some(id.as_str()), input(None))
                .await
                .code,
            "TRANSFER_VERSION_CHANGED"
        );
        assert_eq!(counts(&pool, &id).await, (1, 1, 0, 0, 0));

        let submitted = run_transition(
            &pool,
            "maker",
            TransferAction::Submit,
            1,
            "supply-transfer-submit-1",
            101,
        )
        .await
        .unwrap();
        assert_eq!(submitted.status, "submitted");
        assert_eq!(submitted.version, 2);
        assert_eq!(counts(&pool, &id).await, (1, 1, 0, 0, 0));

        assert_eq!(
            run_transition_error(&pool, "maker", TransferAction::Submit, 1, "supply-transfer-submit-1", 101)
                .await
                .code,
            "TRANSFER_VERSION_CHANGED"
        );
        assert_eq!(counts(&pool, &id).await, (1, 1, 0, 0, 0));

        assert_eq!(
            run_transition_error(&pool, "maker", TransferAction::Post, 2, "supply-transfer-post-denied", 102)
                .await
                .code,
            "TRANSFER_ACTION_FORBIDDEN"
        );
        assert_eq!(counts(&pool, &id).await, (1, 1, 0, 0, 0));
        assert_eq!(stock(&pool, "warehouse").await, (7_000, 7_000));
        let target_rows: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM commerce_stock WHERE warehouse_id='warehouse-two' AND product_id='untracked'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(target_rows, 0);

        sqlx::query(
            "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json)VALUES('supply-transfer-post-1','inventory.transfer.post','reviewer','hash',$1,'{}',0,'{\"companyId\":\"company\"}')",
        )
        .bind(&id)
        .execute(pool.raw())
        .await
        .unwrap();

        let posted = run_transition(
            &pool,
            "reviewer",
            TransferAction::Post,
            2,
            "supply-transfer-post-1",
            102,
        )
        .await
        .unwrap();
        assert_eq!(posted.status, "posted");
        assert_eq!(posted.version, 3);
        assert_eq!(posted.moves.len(), 1);
        assert_eq!(counts(&pool, &id).await, (1, 1, 0, 2, 1));
        assert_eq!(stock(&pool, "warehouse").await, (5_000, 5_000));
        assert_eq!(stock(&pool, "warehouse-two").await, (2_000, 2_000));

        let row: (String, i64, String) = sqlx::query_as(
            "SELECT status,version,approved_by FROM inventory_transfers WHERE id=$1",
        )
        .bind(&id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(row, ("posted".into(), 3, "reviewer".into()));

        let read = run_read(&pool, TransferAction::Post).await;
        assert_eq!(read.transfer.id, id);
        assert_eq!(read.transfer.status, "posted");
        assert_eq!(read.transfer.version, 3);
        assert_eq!(read.lines.len(), 1);
        assert_eq!(read.lines[0].quantity_milli, 2_000);

        assert_eq!(
            run_transition_error(&pool, "reviewer", TransferAction::Post, 2, "supply-transfer-post-1", 102)
                .await
                .code,
            "TRANSFER_VERSION_CHANGED"
        );
        assert_eq!(counts(&pool, &id).await, (1, 1, 0, 2, 1));
    })
    .await;
}
