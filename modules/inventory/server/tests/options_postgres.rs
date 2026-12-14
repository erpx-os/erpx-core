//! Real-Postgres proof for the owner-local options backends wired by
//! [`LocalTransferOptionsBackend::new`] and
//! [`LocalLandedOptionsBackend::new`] (W168 was compile-verified only).
//!
//! Each case runs on a leased `erpx_dev_rust_*` Holding database
//! migrated with the HoldingWrite track and seeded with company /
//! branch / warehouse / stock / lot / purchase-receipt / landed-cost
//! rows plus current built-in-role assignments, so the enforced
//! scope-allowed and purchase gates execute against real IAM rows.
//! Actor denial (unbound actor port, missing permission) and purchase
//! denial (empty access map) must fail closed before any payload.

#[path = "../../../../tests/support/rust-postgres.rs"]
mod fixture;

use erpx_inventory_server::public::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryPurchaseAccessPort, InventoryPurchasedAccess,
};
use erpx_inventory_server::public::native_landed_options::{
    InventoryLandedOptionsHttpBackend, LandedForOrderHttpRequest, LandedOptionsActor,
    LandedOptionsActorFuture, LandedOptionsActorPort, LandedOptionsHttpRequest,
    LocalLandedOptionsBackend, UnavailableLandedOptionsActorPort,
};
use erpx_inventory_server::public::native_transfer_options::{
    InventoryTransferOptionsHttpBackend, LocalTransferOptionsBackend, TransferOptionsActor,
    TransferOptionsActorFuture, TransferOptionsActorPort, TransferOptionsHttpRequest,
    UnavailableTransferOptionsActorPort,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgWorkFuture, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind, TimestampMillis};
use sqlx::{AssertSqlSafe, PgConnection};
use std::collections::BTreeMap;
use std::sync::Arc;

const HOST: &str = "acme.example.test";
const FAR_FUTURE: i64 = 9_007_199_254_740_991;

struct FixedClock(i64);

impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(self.0)
    }
}

struct TransferActors(TransferOptionsActor);

impl TransferOptionsActorPort for TransferActors {
    fn actor<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _host: &'a str,
        _holding_slug: &'a str,
    ) -> TransferOptionsActorFuture<'a> {
        let actor = self.0.clone();
        Box::pin(async move { Ok(actor) })
    }
}

struct LandedActors(LandedOptionsActor);

impl LandedOptionsActorPort for LandedActors {
    fn actor<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _host: &'a str,
        _holding_slug: &'a str,
    ) -> LandedOptionsActorFuture<'a> {
        let actor = self.0.clone();
        Box::pin(async move { Ok(actor) })
    }
}

/// Purchase facts double: grants history on every requested
/// capability, or denies all of them when `granted` is false.
struct PurchaseFacts {
    granted: bool,
}

impl InventoryPurchaseAccessPort for PurchaseFacts {
    fn purchased_accesses<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company: &'a str,
        capabilities: &'a [&'a str],
        _mode: InventoryEnforcementMode,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, BTreeMap<String, InventoryPurchasedAccess>, BusinessError> {
        let granted = self.granted;
        Box::pin(async move {
            if !granted {
                return Ok(BTreeMap::new());
            }
            Ok(capabilities
                .iter()
                .map(|capability| {
                    (
                        (*capability).to_owned(),
                        InventoryPurchasedAccess {
                            new_work: true,
                            settle_existing: true,
                            history: true,
                        },
                    )
                })
                .collect())
        })
    }
}

fn transfer_actor() -> TransferOptionsActor {
    TransferOptionsActor {
        user_id: "warehouse-user".into(),
        assignment_id: "assignment-transfer".into(),
        role: "warehouse_manager".into(),
        company_id: "company-1".into(),
        branch_id: Some("branch-1".into()),
        department_id: None,
        has_inventory_prepare: true,
        has_inventory_read: true,
    }
}

fn landed_actor() -> LandedOptionsActor {
    LandedOptionsActor {
        user_id: "finance-user".into(),
        assignment_id: "assignment-landed".into(),
        role: "finance_preparer".into(),
        company_id: "company-1".into(),
        branch_id: Some("branch-1".into()),
        department_id: None,
        has_finance_write: true,
        has_finance_read: true,
    }
}

fn transfer_backend(
    pool: DatabasePool,
    actors: Arc<dyn TransferOptionsActorPort>,
    granted: bool,
) -> LocalTransferOptionsBackend {
    LocalTransferOptionsBackend::new(
        pool,
        actors,
        Arc::new(PurchaseFacts { granted }),
        InventoryEnforcementMode::Enforced,
        Arc::new(FixedClock(10)),
    )
}

fn landed_backend(
    pool: DatabasePool,
    actors: Arc<dyn LandedOptionsActorPort>,
    granted: bool,
) -> LocalLandedOptionsBackend {
    LocalLandedOptionsBackend::new(
        pool,
        actors,
        Arc::new(PurchaseFacts { granted }),
        InventoryEnforcementMode::Enforced,
        Arc::new(FixedClock(10)),
    )
}

async fn setup(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let migrations = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
    let mut c = pool.raw().begin().await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id)VALUES('company-1','company','company-1','Company','company-1');\
         INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id)VALUES\
           ('branch-1','branch','branch-1','Branch','company-1','company-1','branch-1'),\
           ('branch-2','branch','branch-2','Second branch','company-1','company-1','branch-2');\
         INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at)VALUES('chart-1','company-1','Primary','THB','maker',0,0);\
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at)VALUES('period-1','company-1','2026','2026-01-01','2026-12-31',0);\
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at)VALUES('party-1','company-1','supplier','SUP-1','Supplier','THB',0,0);\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status)VALUES\
           ('warehouse-1','company-1','branch-1','W1','Main warehouse','active'),\
           ('warehouse-2','company-1','branch-2','W2','Second warehouse','active');\
         INSERT INTO commerce_products(id,company_id,sku,name,price_minor,status)VALUES\
           ('product-1','company-1','SKU-1','Tracked product',2500,'active'),\
           ('product-2','company-1','SKU-2','Other branch product',1000,'active');\
         INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor)VALUES\
           ('warehouse-1','product-1',5000,5000),\
           ('warehouse-2','product-2',7000,7000);\
         INSERT INTO inventory_lots(id,company_id,product_id,tracking_mode,lot_code,expiry_date,created_by,created_at)VALUES\
           ('lot-1','company-1','product-1','lot','L-1','2027-01-01','maker',0);\
         INSERT INTO inventory_lot_balances(lot_id,warehouse_id,quantity_milli,value_minor)VALUES\
           ('lot-1','warehouse-1',2000,2000);\
         INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,created_at,updated_at,status)VALUES\
           ('acct-inventory','company-1','chart-1','100','Inventory','asset','THB',0,0,'active'),\
           ('acct-expense','company-1','chart-1','5400','Freight','expense','THB',0,0,'active'),\
           ('acct-liability','company-1','chart-1','2100','Freight payable','liability','THB',0,0,'active');\
         INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id)VALUES('company-1','chart-1','THB','acct-inventory','acct-inventory','acct-inventory','acct-inventory','acct-inventory','acct-inventory','acct-inventory','acct-inventory','acct-inventory');\
         INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,status,created_by,created_at,updated_at)VALUES('journal-1','company-1','chart-1','period-1','JN-1','2026-01-01','THB','posted','maker',0,0);\
         INSERT INTO commerce_orders(id,company_id,branch_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,created_by,created_at,updated_at)VALUES('order-1','company-1','branch-1','purchase','PO-1','party-1','warehouse-1','THB','2026-01-01','2026-01-10',5000,0,'maker',0,0);\
         INSERT INTO commerce_order_lines(id,order_id,product_id,description,quantity_milli,price_minor,tax_bps,subtotal_minor,tax_minor,ordinal,item_type)VALUES('oline-1','order-1','product-1','Purchased product',5000,1,0,5000,0,1,'stock');\
         INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at,journal_id)VALUES('fulfillment-1','order-1','F-1','2026-01-01','maker',100,'journal-1');\
         INSERT INTO commerce_fulfillment_lines(id,fulfillment_id,order_line_id,quantity_milli,value_minor,subtotal_minor,tax_minor)VALUES('fline-1','fulfillment-1','oline-1',5000,5000,5000,0);\
         INSERT INTO inventory_landed_costs(id,company_id,branch_id,fulfillment_id,number,cost_date,description,allocation_method,amount_minor,currency,credit_account_id,created_by,created_at,updated_at)VALUES('cost-1','company-1','branch-1','fulfillment-1','LC-1','2026-01-02','Freight','quantity',100,'THB','acct-expense','maker',0,0);",
    )
    .execute(&mut *c)
    .await
    .unwrap();
    // The only interpolation is the FAR_FUTURE integer constant above.
    sqlx::raw_sql(AssertSqlSafe(format!(
        "INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,source,scope_kind)VALUES\
         ('assignment-transfer','warehouse-user','warehouse_manager','[]','company-1','branch-1',0,{FAR_FUTURE},'manual','holding'),\
         ('assignment-landed','finance-user','finance_preparer','[]','company-1','branch-1',0,{FAR_FUTURE},'manual','holding');"
    )))
    .execute(&mut *c)
    .await
    .unwrap();
    c.commit().await.unwrap();
}

#[tokio::test]
async fn transfer_options_new_reads_seeded_holding_pg() {
    fixture::with_database(4, |pool| async move {
        setup(&pool).await;
        let backend = transfer_backend(
            pool.clone(),
            Arc::new(TransferActors(transfer_actor())),
            true,
        );
        let headers = HeaderMap::new();
        let data = backend
            .options(&TransferOptionsHttpRequest {
                host: HOST,
                holding_slug: "acme",
                headers: &headers,
            })
            .await
            .expect("enforced transfer options must succeed on seeded rows");
        let warehouse_ids: Vec<&str> = data
            .warehouses
            .iter()
            .filter_map(|row| row["id"].as_str())
            .collect();
        assert_eq!(warehouse_ids, ["warehouse-1", "warehouse-2"]);
        let source_ids: Vec<&str> = data
            .sources
            .iter()
            .filter_map(|row| row["id"].as_str())
            .collect();
        assert_eq!(
            source_ids,
            ["warehouse-1"],
            "branch-1 actor sees own branch"
        );
        assert_eq!(data.stock.len(), 1);
        assert_eq!(data.stock[0]["sku"], "SKU-1");
        assert_eq!(data.stock[0]["available_milli"], 5000);
        assert_eq!(data.lots.len(), 1);
        assert_eq!(data.lots[0]["id"], "lot-1");
        assert_eq!(data.lots[0]["lot_code"], "L-1");
        assert_eq!(data.lots[0]["quantity_milli"], 2000);
    })
    .await;
}

#[tokio::test]
async fn transfer_options_new_actor_and_purchase_deny_fail_closed() {
    fixture::with_database(4, |pool| async move {
        setup(&pool).await;
        let headers = HeaderMap::new();
        let request = TransferOptionsHttpRequest {
            host: HOST,
            holding_slug: "acme",
            headers: &headers,
        };

        let unbound = transfer_backend(
            pool.clone(),
            Arc::new(UnavailableTransferOptionsActorPort),
            true,
        );
        let error = unbound
            .options(&request)
            .await
            .expect_err("unbound actor port must fail closed");
        assert_eq!(error.code, "INVENTORY_TRANSFER_OPTIONS_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);

        let mut denied_actor = transfer_actor();
        denied_actor.has_inventory_prepare = false;
        let denied = transfer_backend(pool.clone(), Arc::new(TransferActors(denied_actor)), true);
        let error = denied
            .options(&request)
            .await
            .expect_err("missing inventory.prepare must fail closed");
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);

        let unpaid = transfer_backend(
            pool.clone(),
            Arc::new(TransferActors(transfer_actor())),
            false,
        );
        let error = unpaid
            .options(&request)
            .await
            .expect_err("missing purchase history must fail closed");
        assert_eq!(error.code, "PACKAGE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    })
    .await;
}

#[tokio::test]
async fn landed_options_new_reads_seeded_holding_pg() {
    fixture::with_database(4, |pool| async move {
        setup(&pool).await;
        let backend = landed_backend(pool.clone(), Arc::new(LandedActors(landed_actor())), true);
        let headers = HeaderMap::new();

        let options = backend
            .options(&LandedOptionsHttpRequest {
                host: HOST,
                holding_slug: "acme",
                headers: &headers,
                fulfillment_id: "fulfillment-1",
            })
            .await
            .expect("enforced landed options must succeed on seeded rows");
        assert_eq!(options.fulfillment["id"], "fulfillment-1");
        assert_eq!(options.fulfillment["number"], "F-1");
        assert_eq!(options.fulfillment["order_number"], "PO-1");
        assert_eq!(options.fulfillment["branch_id"], "branch-1");
        assert_eq!(options.fulfillment["warehouse_id"], "warehouse-1");
        assert_eq!(options.fulfillment["currency"], "THB");
        assert_eq!(options.fulfillment["chart_id"], "chart-1");
        let account_ids: Vec<&str> = options
            .accounts
            .iter()
            .filter_map(|row| row["id"].as_str())
            .collect();
        assert_eq!(account_ids, ["acct-expense", "acct-liability"]);
        assert_eq!(options.blocker, None, "no moved stock in the seeded ledger");

        let rows = backend
            .for_order(&LandedForOrderHttpRequest {
                host: HOST,
                holding_slug: "acme",
                headers: &headers,
                order_id: "order-1",
            })
            .await
            .expect("enforced for-order must succeed on seeded rows");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], "cost-1");
        assert_eq!(rows[0]["fulfillment_id"], "fulfillment-1");
    })
    .await;
}

#[tokio::test]
async fn landed_options_new_actor_and_purchase_deny_fail_closed() {
    fixture::with_database(4, |pool| async move {
        setup(&pool).await;
        let headers = HeaderMap::new();
        let options_request = LandedOptionsHttpRequest {
            host: HOST,
            holding_slug: "acme",
            headers: &headers,
            fulfillment_id: "fulfillment-1",
        };
        let for_order_request = LandedForOrderHttpRequest {
            host: HOST,
            holding_slug: "acme",
            headers: &headers,
            order_id: "order-1",
        };

        let unbound = landed_backend(
            pool.clone(),
            Arc::new(UnavailableLandedOptionsActorPort),
            true,
        );
        let error = unbound
            .options(&options_request)
            .await
            .expect_err("unbound actor port must fail closed");
        assert_eq!(error.code, "INVENTORY_LANDED_OPTIONS_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        let error = unbound
            .for_order(&for_order_request)
            .await
            .expect_err("unbound actor port must fail closed");
        assert_eq!(error.code, "INVENTORY_LANDED_OPTIONS_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);

        let mut denied_actor = landed_actor();
        denied_actor.has_finance_write = false;
        let denied = landed_backend(pool.clone(), Arc::new(LandedActors(denied_actor)), true);
        let error = denied
            .options(&options_request)
            .await
            .expect_err("missing finance.write must fail closed");
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);

        let unpaid = landed_backend(pool.clone(), Arc::new(LandedActors(landed_actor())), false);
        let error = unpaid
            .options(&options_request)
            .await
            .expect_err("missing purchase history must fail closed");
        assert_eq!(error.code, "PACKAGE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        let error = unpaid
            .for_order(&for_order_request)
            .await
            .expect_err("missing purchase history must fail closed");
        assert_eq!(error.code, "PACKAGE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    })
    .await;
}
