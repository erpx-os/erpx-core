#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey};
use erpx_pms_server::public::records::{
    PgPmsRecordsRepository, PmsMovementInput, PmsRecordsActor, PmsRecordsCommand, PmsRecordsInput,
    PmsRecordsOperation, PmsRecordsResult, lock_records_sources, movement_id, pms_records,
};
use erpx_pms_server::public::room_board::PmsBoardActor;
use serde_json::{Value, json};
use sqlx::Row;

const NOW: i64 = 5_000;
const EXPIRY: i64 = 9_007_199_254_740_991;

async fn migrate(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let migrations = load_migrations(&root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
}

async fn migrate_without(pool: &DatabasePool, skip: &str) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let migrations = load_migrations(&root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    let filtered: Vec<_> = migrations
        .into_iter()
        .filter(|file| file.name() != skip)
        .collect();
    migrate_database(pool, MigrationTrack::HoldingWrite, &filtered)
        .await
        .unwrap();
}

async fn serializable(pool: &DatabasePool) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx
}

fn config() -> String {
    json!({
        "country": "TH",
        "currency": "THB",
        "minorUnit": 2,
        "timezone": "Asia/Bangkok",
        "checkIn": "14:00",
        "checkOut": "12:00",
        "cancellationPolicy": "",
        "chartId": "chart",
        "accounts": {
            "cash": "cash", "bank": "bank", "edc": "edc", "receivable": "receivable",
            "advance": "advance", "deposit": "deposit", "revenue": "revenue",
            "service": "service", "tax": "tax", "prepaidTax": "prepaidTax",
            "inventory": "inventory", "consumption": "consumption",
            "commission": "commission", "cashDifference": "cashDifference"
        },
        "taxBps": 700,
        "serviceBps": 1000,
        "taxInclusive": false,
        "advanceTax": true,
        "preparedBy": "maker",
        "approvedBy": "reviewer",
        "revision": 1
    })
    .to_string()
}

async fn seed(
    pool: &DatabasePool,
    clean: i64,
    issued: i64,
    laundry: i64,
    fresh: i64,
    deducted: i64,
    legacy: i64,
) {
    migrate(pool).await;
    sqlx::query(
        "INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) VALUES($1,$2,$3,$4,'2026-11-04',$5,$6,1,'maker',1)",
    )
    .bind("property-1")
    .bind("company")
    .bind("north")
    .bind("Hotel property-1")
    .bind("open")
    .bind(config())
    .execute(pool.raw())
    .await
    .unwrap();
    let item = json!({
        "name": "Towel", "kind": "linen", "productId": "prod-1",
        "warehouseId": "wh-1", "price": 500,
        "clean": clean, "issued": issued, "laundry": laundry, "lost": 0
    });
    sqlx::query(
        "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES($1,$2,$3,$4,1,1)",
    )
    .bind("item-1")
    .bind("property-1")
    .bind("item")
    .bind(item.to_string())
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO pms_linen_pools(item_id,property_id,fresh_units,deducted_units,legacy_deducted_units,version,updated_at) VALUES($1,$2,$3,$4,$5,1,1)",
    )
    .bind("item-1")
    .bind("property-1")
    .bind(fresh)
    .bind(deducted)
    .bind(legacy)
    .execute(pool.raw())
    .await
    .unwrap();
}

fn actor(housekeeping: bool) -> PmsRecordsActor {
    let mut permissions = vec!["pms.read".to_owned()];
    if housekeeping {
        permissions.push("pms.housekeeping".to_owned());
    }
    PmsRecordsActor {
        board: PmsBoardActor {
            user_id: "desk".into(),
            company_id: "company".into(),
            branch_id: Some("north".into()),
            department_id: None,
            permissions,
            modules: vec!["pms".into()],
            expires_at: EXPIRY,
        },
        assignment_id: "assignment-1".into(),
        role: "housekeeping".into(),
        revision: 1,
        assignment_version: 1,
    }
}

fn movement(
    operation: PmsRecordsOperation,
    quantity: i64,
    expected_version: i64,
    reason: &str,
) -> PmsRecordsCommand {
    PmsRecordsCommand {
        operation,
        property_id: "property-1".into(),
        expected_version,
        input: PmsRecordsInput::Movement(PmsMovementInput {
            item_id: "item-1".into(),
            quantity,
            room_id: String::new(),
            guest_account_id: String::new(),
            reason: reason.to_owned(),
        }),
    }
}

async fn execute(
    tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    actor: &PmsRecordsActor,
    key: &CommandKey,
    command: &PmsRecordsCommand,
    now: i64,
) -> Result<PmsRecordsResult, PgTransactionError<BusinessError>> {
    let mut repository = PgPmsRecordsRepository::new(&mut **tx);
    pms_records(actor, key, command, &mut repository, now).await
}

async fn committed(
    pool: &DatabasePool,
    key: &str,
    command: &PmsRecordsCommand,
    now: i64,
) -> PmsRecordsResult {
    let command_key = CommandKey::new(key).unwrap();
    let mut tx = serializable(pool).await;
    lock_records_sources(&mut tx).await.unwrap();
    let result = execute(&mut tx, &actor(true), &command_key, command, now)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    result
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(error) => panic!("unexpected persistence error: {error}"),
    }
}

async fn count(pool: &DatabasePool, sql: &'static str, key: &str) -> i64 {
    sqlx::query_scalar(sql)
        .bind(key)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn snapshot(pool: &DatabasePool, key: &str) -> (i64, i64, i64, i64) {
    (
        count(
            pool,
            "SELECT count(*) FROM command_receipts WHERE command_id=$1",
            key,
        )
        .await,
        count(
            pool,
            "SELECT count(*) FROM audit_events WHERE command_id=$1",
            key,
        )
        .await,
        count(
            pool,
            "SELECT count(*) FROM outbox_events WHERE command_id=$1",
            key,
        )
        .await,
        sqlx::query_scalar(
            "SELECT count(*) FROM pms_records WHERE property_id='property-1' AND kind='movement'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap(),
    )
}

async fn item_state(pool: &DatabasePool) -> (i64, i64, i64, i64, i64) {
    let row = sqlx::query(
        "SELECT version,data_json FROM pms_records WHERE property_id='property-1' AND id='item-1'",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap();
    let data: Value = serde_json::from_str(&row.get::<String, _>("data_json")).unwrap();
    (
        data["clean"].as_i64().unwrap(),
        data["issued"].as_i64().unwrap(),
        data["laundry"].as_i64().unwrap(),
        data["lost"].as_i64().unwrap(),
        row.get::<i64, _>("version"),
    )
}

async fn pool_state(pool: &DatabasePool) -> (i64, i64, i64) {
    let row = sqlx::query(
        "SELECT fresh_units,deducted_units,legacy_deducted_units FROM pms_linen_pools WHERE item_id='item-1'",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap();
    (
        row.get::<i64, _>("fresh_units"),
        row.get::<i64, _>("deducted_units"),
        row.get::<i64, _>("legacy_deducted_units"),
    )
}

async fn property_version(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar("SELECT version FROM pms_properties WHERE id='property-1'")
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn outbox_payload(pool: &DatabasePool, key: &str) -> Value {
    let raw: String =
        sqlx::query_scalar("SELECT payload_json FROM outbox_events WHERE command_id=$1")
            .bind(key)
            .fetch_one(pool.raw())
            .await
            .unwrap();
    serde_json::from_str(&raw).unwrap()
}

async fn movement_data(pool: &DatabasePool, id: &str) -> Value {
    let raw: String = sqlx::query_scalar("SELECT data_json FROM pms_records WHERE id=$1")
        .bind(id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
    serde_json::from_str(&raw).unwrap()
}

async fn stock_totals(pool: &DatabasePool) -> (i64, i64) {
    let rows: Vec<String> = sqlx::query_scalar("SELECT payload_json FROM outbox_events")
        .fetch_all(pool.raw())
        .await
        .unwrap();
    let mut effects = 0_i64;
    let mut milli = 0_i64;
    for raw in rows {
        let payload: Value = serde_json::from_str(&raw).unwrap();
        if let Some(stock) = payload.get("stockEffect") {
            effects += 1;
            milli += stock["quantityMilli"].as_i64().unwrap();
        }
    }
    (effects, milli)
}

async fn seed_property(pool: &DatabasePool) {
    sqlx::query(
        "INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) VALUES($1,$2,$3,$4,'2026-11-04',$5,$6,1,'maker',1)",
    )
    .bind("property-1")
    .bind("company")
    .bind("north")
    .bind("Hotel property-1")
    .bind("open")
    .bind(config())
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_item(pool: &DatabasePool, id: &str, data: &Value) {
    sqlx::query(
        "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES($1,$2,$3,$4,1,1)",
    )
    .bind(id)
    .bind("property-1")
    .bind("item")
    .bind(data.to_string())
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_stock(pool: &DatabasePool, quantity_milli: i64, value_minor: i64) {
    sqlx::query(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind("company")
    .bind("company")
    .bind("company")
    .bind("Company")
    .bind(None::<&str>)
    .bind("company")
    .bind(None::<&str>)
    .bind("active")
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind("north")
    .bind("branch")
    .bind("north")
    .bind("North")
    .bind(None::<&str>)
    .bind("company")
    .bind("north")
    .bind("active")
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES($1,$2,$3,$4,$5)",
    )
    .bind("wh-1")
    .bind("company")
    .bind("north")
    .bind("WH-1")
    .bind("Main warehouse")
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO commerce_products(id,company_id,sku,name,price_minor) VALUES($1,$2,$3,$4,$5)",
    )
    .bind("prod-1")
    .bind("company")
    .bind("TOWEL-1")
    .bind("Towel")
    .bind(500_i64)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor,version) VALUES($1,$2,$3,$4,1)",
    )
    .bind("wh-1")
    .bind("prod-1")
    .bind(quantity_milli)
    .bind(value_minor)
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn stock_balance(pool: &DatabasePool) -> (i64, i64, i64) {
    let row = sqlx::query(
        "SELECT quantity_milli,value_minor,version FROM commerce_stock WHERE warehouse_id='wh-1' AND product_id='prod-1'",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap();
    let quantity: i64 = row.get("quantity_milli");
    let value: i64 = row.get("value_minor");
    let version: i64 = row.get("version");
    (quantity, value, version)
}

async fn linen_moves(pool: &DatabasePool) -> Vec<(i64, i64, String, String)> {
    let rows = sqlx::query(
        "SELECT quantity_milli,value_minor,source_number,movement_date FROM pms_stock_moves WHERE property_id='property-1' ORDER BY created_at,id",
    )
    .fetch_all(pool.raw())
    .await
    .unwrap();
    rows.iter()
        .map(|row| {
            let quantity: i64 = row.get("quantity_milli");
            let value: i64 = row.get("value_minor");
            let source: String = row.get("source_number");
            let date: String = row.get("movement_date");
            (quantity, value, source, date)
        })
        .collect()
}

async fn ledger_moves(pool: &DatabasePool) -> Vec<(i64, i64, String, String)> {
    let rows = sqlx::query(
        "SELECT quantity_milli,value_minor,source_type,source_number FROM inventory_ledger WHERE warehouse_id='wh-1' AND product_id='prod-1' ORDER BY created_at,id",
    )
    .fetch_all(pool.raw())
    .await
    .unwrap();
    rows.iter()
        .map(|row| {
            let quantity: i64 = row.get("quantity_milli");
            let value: i64 = row.get("value_minor");
            let source_type: String = row.get("source_type");
            let source_number: String = row.get("source_number");
            (quantity, value, source_type, source_number)
        })
        .collect()
}

async fn seed_stock_move(pool: &DatabasePool, id: &str, quantity_milli: i64, value_minor: i64) {
    sqlx::query(
        "INSERT INTO pms_stock_moves(id,property_id,warehouse_id,product_id,quantity_milli,value_minor,movement_date,created_at,source_number) VALUES($1,'property-1','wh-1','prod-1',$2,$3,'2026-11-04',5000,'linen.issue')",
    )
    .bind(id)
    .bind(quantity_milli)
    .bind(value_minor)
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_stock_move_full(
    pool: &DatabasePool,
    id: &str,
    warehouse_id: &str,
    quantity_milli: i64,
    value_minor: i64,
    movement_date: &str,
    source_number: &str,
) {
    sqlx::query(
        "INSERT INTO pms_stock_moves(id,property_id,warehouse_id,product_id,quantity_milli,value_minor,movement_date,created_at,source_number) VALUES($1,'property-1',$2,'prod-1',$3,$4,$5,5000,$6)",
    )
    .bind(id)
    .bind(warehouse_id)
    .bind(quantity_milli)
    .bind(value_minor)
    .bind(movement_date)
    .bind(source_number)
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn clear_stock_move(pool: &DatabasePool, id: &str) {
    sqlx::query("DELETE FROM pms_stock_moves WHERE id=$1")
        .bind(id)
        .execute(pool.raw())
        .await
        .unwrap();
}

async fn assert_orphan_move_fails_closed(
    pool: &DatabasePool,
    key: &CommandKey,
    command: &PmsRecordsCommand,
    seeded: (i64, i64, &str, &str),
) {
    let mut tx = serializable(pool).await;
    lock_records_sources(&mut tx).await.unwrap();
    let error = execute(&mut tx, &actor(true), key, command, NOW)
        .await
        .unwrap_err();
    assert_eq!(business(error).code, "PMS_STOCK_CONFLICT");
    tx.rollback().await.unwrap();
    assert_eq!(item_state(pool).await, (10, 2, 2, 0, 1));
    assert_eq!(pool_state(pool).await, (5, 9, 9));
    assert_eq!(property_version(pool).await, 1);
    assert_eq!(snapshot(pool, key.as_str()).await, (0, 0, 0, 0));
    assert_eq!(stock_balance(pool).await, (10_000, 5_000, 1));
    assert_eq!(
        linen_moves(pool).await,
        vec![(seeded.0, seeded.1, seeded.2.to_owned(), seeded.3.to_owned())]
    );
}

fn assert_no_stock(payload: &Value) {
    assert!(payload.get("stockEffect").is_none(), "{payload}");
}

#[tokio::test]
async fn linen_receive_posts_no_stock_effect_and_replay_repeats_nothing() {
    fixture::with_database_scoped(4, "linen672", |holding| async move {
        seed(&holding, 10, 2, 2, 5, 9, 9).await;
        seed_stock(&holding, 10_000, 5_000).await;
        let key = CommandKey::new("linen-receive-0001").unwrap();
        let command = movement(PmsRecordsOperation::LinenReceive, 4, 1, "");
        let result = committed(&holding, key.as_str(), &command, NOW).await;
        assert_eq!(result.version, 2);
        assert_eq!(item_state(&holding).await, (14, 2, 2, 0, 2));
        assert_eq!(pool_state(&holding).await, (9, 9, 9));
        assert_eq!(property_version(&holding).await, 2);
        assert_eq!(snapshot(&holding, key.as_str()).await, (1, 1, 1, 1));
        let payload = outbox_payload(&holding, key.as_str()).await;
        assert_no_stock(&payload);
        assert_eq!(payload["operation"], "pms.linen.receive");
        let movement = movement_data(&holding, &result.id).await;
        assert_eq!(movement["kind"], "linen.receive");
        assert_eq!(movement["quantity"], 4);
        assert_eq!(stock_totals(&holding).await, (0, 0));
        assert_eq!(stock_balance(&holding).await, (10_000, 5_000, 1));
        assert!(linen_moves(&holding).await.is_empty());
        assert!(ledger_moves(&holding).await.is_empty());

        let mut replay_tx = serializable(&holding).await;
        lock_records_sources(&mut replay_tx).await.unwrap();
        let replayed = execute(&mut replay_tx, &actor(true), &key, &command, NOW + 1)
            .await
            .unwrap();
        assert_eq!(replayed, result);
        replay_tx.commit().await.unwrap();
        assert_eq!(item_state(&holding).await, (14, 2, 2, 0, 2));
        assert_eq!(pool_state(&holding).await, (9, 9, 9));
        assert_eq!(snapshot(&holding, key.as_str()).await, (1, 1, 1, 1));
        assert_eq!(stock_totals(&holding).await, (0, 0));
        assert_eq!(stock_balance(&holding).await, (10_000, 5_000, 1));
        assert!(linen_moves(&holding).await.is_empty());
        assert!(ledger_moves(&holding).await.is_empty());
    })
    .await;
}

#[tokio::test]
async fn legacy_issue_posts_no_stock_effect() {
    fixture::with_database_scoped(4, "linen672", |holding| async move {
        seed(&holding, 10, 4, 2, 0, 16, 16).await;
        seed_stock(&holding, 10_000, 5_000).await;
        let key = "linen-legacy-issue1";
        let command = movement(PmsRecordsOperation::LinenIssue, 3, 1, "");
        let result = committed(&holding, key, &command, NOW).await;
        assert_eq!(result.version, 2);
        assert_eq!(item_state(&holding).await, (7, 7, 2, 0, 2));
        assert_eq!(pool_state(&holding).await, (0, 16, 16));
        assert_eq!(snapshot(&holding, key).await, (1, 1, 1, 1));
        let payload = outbox_payload(&holding, key).await;
        assert_no_stock(&payload);
        assert_eq!(payload["operation"], "pms.linen.issue");
        assert_eq!(stock_totals(&holding).await, (0, 0));
        assert_eq!(stock_balance(&holding).await, (10_000, 5_000, 1));
        assert!(linen_moves(&holding).await.is_empty());
        assert!(ledger_moves(&holding).await.is_empty());
    })
    .await;
}

#[tokio::test]
async fn mixed_issue_within_charged_clean_posts_no_stock_effect() {
    fixture::with_database_scoped(4, "linen672", |holding| async move {
        seed(&holding, 10, 2, 2, 5, 9, 9).await;
        seed_stock(&holding, 10_000, 5_000).await;
        let key = "linen-mixed-free001";
        let command = movement(PmsRecordsOperation::LinenIssue, 3, 1, "");
        let result = committed(&holding, key, &command, NOW).await;
        assert_eq!(result.version, 2);
        assert_eq!(item_state(&holding).await, (7, 5, 2, 0, 2));
        assert_eq!(pool_state(&holding).await, (5, 9, 9));
        assert_eq!(movement_data(&holding, "item-1").await["fresh"], json!(5));
        let payload = outbox_payload(&holding, key).await;
        assert_no_stock(&payload);
        assert_eq!(stock_totals(&holding).await, (0, 0));
        let movement = movement_data(&holding, &result.id).await;
        assert_eq!(movement["kind"], "linen.issue");
        assert_eq!(movement["quantity"], 3);
        assert_eq!(stock_balance(&holding).await, (10_000, 5_000, 1));
        assert!(linen_moves(&holding).await.is_empty());
        assert!(ledger_moves(&holding).await.is_empty());
    })
    .await;
}

#[tokio::test]
async fn mixed_issue_excess_deducts_only_excess_once() {
    fixture::with_database_scoped(4, "linen672", |holding| async move {
        seed(&holding, 10, 2, 2, 5, 9, 9).await;
        seed_stock(&holding, 10_000, 5_000).await;
        let key = "linen-mixed-excess07";
        let command = movement(PmsRecordsOperation::LinenIssue, 7, 1, "");
        let result = committed(&holding, key, &command, NOW).await;
        assert_eq!(result.version, 2);
        assert_eq!(item_state(&holding).await, (3, 9, 2, 0, 2));
        assert_eq!(pool_state(&holding).await, (3, 11, 9));
        assert_eq!(movement_data(&holding, "item-1").await["fresh"], json!(3));
        assert_eq!(snapshot(&holding, key).await, (1, 1, 1, 1));
        let payload = outbox_payload(&holding, key).await;
        assert_eq!(payload["operation"], "pms.linen.issue");
        let stock = &payload["stockEffect"];
        assert_eq!(stock["id"], result.id);
        assert_eq!(stock["itemId"], "item-1");
        assert_eq!(stock["productId"], "prod-1");
        assert_eq!(stock["warehouseId"], "wh-1");
        assert_eq!(stock["quantityMilli"], -2000);
        assert_eq!(stock["date"], "2026-11-04");
        assert_eq!(stock["description"], "linen.issue");
        assert_eq!(stock_totals(&holding).await, (1, -2000));
        assert_eq!(stock_balance(&holding).await, (8_000, 4_000, 2));
        assert_eq!(
            linen_moves(&holding).await,
            vec![(
                -2_000,
                -1_000,
                "linen.issue".to_owned(),
                "2026-11-04".to_owned()
            )]
        );
        assert_eq!(
            ledger_moves(&holding).await,
            vec![(-2_000, -1_000, "pms".to_owned(), "linen.issue".to_owned())]
        );
    })
    .await;
}

#[tokio::test]
async fn fresh_issue_deducts_full_quantity_once() {
    fixture::with_database_scoped(4, "linen672", |holding| async move {
        seed(&holding, 5, 0, 0, 5, 0, 0).await;
        seed_stock(&holding, 5_000, 2_500).await;
        let key = "linen-fresh-issue05";
        let command = movement(PmsRecordsOperation::LinenIssue, 5, 1, "");
        let result = committed(&holding, key, &command, NOW).await;
        assert_eq!(item_state(&holding).await, (0, 5, 0, 0, 2));
        assert_eq!(pool_state(&holding).await, (0, 5, 0));
        let payload = outbox_payload(&holding, key).await;
        assert_eq!(payload["stockEffect"]["id"], result.id);
        assert_eq!(payload["stockEffect"]["quantityMilli"], -5000);
        assert_eq!(payload["stockEffect"]["description"], "linen.issue");
        assert_eq!(stock_totals(&holding).await, (1, -5000));
        assert_eq!(stock_balance(&holding).await, (0, 0, 2));
        assert_eq!(
            linen_moves(&holding).await,
            vec![(
                -5_000,
                -2_500,
                "linen.issue".to_owned(),
                "2026-11-04".to_owned()
            )]
        );
        assert_eq!(
            ledger_moves(&holding).await,
            vec![(-5_000, -2_500, "pms".to_owned(), "linen.issue".to_owned())]
        );
    })
    .await;
}

#[tokio::test]
async fn custody_cycle_never_re_deducts() {
    fixture::with_database_scoped(4, "linen672", |holding| async move {
        seed(&holding, 5, 0, 0, 5, 0, 0).await;
        seed_stock(&holding, 5_000, 2_500).await;
        let first = committed(
            &holding,
            "linen-cycle-issue001",
            &movement(PmsRecordsOperation::LinenIssue, 5, 1, ""),
            NOW,
        )
        .await;
        assert_eq!(first.version, 2);
        assert_eq!(pool_state(&holding).await, (0, 5, 0));
        assert_eq!(stock_totals(&holding).await, (1, -5000));
        assert_eq!(stock_balance(&holding).await, (0, 0, 2));

        let wash = committed(
            &holding,
            "linen-cycle-wash0001",
            &movement(PmsRecordsOperation::LinenWash, 5, 2, ""),
            NOW + 1,
        )
        .await;
        assert_eq!(wash.version, 3);
        assert_eq!(item_state(&holding).await, (0, 0, 5, 0, 3));
        assert_no_stock(&outbox_payload(&holding, "linen-cycle-wash0001").await);
        assert_eq!(pool_state(&holding).await, (0, 5, 0));

        committed(
            &holding,
            "linen-cycle-clean001",
            &movement(PmsRecordsOperation::LinenClean, 5, 3, ""),
            NOW + 2,
        )
        .await;
        assert_eq!(item_state(&holding).await, (5, 0, 0, 0, 4));
        assert_no_stock(&outbox_payload(&holding, "linen-cycle-clean001").await);
        assert_eq!(pool_state(&holding).await, (0, 5, 0));

        committed(
            &holding,
            "linen-cycle-reissue1",
            &movement(PmsRecordsOperation::LinenIssue, 5, 4, ""),
            NOW + 3,
        )
        .await;
        assert_eq!(item_state(&holding).await, (0, 5, 0, 0, 5));
        assert_no_stock(&outbox_payload(&holding, "linen-cycle-reissue1").await);
        assert_eq!(pool_state(&holding).await, (0, 5, 0));
        assert_eq!(stock_totals(&holding).await, (1, -5000));

        committed(
            &holding,
            "linen-cycle-return01",
            &movement(PmsRecordsOperation::LinenReturn, 5, 5, ""),
            NOW + 4,
        )
        .await;
        assert_eq!(item_state(&holding).await, (0, 0, 5, 0, 6));
        assert_no_stock(&outbox_payload(&holding, "linen-cycle-return01").await);

        committed(
            &holding,
            "linen-cycle-clean002",
            &movement(PmsRecordsOperation::LinenClean, 5, 6, ""),
            NOW + 5,
        )
        .await;
        assert_eq!(item_state(&holding).await, (5, 0, 0, 0, 7));
        assert_eq!(property_version(&holding).await, 7);
        assert_no_stock(&outbox_payload(&holding, "linen-cycle-clean002").await);
        assert_eq!(pool_state(&holding).await, (0, 5, 0));
        assert_eq!(stock_totals(&holding).await, (1, -5000));
        assert_eq!(stock_balance(&holding).await, (0, 0, 2));
        assert_eq!(
            linen_moves(&holding).await,
            vec![(
                -5_000,
                -2_500,
                "linen.issue".to_owned(),
                "2026-11-04".to_owned()
            )]
        );
        assert_eq!(
            ledger_moves(&holding).await,
            vec![(-5_000, -2_500, "pms".to_owned(), "linen.issue".to_owned())]
        );
    })
    .await;
}

#[tokio::test]
async fn loss_never_deducts_and_requires_reason() {
    fixture::with_database_scoped(4, "linen672", |holding| async move {
        seed(&holding, 10, 2, 2, 5, 9, 9).await;
        seed_stock(&holding, 10_000, 5_000).await;
        committed(
            &holding,
            "linen-loss-issue0001",
            &movement(PmsRecordsOperation::LinenIssue, 3, 1, ""),
            NOW,
        )
        .await;
        assert_eq!(item_state(&holding).await, (7, 5, 2, 0, 2));
        assert_eq!(stock_totals(&holding).await, (0, 0));

        let loss_key = CommandKey::new("linen-loss-real0001").unwrap();
        let loss = movement(PmsRecordsOperation::LinenLoss, 2, 2, "damaged");
        committed(&holding, loss_key.as_str(), &loss, NOW + 1).await;
        assert_eq!(item_state(&holding).await, (7, 3, 2, 2, 3));
        assert_no_stock(&outbox_payload(&holding, loss_key.as_str()).await);
        assert_eq!(pool_state(&holding).await, (5, 9, 9));
        assert_eq!(stock_totals(&holding).await, (0, 0));

        let bare_key = CommandKey::new("linen-loss-bare00001").unwrap();
        let bare = movement(PmsRecordsOperation::LinenLoss, 1, 3, "");
        let mut tx = serializable(&holding).await;
        lock_records_sources(&mut tx).await.unwrap();
        let error = execute(&mut tx, &actor(true), &bare_key, &bare, NOW + 2)
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "PMS_LINEN_SHORT");
        tx.rollback().await.unwrap();
        assert_eq!(item_state(&holding).await, (7, 3, 2, 2, 3));
        assert_eq!(pool_state(&holding).await, (5, 9, 9));
        assert_eq!(snapshot(&holding, bare_key.as_str()).await, (0, 0, 0, 2));
        assert_eq!(stock_balance(&holding).await, (10_000, 5_000, 1));
        assert!(linen_moves(&holding).await.is_empty());
        assert!(ledger_moves(&holding).await.is_empty());
    })
    .await;
}

#[tokio::test]
async fn issue_replay_and_key_conflict_never_repeat_the_deduction() {
    fixture::with_database_scoped(4, "linen672", |holding| async move {
        seed(&holding, 10, 2, 2, 5, 9, 9).await;
        seed_stock(&holding, 10_000, 5_000).await;
        let key = CommandKey::new("linen-replay-excess01").unwrap();
        let command = movement(PmsRecordsOperation::LinenIssue, 7, 1, "");
        let result = committed(&holding, key.as_str(), &command, NOW).await;
        assert_eq!(item_state(&holding).await, (3, 9, 2, 0, 2));
        assert_eq!(pool_state(&holding).await, (3, 11, 9));
        assert_eq!(stock_totals(&holding).await, (1, -2000));

        let mut replay_tx = serializable(&holding).await;
        lock_records_sources(&mut replay_tx).await.unwrap();
        let replayed = execute(&mut replay_tx, &actor(true), &key, &command, NOW + 1)
            .await
            .unwrap();
        assert_eq!(replayed, result);
        let changed = movement(PmsRecordsOperation::LinenIssue, 3, 1, "");
        let error = execute(&mut replay_tx, &actor(true), &key, &changed, NOW + 2)
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "IDEMPOTENCY_CONFLICT");
        replay_tx.rollback().await.unwrap();

        assert_eq!(item_state(&holding).await, (3, 9, 2, 0, 2));
        assert_eq!(property_version(&holding).await, 2);
        assert_eq!(pool_state(&holding).await, (3, 11, 9));
        assert_eq!(snapshot(&holding, key.as_str()).await, (1, 1, 1, 1));
        assert_eq!(stock_totals(&holding).await, (1, -2000));
        let payload = outbox_payload(&holding, key.as_str()).await;
        assert_eq!(payload["stockEffect"]["quantityMilli"], -2000);
        assert_eq!(stock_balance(&holding).await, (8_000, 4_000, 2));
        assert_eq!(
            linen_moves(&holding).await,
            vec![(
                -2_000,
                -1_000,
                "linen.issue".to_owned(),
                "2026-11-04".to_owned()
            )]
        );
        assert_eq!(
            ledger_moves(&holding).await,
            vec![(-2_000, -1_000, "pms".to_owned(), "linen.issue".to_owned())]
        );
    })
    .await;
}

#[tokio::test]
async fn shortfall_denial_and_stale_version_write_nothing() {
    fixture::with_database_scoped(4, "linen672", |holding| async move {
        seed(&holding, 10, 2, 2, 5, 9, 9).await;
        seed_stock(&holding, 5_000, 2_500).await;
        assert_eq!(
            PmsRecordsOperation::LinenIssue.permission(),
            "pms.housekeeping"
        );

        let denied_key = CommandKey::new("linen-denied-000001").unwrap();
        let denied_cmd = movement(PmsRecordsOperation::LinenIssue, 1, 1, "");
        let mut tx = serializable(&holding).await;
        lock_records_sources(&mut tx).await.unwrap();
        let error = execute(&mut tx, &actor(false), &denied_key, &denied_cmd, NOW)
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "PERMISSION_REQUIRED");
        tx.rollback().await.unwrap();
        assert_eq!(item_state(&holding).await, (10, 2, 2, 0, 1));
        assert_eq!(pool_state(&holding).await, (5, 9, 9));
        assert_eq!(snapshot(&holding, denied_key.as_str()).await, (0, 0, 0, 0));
        assert_eq!(stock_balance(&holding).await, (5_000, 2_500, 1));
        assert!(linen_moves(&holding).await.is_empty());
        assert!(ledger_moves(&holding).await.is_empty());

        let stale_key = CommandKey::new("linen-stale-0000001").unwrap();
        let stale_cmd = movement(PmsRecordsOperation::LinenIssue, 1, 99, "");
        let mut tx = serializable(&holding).await;
        lock_records_sources(&mut tx).await.unwrap();
        let error = execute(&mut tx, &actor(true), &stale_key, &stale_cmd, NOW + 1)
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "PMS_VERSION_CONFLICT");
        tx.rollback().await.unwrap();
        assert_eq!(item_state(&holding).await, (10, 2, 2, 0, 1));
        assert_eq!(pool_state(&holding).await, (5, 9, 9));
        assert_eq!(snapshot(&holding, stale_key.as_str()).await, (0, 0, 0, 0));
        assert_eq!(stock_totals(&holding).await, (0, 0));

        let short_key = CommandKey::new("linen-short-retry001").unwrap();
        let short_cmd = movement(PmsRecordsOperation::LinenIssue, 11, 1, "");
        let mut tx = serializable(&holding).await;
        lock_records_sources(&mut tx).await.unwrap();
        let error = execute(&mut tx, &actor(true), &short_key, &short_cmd, NOW + 2)
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "PMS_LINEN_SHORT");
        tx.rollback().await.unwrap();
        assert_eq!(item_state(&holding).await, (10, 2, 2, 0, 1));
        assert_eq!(property_version(&holding).await, 1);
        assert_eq!(pool_state(&holding).await, (5, 9, 9));
        assert_eq!(snapshot(&holding, short_key.as_str()).await, (0, 0, 0, 0));
        assert_eq!(stock_totals(&holding).await, (0, 0));

        let retry_cmd = movement(PmsRecordsOperation::LinenIssue, 10, 1, "");
        let retried = committed(&holding, short_key.as_str(), &retry_cmd, NOW + 3).await;
        assert_eq!(retried.version, 2);
        assert_eq!(item_state(&holding).await, (0, 12, 2, 0, 2));
        assert_eq!(pool_state(&holding).await, (0, 14, 9));
        assert_eq!(snapshot(&holding, short_key.as_str()).await, (1, 1, 1, 1));
        let payload = outbox_payload(&holding, short_key.as_str()).await;
        assert_eq!(payload["stockEffect"]["quantityMilli"], -5000);
        assert_eq!(stock_totals(&holding).await, (1, -5000));
        assert_eq!(stock_balance(&holding).await, (0, 0, 2));
        assert_eq!(
            linen_moves(&holding).await,
            vec![(
                -5_000,
                -2_500,
                "linen.issue".to_owned(),
                "2026-11-04".to_owned()
            )]
        );
        assert_eq!(
            ledger_moves(&holding).await,
            vec![(-5_000, -2_500, "pms".to_owned(), "linen.issue".to_owned())]
        );
    })
    .await;
}

#[tokio::test]
async fn warehouse_shortfall_rolls_back_custody_pool_and_receipt() {
    fixture::with_database_scoped(4, "linen672", |holding| async move {
        seed(&holding, 10, 2, 2, 5, 9, 9).await;
        seed_stock(&holding, 1_000, 500).await;
        let key = CommandKey::new("linen-whshort0001").unwrap();
        let command = movement(PmsRecordsOperation::LinenIssue, 7, 1, "");
        let mut tx = serializable(&holding).await;
        lock_records_sources(&mut tx).await.unwrap();
        let error = execute(&mut tx, &actor(true), &key, &command, NOW)
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "PMS_STOCK_SHORT");
        tx.rollback().await.unwrap();
        assert_eq!(item_state(&holding).await, (10, 2, 2, 0, 1));
        assert_eq!(property_version(&holding).await, 1);
        assert_eq!(pool_state(&holding).await, (5, 9, 9));
        assert_eq!(snapshot(&holding, key.as_str()).await, (0, 0, 0, 0));
        assert_eq!(stock_totals(&holding).await, (0, 0));
        assert_eq!(stock_balance(&holding).await, (1_000, 500, 1));
        assert!(linen_moves(&holding).await.is_empty());
        assert!(ledger_moves(&holding).await.is_empty());

        sqlx::query(
            "UPDATE commerce_stock SET quantity_milli=2000,value_minor=1000 WHERE warehouse_id='wh-1' AND product_id='prod-1'",
        )
        .execute(holding.raw())
        .await
        .unwrap();
        let retried = committed(&holding, key.as_str(), &command, NOW + 1).await;
        assert_eq!(retried.version, 2);
        assert_eq!(item_state(&holding).await, (3, 9, 2, 0, 2));
        assert_eq!(pool_state(&holding).await, (3, 11, 9));
        assert_eq!(snapshot(&holding, key.as_str()).await, (1, 1, 1, 1));
        assert_eq!(stock_balance(&holding).await, (0, 0, 2));
        assert_eq!(
            linen_moves(&holding).await,
            vec![(-2_000, -1_000, "linen.issue".to_owned(), "2026-11-04".to_owned())]
        );
        assert_eq!(
            ledger_moves(&holding).await,
            vec![(-2_000, -1_000, "pms".to_owned(), "linen.issue".to_owned())]
        );
    })
    .await;
}

#[tokio::test]
async fn charged_only_issue_succeeds_at_zero_warehouse_balance() {
    fixture::with_database_scoped(4, "linen672", |holding| async move {
        seed(&holding, 10, 2, 2, 5, 9, 9).await;
        seed_stock(&holding, 0, 0).await;
        let first = committed(
            &holding,
            "linen-chargefree001",
            &movement(PmsRecordsOperation::LinenIssue, 3, 1, ""),
            NOW,
        )
        .await;
        assert_eq!(first.version, 2);
        assert_eq!(item_state(&holding).await, (7, 5, 2, 0, 2));
        assert_eq!(pool_state(&holding).await, (5, 9, 9));
        assert_no_stock(&outbox_payload(&holding, "linen-chargefree001").await);
        assert_eq!(stock_balance(&holding).await, (0, 0, 1));
        assert!(linen_moves(&holding).await.is_empty());
        assert!(ledger_moves(&holding).await.is_empty());

        sqlx::query("DELETE FROM commerce_stock WHERE warehouse_id='wh-1' AND product_id='prod-1'")
            .execute(holding.raw())
            .await
            .unwrap();
        committed(
            &holding,
            "linen-chargefree002",
            &movement(PmsRecordsOperation::LinenIssue, 2, 2, ""),
            NOW + 1,
        )
        .await;
        assert_eq!(item_state(&holding).await, (5, 7, 2, 0, 3));
        assert_eq!(pool_state(&holding).await, (5, 9, 9));
        assert!(linen_moves(&holding).await.is_empty());
        assert!(ledger_moves(&holding).await.is_empty());
    })
    .await;
}

#[tokio::test]
async fn loss_after_excess_issue_never_deducts() {
    fixture::with_database_scoped(4, "linen672", |holding| async move {
        seed(&holding, 10, 2, 2, 5, 9, 9).await;
        seed_stock(&holding, 10_000, 5_000).await;
        committed(
            &holding,
            "linen-lossexcess01",
            &movement(PmsRecordsOperation::LinenIssue, 7, 1, ""),
            NOW,
        )
        .await;
        assert_eq!(item_state(&holding).await, (3, 9, 2, 0, 2));
        assert_eq!(pool_state(&holding).await, (3, 11, 9));
        assert_eq!(stock_balance(&holding).await, (8_000, 4_000, 2));

        let loss_key = CommandKey::new("linen-lossexcess02").unwrap();
        committed(
            &holding,
            loss_key.as_str(),
            &movement(PmsRecordsOperation::LinenLoss, 2, 2, "damaged"),
            NOW + 1,
        )
        .await;
        assert_eq!(item_state(&holding).await, (3, 7, 2, 2, 3));
        assert_no_stock(&outbox_payload(&holding, loss_key.as_str()).await);
        assert_eq!(pool_state(&holding).await, (3, 11, 9));
        assert_eq!(stock_totals(&holding).await, (1, -2000));
        assert_eq!(stock_balance(&holding).await, (8_000, 4_000, 2));
        assert_eq!(
            linen_moves(&holding).await,
            vec![(
                -2_000,
                -1_000,
                "linen.issue".to_owned(),
                "2026-11-04".to_owned()
            )]
        );
        assert_eq!(
            ledger_moves(&holding).await,
            vec![(-2_000, -1_000, "pms".to_owned(), "linen.issue".to_owned())]
        );
    })
    .await;
}

#[tokio::test]
async fn backfill_grandfathers_existing_linen_without_pool_row() {
    fixture::with_database_scoped(4, "linen672", |holding| async move {
        migrate_without(&holding, "1146_pms_linen_pools.sql").await;
        seed_property(&holding).await;
        seed_item(
            &holding,
            "item-1",
            &json!({
                "name": "Towel", "kind": "linen", "productId": "prod-1",
                "warehouseId": "wh-1", "price": 500,
                "clean": 10, "issued": 4, "laundry": 2, "lost": 1
            }),
        )
        .await;
        seed_item(
            &holding,
            "item-2",
            &json!({
                "name": "Cola", "kind": "minibar", "productId": "prod-2",
                "warehouseId": "wh-1", "price": 100,
                "clean": 3, "issued": 0, "laundry": 0, "lost": 0
            }),
        )
        .await;
        migrate(&holding).await;
        assert_eq!(pool_state(&holding).await, (0, 16, 16));
        let pools: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pms_linen_pools WHERE property_id='property-1'",
        )
        .fetch_one(holding.raw())
        .await
        .unwrap();
        assert_eq!(pools, 1);
        seed_stock(&holding, 10_000, 5_000).await;

        let result = committed(
            &holding,
            "linen-backfill001",
            &movement(PmsRecordsOperation::LinenIssue, 3, 1, ""),
            NOW,
        )
        .await;
        assert_eq!(result.version, 2);
        assert_eq!(item_state(&holding).await, (7, 7, 2, 1, 2));
        assert_eq!(pool_state(&holding).await, (0, 16, 16));
        assert_no_stock(&outbox_payload(&holding, "linen-backfill001").await);
        assert_eq!(stock_balance(&holding).await, (10_000, 5_000, 1));
        assert!(linen_moves(&holding).await.is_empty());
        assert!(ledger_moves(&holding).await.is_empty());
    })
    .await;
}

#[tokio::test]
async fn backfill_aborts_on_malformed_counters() {
    fixture::with_database_scoped(4, "linen672", |holding| async move {
        migrate_without(&holding, "1146_pms_linen_pools.sql").await;
        seed_property(&holding).await;
        seed_item(
            &holding,
            "item-1",
            &json!({
                "name": "Towel", "kind": "linen", "productId": "prod-1",
                "warehouseId": "wh-1", "price": 500,
                "clean": "bad", "issued": 4, "laundry": 2, "lost": 0
            }),
        )
        .await;
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let migrations = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        let applied = migrate_database(&holding, MigrationTrack::HoldingWrite, &migrations).await;
        assert!(applied.is_err(), "{applied:?}");
        let pools: Option<String> =
            sqlx::query_scalar("SELECT to_regclass('public.pms_linen_pools')::text")
                .fetch_one(holding.raw())
                .await
                .unwrap();
        assert_eq!(pools, None);
    })
    .await;
}

#[tokio::test]
async fn preexisting_stock_move_without_receipt_fails_closed_then_retries_once() {
    fixture::with_database_scoped(4, "linen672", |holding| async move {
        seed(&holding, 10, 2, 2, 5, 9, 9).await;
        seed_stock(&holding, 10_000, 5_000).await;
        let key = CommandKey::new("linen-premove-00001").unwrap();
        let move_id = movement_id(&key, "property-1", "item-1");
        let command = movement(PmsRecordsOperation::LinenIssue, 7, 1, "");
        seed_stock_move(&holding, &move_id, -1000, -200).await;
        let mut tx = serializable(&holding).await;
        lock_records_sources(&mut tx).await.unwrap();
        let error = execute(&mut tx, &actor(true), &key, &command, NOW)
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "PMS_STOCK_CONFLICT");
        tx.rollback().await.unwrap();
        assert_eq!(item_state(&holding).await, (10, 2, 2, 0, 1));
        assert_eq!(pool_state(&holding).await, (5, 9, 9));
        assert_eq!(property_version(&holding).await, 1);
        assert_eq!(snapshot(&holding, key.as_str()).await, (0, 0, 0, 0));
        assert_eq!(stock_balance(&holding).await, (10_000, 5_000, 1));
        assert_eq!(
            linen_moves(&holding).await,
            vec![(
                -1_000,
                -200,
                "linen.issue".to_owned(),
                "2026-11-04".to_owned()
            )]
        );
        assert_eq!(
            ledger_moves(&holding).await,
            vec![(-1_000, -200, "pms".to_owned(), "linen.issue".to_owned())]
        );

        sqlx::query("DELETE FROM pms_stock_moves WHERE id=$1")
            .bind(&move_id)
            .execute(holding.raw())
            .await
            .unwrap();
        seed_stock_move(&holding, &move_id, -2000, -1000).await;
        let mut tx = serializable(&holding).await;
        lock_records_sources(&mut tx).await.unwrap();
        let error = execute(&mut tx, &actor(true), &key, &command, NOW)
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "PMS_STOCK_CONFLICT");
        tx.rollback().await.unwrap();
        assert_eq!(item_state(&holding).await, (10, 2, 2, 0, 1));
        assert_eq!(pool_state(&holding).await, (5, 9, 9));
        assert_eq!(property_version(&holding).await, 1);
        assert_eq!(snapshot(&holding, key.as_str()).await, (0, 0, 0, 0));
        assert_eq!(stock_balance(&holding).await, (10_000, 5_000, 1));
        assert_eq!(
            linen_moves(&holding).await,
            vec![(
                -2_000,
                -1_000,
                "linen.issue".to_owned(),
                "2026-11-04".to_owned()
            )]
        );

        sqlx::query("DELETE FROM pms_stock_moves WHERE id=$1")
            .bind(&move_id)
            .execute(holding.raw())
            .await
            .unwrap();
        let result = committed(&holding, key.as_str(), &command, NOW).await;
        assert_eq!(result.id, move_id);
        assert_eq!(result.version, 2);
        assert_eq!(item_state(&holding).await, (3, 9, 2, 0, 2));
        assert_eq!(pool_state(&holding).await, (3, 11, 9));
        assert_eq!(snapshot(&holding, key.as_str()).await, (1, 1, 1, 1));
        assert_eq!(stock_balance(&holding).await, (8_000, 4_000, 2));
        assert_eq!(
            linen_moves(&holding).await,
            vec![(
                -2_000,
                -1_000,
                "linen.issue".to_owned(),
                "2026-11-04".to_owned()
            )]
        );
        assert_eq!(
            ledger_moves(&holding).await,
            vec![(-2_000, -1_000, "pms".to_owned(), "linen.issue".to_owned())]
        );
        assert_eq!(stock_totals(&holding).await, (1, -2000));
        assert_eq!(
            count(
                &holding,
                "SELECT count(*) FROM pms_stock_moves WHERE id=$1",
                &move_id
            )
            .await,
            1
        );

        let mut replay_tx = serializable(&holding).await;
        lock_records_sources(&mut replay_tx).await.unwrap();
        let replayed = execute(&mut replay_tx, &actor(true), &key, &command, NOW + 1)
            .await
            .unwrap();
        assert_eq!(replayed, result);
        replay_tx.commit().await.unwrap();
        assert_eq!(item_state(&holding).await, (3, 9, 2, 0, 2));
        assert_eq!(pool_state(&holding).await, (3, 11, 9));
        assert_eq!(stock_balance(&holding).await, (8_000, 4_000, 2));
        assert_eq!(snapshot(&holding, key.as_str()).await, (1, 1, 1, 1));
    })
    .await;
}

#[tokio::test]
async fn preexisting_stock_move_variants_without_receipt_write_nothing() {
    fixture::with_database_scoped(4, "linen672", |holding| async move {
        seed(&holding, 10, 2, 2, 5, 9, 9).await;
        seed_stock(&holding, 10_000, 5_000).await;
        let key = CommandKey::new("linen-premove-00002").unwrap();
        let move_id = movement_id(&key, "property-1", "item-1");
        let command = movement(PmsRecordsOperation::LinenIssue, 7, 1, "");

        seed_stock_move_full(&holding, &move_id, "wh-1", -2000, -200, "2026-11-04", "linen.issue").await;
        assert_orphan_move_fails_closed(&holding, &key, &command, (-2000, -200, "linen.issue", "2026-11-04")).await;
        clear_stock_move(&holding, &move_id).await;

        seed_stock_move_full(&holding, &move_id, "wh-1", -2000, -1000, "2026-11-03", "linen.issue").await;
        assert_orphan_move_fails_closed(&holding, &key, &command, (-2000, -1000, "linen.issue", "2026-11-03")).await;
        clear_stock_move(&holding, &move_id).await;

        seed_stock_move_full(&holding, &move_id, "wh-1", -2000, -1000, "2026-11-04", "supply.consume").await;
        assert_orphan_move_fails_closed(&holding, &key, &command, (-2000, -1000, "supply.consume", "2026-11-04")).await;
        clear_stock_move(&holding, &move_id).await;

        sqlx::query(
            "INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES($1,$2,$3,$4,$5)",
        )
        .bind("wh-foreign")
        .bind("other-company")
        .bind("north")
        .bind("WH-X")
        .bind("Foreign warehouse")
        .execute(holding.raw())
        .await
        .unwrap();
        seed_stock_move_full(&holding, &move_id, "wh-foreign", -2000, -1000, "2026-11-04", "linen.issue").await;
        assert_orphan_move_fails_closed(&holding, &key, &command, (-2000, -1000, "linen.issue", "2026-11-04")).await;
        clear_stock_move(&holding, &move_id).await;

        seed_stock_move_full(&holding, &move_id, "wh-1", -2000, -1000, "2026-11-04", "linen.issue").await;
        assert_orphan_move_fails_closed(&holding, &key, &command, (-2000, -1000, "linen.issue", "2026-11-04")).await;
        clear_stock_move(&holding, &move_id).await;

        sqlx::query("DELETE FROM commerce_stock WHERE warehouse_id='wh-1' AND product_id='prod-1'")
            .execute(holding.raw())
            .await
            .unwrap();
        seed_stock_move_full(&holding, &move_id, "wh-1", -2000, -1000, "2026-11-04", "linen.issue").await;
        let mut tx = serializable(&holding).await;
        lock_records_sources(&mut tx).await.unwrap();
        let error = execute(&mut tx, &actor(true), &key, &command, NOW)
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "PMS_STOCK_CONFLICT");
        tx.rollback().await.unwrap();
        assert_eq!(item_state(&holding).await, (10, 2, 2, 0, 1));
        assert_eq!(pool_state(&holding).await, (5, 9, 9));
        assert_eq!(property_version(&holding).await, 1);
        assert_eq!(snapshot(&holding, key.as_str()).await, (0, 0, 0, 0));
        let stock_rows: i64 =
            sqlx::query_scalar("SELECT count(*) FROM commerce_stock WHERE warehouse_id='wh-1' AND product_id='prod-1'")
                .fetch_one(holding.raw())
                .await
                .unwrap();
        assert_eq!(stock_rows, 0);
        assert_eq!(
            linen_moves(&holding).await,
            vec![(-2_000, -1_000, "linen.issue".to_owned(), "2026-11-04".to_owned())]
        );
        assert_eq!(
            ledger_moves(&holding).await,
            vec![(-2_000, -1_000, "pms".to_owned(), "linen.issue".to_owned())]
        );
        clear_stock_move(&holding, &move_id).await;
        sqlx::query(
            "INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor,version) VALUES('wh-1','prod-1',10000,5000,1)",
        )
        .execute(holding.raw())
        .await
        .unwrap();

        let result = committed(&holding, key.as_str(), &command, NOW).await;
        assert_eq!(result.id, move_id);
        assert_eq!(result.version, 2);
        assert_eq!(item_state(&holding).await, (3, 9, 2, 0, 2));
        assert_eq!(pool_state(&holding).await, (3, 11, 9));
        assert_eq!(snapshot(&holding, key.as_str()).await, (1, 1, 1, 1));
        assert_eq!(stock_balance(&holding).await, (8_000, 4_000, 2));
        assert_eq!(
            linen_moves(&holding).await,
            vec![(-2_000, -1_000, "linen.issue".to_owned(), "2026-11-04".to_owned())]
        );
        assert_eq!(
            ledger_moves(&holding).await,
            vec![(-2_000, -1_000, "pms".to_owned(), "linen.issue".to_owned())]
        );
        assert_eq!(stock_totals(&holding).await, (1, -2000));
        assert_eq!(
            count(
                &holding,
                "SELECT count(*) FROM pms_stock_moves WHERE id=$1",
                &move_id
            )
            .await,
            1
        );

        let mut replay_tx = serializable(&holding).await;
        lock_records_sources(&mut replay_tx).await.unwrap();
        let replayed = execute(&mut replay_tx, &actor(true), &key, &command, NOW + 1)
            .await
            .unwrap();
        assert_eq!(replayed, result);
        replay_tx.commit().await.unwrap();
        assert_eq!(item_state(&holding).await, (3, 9, 2, 0, 2));
        assert_eq!(pool_state(&holding).await, (3, 11, 9));
        assert_eq!(stock_balance(&holding).await, (8_000, 4_000, 2));
        assert_eq!(snapshot(&holding, key.as_str()).await, (1, 1, 1, 1));
    })
    .await;
}
