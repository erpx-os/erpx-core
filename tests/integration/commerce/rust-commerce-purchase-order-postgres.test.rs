#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_commerce_server::public::order::{
    CommerceOrderActor, OrderKind, PgCommerceOrders, SalesOrderDocument, SaveOrderCommand,
    SaveOrderInput, SaveOrderLineInput, SaveOrderReceipt, order_detail, save_order,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CommandKey, CompanyId, HoldingId, RecordId, TimestampMillis,
    UserId,
};
use sqlx::Connection;

const NOW: i64 = 1_800_000_000_000;
const KEY: &str = "supply:purchase:save:1";

fn actor(
    user: &str,
    role: &str,
    assignment: &str,
    permissions: &[&str],
) -> CommerceOrderActor {
    CommerceOrderActor {
        user_id: UserId::new(user).unwrap(),
        person_user_ids: vec![],
        holding_id: HoldingId::new("h001").unwrap(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: Some(RecordId::new("branch").unwrap()),
        department_id: None,
        assignment_id: AssignmentId::new(assignment).unwrap(),
        role: Some(role.into()),
        authority_revision: Some(7),
        assignment_version: Some(3),
        permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
        modules: vec!["sales".into()],
        expires_at: NOW + 60_000,
    }
}

fn creator() -> CommerceOrderActor {
    actor(
        "creator",
        "sales_operator",
        "assignment-creator",
        &["commerce.read", "commerce.sales"],
    )
}

fn buyer() -> CommerceOrderActor {
    actor(
        "buyer",
        "purchasing_operator",
        "assignment-buyer",
        &["commerce.read", "commerce.purchase"],
    )
}

fn purchase(note: &str) -> SaveOrderCommand {
    SaveOrderCommand {
        key: CommandKey::new(KEY).unwrap(),
        order_id: None,
        input: SaveOrderInput {
            kind: OrderKind::Purchase,
            party_id: "supplier-1".into(),
            warehouse_id: Some("warehouse-1".into()),
            order_date: "2026-11-01".into(),
            due_date: "2026-11-08".into(),
            note: note.into(),
            price_list_id: None,
            discount_reason: None,
            lines: vec![SaveOrderLineInput {
                product_id: "product-stock".into(),
                quantity: "2".into(),
                price: "5000".into(),
                tax_bps: 700,
            }],
            expected_version: None,
            request_id: None,
            request_version: None,
            rfq_id: None,
            rfq_version: None,
        },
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
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
         ('company','company','company','Company',NULL,'company',NULL,'active',1),\
         ('branch','branch','branch','Branch','company','company','branch','active',1);\
         INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy,version) VALUES \
         ('company','creator','local:creator','active','local',1),\
         ('company','buyer','local:buyer','active','local',1);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,scope_kind,scope_node_id,source) VALUES \
         ('assignment-creator','creator','sales_operator','[]','company','branch',0,9000000000000,NULL,'branch','branch','manual'),\
         ('assignment-buyer','buyer','purchasing_operator','[]','company','branch',0,9000000000000,NULL,'branch','branch','manual');\
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,payment_terms_days,credit_limit_minor,status,version,created_at,updated_at) VALUES \
         ('supplier-1','company','supplier','S1','Supplier','THB',30,0,'active',1,1,1),\
         ('party-1','company','customer','C1','Customer','THB',30,0,'active',1,1,1);\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES \
         ('warehouse-1','company','branch','WH1','Main warehouse','active',1);\
         INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version,tracking_mode,item_type) VALUES \
         ('product-stock','company','STK-1','Stock item','each',10000,700,'active',1,'none','stock');\
         INSERT INTO finance_charts(id,company_id,name,base_currency,status,created_by,created_at,updated_at) \
         VALUES('chart-1','company','Company chart','THB','active','creator',0,0);\
         INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,status,created_at,updated_at) VALUES \
         ('coa-1','chart-1','company','1000','Receivable','asset','THB','active',0,0),\
         ('coa-2','chart-1','company','2000','Payable','liability','THB','active',0,0),\
         ('coa-3','chart-1','company','4000','Revenue','revenue','THB','active',0,0),\
         ('coa-4','chart-1','company','1200','Inventory','asset','THB','active',0,0),\
         ('coa-5','chart-1','company','2100','Clearing','liability','THB','active',0,0),\
         ('coa-6','chart-1','company','5000','Cost of sales','expense','THB','active',0,0),\
         ('coa-7','chart-1','company','1300','Input tax','asset','THB','active',0,0),\
         ('coa-8','chart-1','company','2200','Output tax','liability','THB','active',0,0),\
         ('coa-9','chart-1','company','1000-C','Cash','asset','THB','active',0,0);\
         INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,\
         revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,\
         output_tax_account_id,cash_account_id) VALUES('company','chart-1','THB','coa-1','coa-2','coa-3',\
         'coa-4','coa-5','coa-6','coa-7','coa-8','coa-9');\
         INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) \
         VALUES('rate-thb','company','THB','2026-01-01',35,'fixture',0,'Purchase order test');",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn run_save(
    pool: &DatabasePool,
    actor: CommerceOrderActor,
    command: SaveOrderCommand,
) -> Result<SaveOrderReceipt, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let command = command.clone();
            Box::pin(async move {
                let mut repository = PgCommerceOrders::new(connection);
                save_order(&actor, &command, &mut repository, TimestampMillis::new(NOW)).await
            })
        })
        .await
}

async fn run_save_error(
    pool: &DatabasePool,
    actor: CommerceOrderActor,
    command: SaveOrderCommand,
) -> BusinessError {
    run_save(pool, actor, command)
        .await
        .map_err(business)
        .unwrap_err()
}

async fn run_detail(
    pool: &DatabasePool,
    actor: CommerceOrderActor,
    id: &str,
) -> Result<SalesOrderDocument, PgTransactionError<BusinessError>> {
    let id = id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let id = id.clone();
            Box::pin(async move {
                let mut repository = PgCommerceOrders::new(connection);
                order_detail(&actor, &id, &mut repository, TimestampMillis::new(NOW)).await
            })
        })
        .await
}

async fn counts(pool: &DatabasePool, id: &str) -> (i64, i64, i64, i64) {
    let mut connection = pool.raw().acquire().await.unwrap();
    sqlx::query_as(
        "SELECT \
         (SELECT count(*) FROM commerce_orders WHERE id=$1 AND company_id='company' AND kind='purchase'),\
         (SELECT count(*) FROM commerce_order_lines WHERE order_id=$1),\
         (SELECT count(*) FROM command_receipts WHERE command_id=$2),\
         (SELECT count(*) FROM commerce_orders WHERE company_id='company')",
    )
    .bind(id)
    .bind(KEY)
    .fetch_one(&mut *connection)
    .await
    .unwrap()
}

#[tokio::test]
async fn purchase_order_create_read_replay_conflict_and_denied_role() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let want_id = format!("order-{KEY}");

        assert_eq!(
            run_save_error(&pool, creator(), purchase("Supplier order")).await.code,
            "COMMERCE_PERMISSION_REQUIRED"
        );
        assert_eq!(counts(&pool, &want_id).await, (0, 0, 0, 0));

        let receipt = run_save(&pool, buyer(), purchase("Supplier order"))
            .await
            .unwrap();
        assert_eq!(receipt.id, want_id);
        assert_eq!(receipt.version, 1);
        assert_eq!(counts(&pool, &want_id).await, (1, 1, 1, 1));

        let mut connection = pool.raw().acquire().await.unwrap();
        let row: (String, String, String, String, String, String, i64) = sqlx::query_as(
            "SELECT kind,number,party_id,branch_id,warehouse_id,state,version \
             FROM commerce_orders WHERE id=$1",
        )
        .bind(&want_id)
        .fetch_one(&mut *connection)
        .await
        .unwrap();
        assert_eq!(row.0, "purchase");
        assert!(row.1.starts_with("PO-"), "{}", row.1);
        assert_eq!(row.2, "supplier-1");
        assert_eq!(row.3, "branch");
        assert_eq!(row.4, "warehouse-1");
        assert_eq!(row.5, "draft");
        assert_eq!(row.6, 1);
        let line: (String, i64, i64, i64) = sqlx::query_as(
            "SELECT product_id,quantity_milli,price_minor,tax_bps \
             FROM commerce_order_lines WHERE order_id=$1",
        )
        .bind(&want_id)
        .fetch_one(&mut *connection)
        .await
        .unwrap();
        assert_eq!(line, ("product-stock".into(), 2_000, 500_000, 700));
        drop(connection);

        let detail = run_detail(&pool, buyer(), &want_id).await.unwrap();
        assert_eq!(detail.order.id, want_id);
        assert_eq!(detail.order.kind, "purchase");
        assert!(detail.order.number.starts_with("PO-"));
        assert_eq!(detail.order.party_id, "supplier-1");
        assert_eq!(detail.order.warehouse_id.as_deref(), Some("warehouse-1"));
        assert_eq!(detail.order.version, 1);
        assert_eq!(detail.lines.len(), 1);
        assert_eq!(detail.lines[0].product_id, "product-stock");
        assert_eq!(detail.lines[0].quantity_milli, 2_000);
        assert_eq!(detail.lines[0].price_minor, 500_000);
        assert_eq!(detail.lines[0].tax_bps, 700);

        let replay = run_save(&pool, buyer(), purchase("Supplier order"))
            .await
            .unwrap();
        assert_eq!(replay, receipt);
        assert_eq!(counts(&pool, &want_id).await, (1, 1, 1, 1));

        assert_eq!(
            run_save_error(&pool, creator(), purchase("Supplier order"))
                .await
                .code,
            "COMMERCE_PERMISSION_REQUIRED"
        );
        assert_eq!(counts(&pool, &want_id).await, (1, 1, 1, 1));

        assert_eq!(
            run_save_error(&pool, buyer(), purchase("Changed supplier order"))
                .await
                .code,
            "IDEMPOTENCY_CONFLICT"
        );
        assert_eq!(counts(&pool, &want_id).await, (1, 1, 1, 1));

        let detail = run_detail(&pool, buyer(), &want_id).await.unwrap();
        assert_eq!(detail.order.id, want_id);
        assert_eq!(detail.order.note, "Supplier order");
        assert_eq!(detail.order.version, 1);
    })
    .await;
}
