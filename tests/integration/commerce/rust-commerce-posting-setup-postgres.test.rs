#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_commerce_server::public::posting_setup::{
    current_mapping, initialize_posting_setup, posting_setup_view,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::FailureKind;
use serde_json::{Value, json};
use sqlx::{Connection, Row};

async fn setup(pool: &DatabasePool) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO finance_charts(id,company_id,name,base_currency,accounting_basis,status,version,created_by,created_at,updated_at) VALUES \
         ('chart-1','company','Main chart','THB','IFRS','active',1,'maker',1,1);\
         INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,parent_id,currency,is_control,status,version,created_at,updated_at) VALUES \
         ('acct-receivable','chart-1','company','1100','Receivable','asset',NULL,'THB',0,'active',1,1,1),\
         ('acct-cash','chart-1','company','1110','Cash','asset',NULL,'THB',0,'active',1,1,1),\
         ('acct-inventory','chart-1','company','1200','Inventory','asset',NULL,'THB',0,'active',1,1,1),\
         ('acct-clearing','chart-1','company','1210','Clearing','asset',NULL,'THB',0,'active',1,1,1),\
         ('acct-input-tax','chart-1','company','1220','Input tax','asset',NULL,'THB',0,'active',1,1,1),\
         ('acct-payable','chart-1','company','2100','Payable','liability',NULL,'THB',0,'active',1,1,1),\
         ('acct-output-tax','chart-1','company','2110','Output tax','liability',NULL,'THB',0,'active',1,1,1),\
         ('acct-revenue','chart-1','company','4100','Revenue','revenue',NULL,'THB',0,'active',1,1,1),\
         ('acct-cogs','chart-1','company','5100','Cost of goods','expense',NULL,'THB',0,'active',1,1,1);\
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,payment_terms_days,credit_limit_minor,status,version,created_at,updated_at) VALUES \
         ('party-hist','histco','supplier','H1','History supplier','THB',30,0,'active',1,1,1);\
         INSERT INTO commerce_orders\
         (id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,\
         order_date,due_date,note,state,subtotal_minor,tax_minor,version,created_by,created_at,updated_at) VALUES \
         ('order-hist','histco',NULL,NULL,'purchase','PO-H','party-hist',NULL,'THB',\
          '2026-11-01','2026-11-08','','confirmed',10000,700,1,'creator',100,100);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn raw() -> Value {
    json!({
        "expectedVersion": 0,
        "contextKey": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "chartId": "chart-1",
        "currency": "THB",
        "receivableAccountId": "acct-receivable",
        "payableAccountId": "acct-payable",
        "revenueAccountId": "acct-revenue",
        "inventoryAccountId": "acct-inventory",
        "clearingAccountId": "acct-clearing",
        "cogsAccountId": "acct-cogs",
        "inputTaxAccountId": "acct-input-tax",
        "outputTaxAccountId": "acct-output-tax",
        "cashAccountId": "acct-cash",
        "reason": "Initial company setup"
    })
}

async fn counts(c: &mut sqlx::Transaction<'_, sqlx::Postgres>, company: &str) -> (i64, i64) {
    let settings: i64 = sqlx::query_scalar("SELECT count(*) FROM commerce_settings WHERE company_id=$1")
        .bind(company)
        .fetch_one(&mut **c)
        .await
        .unwrap();
    let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE record_id=$1 AND operation='commerce.posting-setup.initialize'")
        .bind(company)
        .fetch_one(&mut **c)
        .await
        .unwrap();
    (settings, receipts)
}

fn business(error: &PgTransactionError<erpx_platform_shared_server::public::BusinessError>) -> (String, FailureKind) {
    match error {
        PgTransactionError::Business(e) => (e.code.to_owned(), e.kind.clone()),
        other => panic!("unexpected error: {other:?}"),
    }
}

#[tokio::test]
async fn posting_setup_create_read_replay_conflict_and_denied_actor() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping posting setup: ERPX_TEST_ADMIN_URL absent");
        return;
    }
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let mut conn = pool.raw().acquire().await.unwrap();
        let mut tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();

        let view = posting_setup_view(&mut tx, "company").await.unwrap();
        assert_eq!(view, json!({"companyId": "company", "configured": false, "version": 0, "configuration": null}));
        assert_eq!(current_mapping(&mut tx, "company").await.unwrap(), None);
        assert_eq!(counts(&mut tx, "company").await, (0, 0));

        let mut bad_version = raw();
        bad_version["expectedVersion"] = json!(1);
        let error = initialize_posting_setup(&mut tx, "company", "maker", &bad_version, "posting-invalid-1", 100, "").await.unwrap_err();
        assert_eq!(business(&error).0, "COMMERCE_POSTING_SETUP_INVALID");
        assert_eq!(counts(&mut tx, "company").await, (0, 0));

        let error = initialize_posting_setup(&mut tx, "company", "maker", &raw(), "posting-context-1", 101, "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb").await.unwrap_err();
        let (code, kind) = business(&error);
        assert_eq!(code, "COMMERCE_POSTING_CONTEXT_CHANGED");
        assert_eq!(kind, FailureKind::Conflict);
        assert_eq!(counts(&mut tx, "company").await, (0, 0));

        let error = initialize_posting_setup(&mut tx, "histco", "maker", &raw(), "posting-history-1", 102, "").await.unwrap_err();
        let (code, kind) = business(&error);
        assert_eq!(code, "COMMERCE_POSTING_HISTORY_REQUIRES_REVIEW");
        assert_eq!(kind, FailureKind::Conflict);
        assert_eq!(counts(&mut tx, "histco").await, (0, 0));

        let created = initialize_posting_setup(&mut tx, "company", "maker", &raw(), "posting-round-trip-1", 103, "").await.unwrap();
        assert_eq!(created, json!({"id": "company", "status": "configured", "version": 1}));
        assert_eq!(counts(&mut tx, "company").await, (1, 1));

        let row = sqlx::query("SELECT chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id FROM commerce_settings WHERE company_id='company'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(row.get::<String, _>("chart_id"), "chart-1");
        assert_eq!(row.get::<String, _>("currency"), "THB");
        assert_eq!(row.get::<String, _>("receivable_account_id"), "acct-receivable");
        assert_eq!(row.get::<String, _>("payable_account_id"), "acct-payable");
        assert_eq!(row.get::<String, _>("revenue_account_id"), "acct-revenue");
        assert_eq!(row.get::<String, _>("inventory_account_id"), "acct-inventory");
        assert_eq!(row.get::<String, _>("clearing_account_id"), "acct-clearing");
        assert_eq!(row.get::<String, _>("cogs_account_id"), "acct-cogs");
        assert_eq!(row.get::<String, _>("input_tax_account_id"), "acct-input-tax");
        assert_eq!(row.get::<String, _>("output_tax_account_id"), "acct-output-tax");
        assert_eq!(row.get::<String, _>("cash_account_id"), "acct-cash");

        let receipt_row = sqlx::query("SELECT operation,actor_id,record_id,created_at,length(request_hash) AS hash_len,authority_json,result_json FROM command_receipts WHERE command_id='posting-round-trip-1'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(receipt_row.get::<String, _>("operation"), "commerce.posting-setup.initialize");
        assert_eq!(receipt_row.get::<String, _>("actor_id"), "maker");
        assert_eq!(receipt_row.get::<String, _>("record_id"), "company");
        assert_eq!(receipt_row.get::<i64, _>("created_at"), 103);
        assert_eq!(receipt_row.get::<i32, _>("hash_len"), 64);
        let authority: Value = serde_json::from_str(&receipt_row.get::<String, _>("authority_json")).unwrap();
        assert_eq!(authority, json!({"companyId": "company"}));
        let stored_result: Value = serde_json::from_str(&receipt_row.get::<String, _>("result_json")).unwrap();
        assert_eq!(stored_result, json!({"id": "company", "status": "configured", "version": 1}));

        let expected_config = json!({
            "chartId": "chart-1",
            "currency": "THB",
            "receivableAccountId": "acct-receivable",
            "payableAccountId": "acct-payable",
            "revenueAccountId": "acct-revenue",
            "inventoryAccountId": "acct-inventory",
            "clearingAccountId": "acct-clearing",
            "cogsAccountId": "acct-cogs",
            "inputTaxAccountId": "acct-input-tax",
            "outputTaxAccountId": "acct-output-tax",
            "cashAccountId": "acct-cash"
        });
        assert_eq!(current_mapping(&mut tx, "company").await.unwrap(), Some(expected_config.clone()));
        let view = posting_setup_view(&mut tx, "company").await.unwrap();
        assert_eq!(view, json!({"companyId": "company", "configured": true, "version": 1, "configuration": expected_config.clone()}));

        let replay = initialize_posting_setup(&mut tx, "company", "maker", &raw(), "posting-round-trip-1", 104, "").await.unwrap();
        assert_eq!(replay, created);
        assert_eq!(counts(&mut tx, "company").await, (1, 1));

        let mut changed = raw();
        changed["cashAccountId"] = json!("acct-cash-other");
        let error = initialize_posting_setup(&mut tx, "company", "maker", &changed, "posting-round-trip-1", 105, "").await.unwrap_err();
        let (code, kind) = business(&error);
        assert_eq!(code, "COMMERCE_POSTING_SOURCE_CHANGED");
        assert_eq!(kind, FailureKind::Conflict);
        assert_eq!(counts(&mut tx, "company").await, (1, 1));

        let error = initialize_posting_setup(&mut tx, "company", "maker", &raw(), "posting-round-trip-2", 106, "").await.unwrap_err();
        let (code, kind) = business(&error);
        assert_eq!(code, "COMMERCE_POSTING_ALREADY_CONFIGURED");
        assert_eq!(kind, FailureKind::Conflict);
        assert_eq!(counts(&mut tx, "company").await, (1, 1));

        let error = initialize_posting_setup(&mut tx, "company", "other-actor", &raw(), "posting-round-trip-1", 107, "").await.unwrap_err();
        let (code, kind) = business(&error);
        assert_eq!(code, "COMMERCE_POSTING_ALREADY_CONFIGURED");
        assert_eq!(kind, FailureKind::Conflict);
        assert_eq!(counts(&mut tx, "company").await, (1, 1));
        assert_eq!(current_mapping(&mut tx, "company").await.unwrap(), Some(expected_config));

        tx.commit().await.unwrap();
    })
    .await;
}
