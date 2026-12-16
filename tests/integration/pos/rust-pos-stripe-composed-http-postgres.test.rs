//! Native Stripe composition with real Account/IAM, POS and Finance. Only the
//! external Stripe API is an explicit recording fixture; no provider writes.
#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use erpx_platform_composition::field_service_reservation_read_http::FieldServiceReadScopeHeaders;
use erpx_platform_composition::pos::{PosBackend, PosConfiguration, PosService};
use erpx_pos_server::public::commands_http::{PosCommandHttpTarget, pos_command_router};
use std::sync::Arc;
use tower::ServiceExt;

fn cookie(token: &erpx_identity_access_server::public::OpaqueSecret) -> String {
    format!("__Host-erpx-product={}", token.expose())
}

fn request_with(
    token: &erpx_identity_access_server::public::OpaqueSecret,
    assignment: &str,
    assignment_version: &str,
    path: &str,
    body: &str,
    key: &str,
) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(path)
        .header("host", "acme.example.test")
        .header("origin", "https://acme.example.test")
        .header("cookie", cookie(token))
        .header("idempotency-key", key)
        .header("x-erpx-context-company", "company")
        .header("x-erpx-context-assignment", assignment)
        .header("x-erpx-context-revision", "7")
        .header("x-erpx-context-assignment-version", assignment_version)
        .header("content-type", "application/json")
        .body(Body::from(body.to_owned()))
        .unwrap()
}

fn request_op(p: &review::Prepared, path: &str, body: &str, key: &str) -> Request<Body> {
    request_with(&p.maker_token, "finance-fixture-a", "4", path, body, key)
}

fn request(p: &review::Prepared, body: &str, key: &str) -> Request<Body> {
    request_op(
        p,
        "/api/v1/holdings/acme/pos/commands/sale.create",
        body,
        key,
    )
}

fn review_request(p: &review::Prepared, body: &str, key: &str) -> Request<Body> {
    request_with(
        &p.reviewer_token,
        "finance-fixture-b",
        "3",
        "/api/v1/holdings/acme/pos/commands/shift.review",
        body,
        key,
    )
}

async fn json(response: axum::response::Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
}

async fn grant_pos(p: &review::Prepared) {
    grant_pos_with_configuration(p, false).await;
}

async fn grant_pos_with_configuration(p: &review::Prepared, configure: bool) {
    let mut permissions = vec![
        "finance.read",
        "finance.approve",
        "records.read",
        "pos.read",
        "pos.sell",
        "pos.approve",
        "pos.reports",
        "pos.manage",
        "pos.accounting.prepare",
        "module.pos.read",
    ];
    if configure {
        permissions.push("pos.configure");
    }
    sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_finance_review',2,$1::jsonb,'[]','[\"holding\",\"branch\"]','fixture',0)")
        .bind(serde_json::to_string(&permissions).unwrap())
        .execute(p.system.holdings[0].raw()).await.unwrap();
    sqlx::raw_sql(
        "UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_finance_review';\
         UPDATE assignments SET modules_json='[\"finance\",\"pos\"]',version=4 WHERE id='finance-fixture-a';\
         UPDATE assignments SET modules_json='[\"finance\",\"pos\"]' WHERE id='finance-fixture-b';\
         UPDATE active_work_contexts SET assignment_version=4 WHERE assignment_id='finance-fixture-a'",
    ).execute(p.system.holdings[0].raw()).await.unwrap();
}

async fn seed_pos(p: &review::Prepared) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) \
         VALUES('branch','branch','branch','Branch','company','company','branch','active') ON CONFLICT DO NOTHING;\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) \
         VALUES('warehouse','company','branch','W1','Retail warehouse') ON CONFLICT DO NOTHING;\
         INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) \
         VALUES('chart','company','Chart','THB','fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) \
         VALUES('period-2027','company','2027','2027-01-01','2027-12-31',0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at) \
         VALUES('cash','company','chart','100','Cash','asset',0,0),('difference','company','chart','590','Cash difference','expense',0,0),('advance','company','chart','210','POS customer advances','liability',0,0),('receivable','company','chart','120','Trade receivables','asset',0,0),('revenue','company','chart','401','Product revenue','revenue',0,0),('outputTax','company','chart','220','Output tax payable','liability',0,0),('cogs','company','chart','500','Cost of goods sold','expense',0,0),('inventory','company','chart','130','Inventory','asset',0,0),('bank','company','chart','110','Operating bank','asset',0,0),('refund','company','chart','230','POS customer refunds payable','liability',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO pos_settings(company_id,enabled,currency,accounts_json,accounting_prepared_by,accounting_approved_by,version) \
         VALUES('company',true,'THB','{\"chartId\":\"chart\",\"cash\":\"cash\",\"cashTransfer\":\"transfer\",\"cashDifference\":\"difference\",\"edc\":\"edc\",\"receivable\":\"receivable\",\"advance\":\"advance\",\"bank\":\"bank\",\"revenue\":\"revenue\",\"outputTax\":\"outputTax\",\"cogs\":\"cogs\",\"inventory\":\"inventory\",\"refund\":\"refund\"}','fixture-a','fixture-b',1) ON CONFLICT DO NOTHING;\
         INSERT INTO pos_registers(id,company_id,branch_id,warehouse_id,name,mode,active,version) \
         VALUES('register','company','branch','warehouse','Retail','retail',true,1) ON CONFLICT DO NOTHING;\
         INSERT INTO commerce_products(id,company_id,sku,name,price_minor,tax_bps,status,version) \
         VALUES('product','company','SALE-ADD','Sale add product',10000,700,'active',1) ON CONFLICT DO NOTHING;\
         INSERT INTO pos_catalog(product_id,company_id,kind,station,recipe_json,modifiers_json,tax_inclusive,version,enabled) \
         VALUES('product','company','stock','Shop','[{\"productId\":\"product\",\"quantityMilli\":1000}]','[]',false,1,true) ON CONFLICT DO NOTHING;\
         INSERT INTO pos_register_catalog(register_id,product_id,enabled) \
         VALUES('register','product',true) ON CONFLICT DO NOTHING;\
         INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor,version) \
         VALUES('warehouse','product',5000,5000,1) ON CONFLICT DO NOTHING;\
         INSERT INTO pos_shifts(id,register_id,company_id,branch_id,opened_by,opened_at,opening_minor,state,version,business_date) \
         VALUES('shift','register','company','branch','fixture-a',1800000000000,100000,'open',1,'2027-01-15') ON CONFLICT DO NOTHING;\
         INSERT INTO pos_shifts(id,register_id,company_id,branch_id,opened_by,opened_at,opening_minor,state,version,business_date,closed_by,closed_at,counted_minor,expected_minor,variance_minor) \
         VALUES('shift-review','register','company','branch','fixture-a',1800000000000,100000,'closed',1,'2027-01-15','fixture-a',1800003600000,99000,100000,-1000) ON CONFLICT DO NOTHING",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

fn router(p: &review::Prepared) -> axum::Router {
    let service = PosService::new(
        p.authorizer.clone(),
        PosConfiguration::new(
            erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
            erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
        )
        .with_stripe_realm(realm())
        .unwrap(),
        p.system.scenario.clock.clone(),
    );
    let backend = PosBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FieldServiceReadScopeHeaders),
        Arc::new(service),
    );
    let backend = Arc::new(backend);
    pos_command_router(vec![PosCommandHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: backend.clone(),
    }])
    .unwrap()
    .merge(
        erpx_pos_server::public::read_http::pos_workspace_router(vec![
            erpx_pos_server::public::read_http::PosWorkspaceHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend,
            },
        ])
        .unwrap(),
    )
}

use erpx_identity_access_server::public::effective_authority::PgQueuedWorkAuthorizer;
use erpx_platform_composition::pos_stripe::PosStripeService;
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, HoldingId};
use erpx_pos_server::public::{
    stripe::StripeRealm,
    stripe_provider::{StripeFuture, StripeHttpMethod, StripeProviderPort, StripeProviderRequest},
};
use serde_json::{Value, json};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicI64, Ordering},
};
fn realm() -> StripeRealm {
    StripeRealm {
        holding_id: "h001".into(),
        holding_slug: "acme".into(),
        company_id: "company".into(),
        company_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        account_country: "US".into(),
        settlement_currency: "USD".into(),
    }
}
#[derive(Default)]
struct ProviderFixture {
    calls: Mutex<Vec<StripeProviderRequest>>,
    sessions: Mutex<std::collections::BTreeMap<String, Value>>,
    paid: AtomicBool,
    paid_offset_seconds: AtomicI64,
    fail_checkout_once: AtomicBool,
}
impl StripeProviderPort for ProviderFixture {
    fn execute<'a>(&'a self, r: &'a StripeProviderRequest) -> StripeFuture<'a, Value> {
        Box::pin(async move {
            self.calls.lock().unwrap().push(r.clone());
            let field = |k: &str| {
                r.form
                    .iter()
                    .find(|(key, _)| key == k)
                    .map(|(_, v)| v.as_str())
                    .unwrap_or("")
            };
            if r.path == "country_specs/US" {
                return Ok(
                    json!({"id":"US","object":"country_spec","supported_payment_currencies":["usd","thb"],"supported_bank_account_currencies":{"usd":["US"]}}),
                );
            }
            if r.path == "accounts" || r.path == "accounts/acct_TestUSD" {
                return Ok(
                    json!({"id":"acct_TestUSD","object":"account","country":"US","default_currency":"usd","charges_enabled":true,"payouts_enabled":true,"capabilities":{"card_payments":"active"},"requirements":{"currently_due":[]},"metadata":{"erpx_company_id":"company","erpx_holding_id":"h001"}}),
                );
            }
            if r.path == "account_links" {
                return Ok(
                    json!({"object":"account_link","url":"https://connect.stripe.com/setup/test_fixture","expires_at":1800000300}),
                );
            }
            if r.path == "checkout/sessions" && r.method == StripeHttpMethod::Post {
                let payment = field("metadata[pos_payment_id]");
                let id = format!("cs_test_{}", payment.replace('-', ""));
                let amount: i64 = field("line_items[0][price_data][unit_amount]")
                    .parse()
                    .unwrap();
                let v = json!({"id":id,"object":"checkout.session","mode":"payment","status":"open","payment_status":"unpaid","livemode":false,"currency":field("line_items[0][price_data][currency]"),"amount_total":amount,"payment_intent":"pi_TestUSD","url":"https://checkout.stripe.com/c/pay/cs_test_fixture#fragment","expires_at":1800086400,"metadata":{"pos_payment_id":payment,"erpx_company_id":"company","erpx_holding_id":"h001"}});
                self.sessions.lock().unwrap().entry(id).or_insert(v.clone());
                if self.fail_checkout_once.swap(false, Ordering::SeqCst) {
                    return Err(BusinessError::new(
                        erpx_platform_shared_server::public::FailureKind::Unavailable,
                        "POS_STRIPE_OUTCOME_UNKNOWN",
                        "Fixture lost the provider response.",
                    ));
                }
                return Ok(v);
            }
            if let Some(id) = r.path.strip_prefix("checkout/sessions/") {
                let expire = id.ends_with("/expire");
                let id = id.strip_suffix("/expire").unwrap_or(id);
                let mut v = self.sessions.lock().unwrap().get(id).unwrap().clone();
                if self.paid.load(Ordering::SeqCst) {
                    v["status"] = json!("complete");
                    v["payment_status"] = json!("paid");
                } else if expire {
                    v["status"] = json!("expired");
                }
                return Ok(v);
            }
            if r.path == "payment_intents/pi_TestUSD" {
                let session = self
                    .sessions
                    .lock()
                    .unwrap()
                    .values()
                    .next()
                    .unwrap()
                    .clone();
                return Ok(
                    json!({"id":"pi_TestUSD","object":"payment_intent","status":"succeeded","capture_method":"automatic","livemode":false,"currency":"usd","amount_received":session["amount_total"],"amount":session["amount_total"],"latest_charge":"ch_TestUSD","metadata":session["metadata"]}),
                );
            }
            if r.path == "charges/ch_TestUSD" {
                let session = self
                    .sessions
                    .lock()
                    .unwrap()
                    .values()
                    .next()
                    .unwrap()
                    .clone();
                return Ok(
                    json!({"id":"ch_TestUSD","object":"charge","status":"succeeded","paid":true,"captured":true,"livemode":false,"currency":"usd","amount":session["amount_total"],"amount_captured":session["amount_total"],"payment_intent":"pi_TestUSD","created":1800000000+self.paid_offset_seconds.load(Ordering::SeqCst),"metadata":session["metadata"]}),
                );
            }
            if r.path == "refunds" {
                return Ok(
                    json!({"id":"re_TestUSD","object":"refund","status":"succeeded","amount":field("amount").parse::<i64>().unwrap(),"currency":"usd","payment_intent":field("payment_intent"),"metadata":{"pos_refund_payment_id":field("metadata[pos_refund_payment_id]"),"pos_payment_id":field("metadata[pos_payment_id]"),"erpx_company_id":"company","erpx_holding_id":"h001"}}),
                );
            }
            panic!("unexpected provider fixture request {}", r.path)
        })
    }
}
fn worker(
    p: &review::Prepared,
    provider: Arc<ProviderFixture>,
) -> PosStripeService<ProviderFixture, review::TestClock> {
    let queued = Arc::new(PgQueuedWorkAuthorizer::new(
        p.system.control.clone(),
        p.system.holdings[0].clone(),
        HoldingId::new("h001").unwrap(),
        p.system.scenario.clock.clone(),
        review::account::fixture::account::holding_registry(),
    ));
    PosStripeService::new(
        HoldingId::new("h001").unwrap(),
        CompanyId::new("company").unwrap(),
        p.system.holdings[0].clone(),
        queued,
        provider,
        p.system.scenario.clock.clone(),
    )
}
async fn command(
    p: &review::Prepared,
    app: &axum::Router,
    op: &str,
    body: Value,
    key: &str,
    reviewer: bool,
) -> Value {
    let path = format!("/api/v1/holdings/acme/pos/commands/{op}");
    let body = body.to_string();
    let request = if reviewer {
        request_with(
            &p.reviewer_token,
            "finance-fixture-b",
            "3",
            &path,
            &body,
            key,
        )
    } else {
        request_op(p, &path, &body, key)
    };
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let value = json(response).await;
    assert_eq!(status, StatusCode::OK, "{op}: {value}");
    value["data"].clone()
}
async fn prepare(p: &review::Prepared) {
    grant_pos(p).await;
    seed_pos(p).await;
    sqlx::raw_sql("UPDATE finance_charts SET base_currency='USD' WHERE id='chart'; UPDATE pos_settings SET currency='USD',timezone='America/Los_Angeles',accounts_json=(accounts_json::jsonb||'{\"stripe\":\"stripe\"}'::jsonb)::text WHERE company_id='company'; INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at) VALUES('stripe','company','chart','115','Stripe clearing','asset',0,0)").execute(p.system.holdings[0].raw()).await.unwrap();
}
async fn checkout(
    p: &review::Prepared,
    app: &axum::Router,
    w: &PosStripeService<ProviderFixture, review::TestClock>,
) -> (String, String) {
    let ack = command(
        p,
        app,
        "connection.create",
        json!({"livemode":false}),
        "stripe-native-connect",
        false,
    )
    .await;
    assert_eq!(ack["queued"], true);
    assert_eq!(
        command(
            p,
            app,
            "connection.create",
            json!({"livemode":false}),
            "stripe-native-connect",
            false
        )
        .await,
        ack
    );
    let cycle = w.run_once(1).await.unwrap();
    assert!(cycle.errors.is_empty(), "{:?}", cycle.errors);
    let sale = command(
        p,
        app,
        "sale.create",
        json!({"shiftId":"shift","guests":1,"serviceMode":"retail","currency":"USD"}),
        "stripe-native-sale",
        false,
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    command(p,app,"sale.add",json!({"id":sale,"expectedVersion":1,"productId":"product","quantityMilli":1000,"modifierIds":[]}),"stripe-native-add",false).await;
    let pay=command(p,app,"payment.create",json!({"id":sale,"expectedVersion":2,"method":"stripe_card","amountMinor":10700,"tenderedMinor":10700,"reference":""}),"stripe-native-pay",false).await["id"].as_str().unwrap().to_owned();
    (sale, pay)
}
#[tokio::test]
async fn native_stripe_usd_checkout_real_finance_invoice_receipt_and_independent_refund() {
    review::account::with_system(|system|async move{
 let p=review::setup_with_finance(system,false).await;prepare(&p).await;let app=router(&p);let provider=Arc::new(ProviderFixture::default());let w=worker(&p,provider.clone());
 let(sale,pay)=checkout(&p,&app,&w).await;
 let cycle=w.run_once(1).await.unwrap();assert!(cycle.errors.is_empty(),"{:?}",cycle.errors);
 let row:(String,Option<String>,Option<String>)=sqlx::query_as("SELECT state,checkout_url,finance_payment_id FROM pos_payments WHERE id=$1").bind(&pay).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(row.0,"pending");assert!(row.1.unwrap().starts_with("https://checkout.stripe.com/"));assert_eq!(row.2,None);
 provider.paid.store(true,Ordering::SeqCst);
 let cycle=w.run_once(1).await.unwrap();assert!(cycle.errors.is_empty(),"{:?}",cycle.errors);
 let row:(String,String,String)=sqlx::query_as("SELECT p.state,p.finance_payment_id,f.status FROM pos_payments p JOIN finance_payments f ON f.id=p.finance_payment_id WHERE p.id=$1 AND f.company_id=p.company_id").bind(&pay).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(row.0,"succeeded");assert_eq!(row.2,"settled");
 let row:(String,String)=sqlx::query_as("SELECT s.state,i.status FROM pos_sales s JOIN finance_invoices i ON i.id=s.invoice_id WHERE s.id=$1").bind(&sale).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(row,("completed".into(),"paid".into()));
 let (job_accounting_date, payment_date): (String, String) = sqlx::query_as(
     "SELECT j.payload_json::jsonb->>'accountingDate',f.payment_date::text
      FROM pos_jobs j JOIN pos_payments p ON p.sale_id=j.record_id AND p.company_id=j.company_id
      JOIN finance_payments f ON f.id=p.finance_payment_id AND f.company_id=p.company_id
      WHERE j.kind='complete_sale' AND j.record_id=$1 AND p.id=$2",
 )
 .bind(&sale)
 .bind(&pay)
 .fetch_one(p.system.holdings[0].raw())
 .await
 .unwrap();
 assert_eq!(job_accounting_date, payment_date);
 let receipts:i64=sqlx::query_scalar("SELECT count(*) FROM pos_sale_documents WHERE sale_id=$1").bind(&sale).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(receipts,1);
 let version:i64=sqlx::query_scalar("SELECT version FROM pos_sales WHERE id=$1").bind(&sale).fetch_one(p.system.holdings[0].raw()).await.unwrap();
 let line:String=sqlx::query_scalar("SELECT id FROM pos_lines WHERE sale_id=$1").bind(&sale).fetch_one(p.system.holdings[0].raw()).await.unwrap();
 let refund=command(&p,&app,"refund.request",json!({"id":sale,"expectedVersion":version,"reason":"Refund sandbox sale","lines":[{"lineId":line,"quantityMilli":1000,"restock":true}]}),"stripe-refund-request",false).await["id"].as_str().unwrap().to_owned();
 command(&p,&app,"refund.approve",json!({"id":refund,"expectedVersion":1,"reason":"Independent review"}),"stripe-refund-approve",true).await;
 let before:String=sqlx::query_scalar("SELECT state FROM pos_refunds WHERE id=$1").bind(&refund).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(before,"processing");
 sqlx::query("UPDATE finance_accounts SET status='inactive' WHERE id='stripe'").execute(p.system.holdings[0].raw()).await.unwrap();
 let cycle=w.run_once(1).await.unwrap();assert_eq!(cycle.errors.len(),1);
 let calls=provider.calls.lock().unwrap().len();
 sqlx::query("UPDATE finance_accounts SET status='active' WHERE id='stripe'").execute(p.system.holdings[0].raw()).await.unwrap();p.system.scenario.clock.advance(120_000);
 let cycle=w.run_once(1).await.unwrap();assert!(cycle.errors.is_empty(),"{:?}",cycle.errors);assert_eq!(provider.calls.lock().unwrap().len(),calls);
 let row:(String,String,String)=sqlx::query_as("SELECT r.state,rp.state,f.status FROM pos_refunds r JOIN pos_refund_payments rp ON rp.refund_id=r.id JOIN finance_payments f ON f.id=rp.native_finance_payment_id WHERE r.id=$1 AND f.company_id=r.company_id").bind(&refund).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(row,("completed".into(),"succeeded".into(),"settled".into()));
 assert_eq!(provider.calls.lock().unwrap().iter().filter(|r|r.path=="refunds").count(),1);
 let cycle=w.run_once(1).await.unwrap();assert!(cycle.errors.is_empty());
 let stock:i64=sqlx::query_scalar("SELECT quantity_milli FROM commerce_stock WHERE product_id='product'").fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(stock,5000);
}).await;
}

#[tokio::test]
async fn native_stripe_revoked_queued_authority_cannot_create_a_provider_account() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        prepare(&p).await;
        let app = router(&p);
        let provider = Arc::new(ProviderFixture::default());
        let w = worker(&p, provider.clone());
        command(
            &p,
            &app,
            "connection.create",
            json!({"livemode":false}),
            "stripe-revoked-connect",
            false,
        )
        .await;
        sqlx::query("UPDATE assignments SET valid_until=$1 WHERE id='finance-fixture-a'")
            .bind(p.system.scenario.clock.now().get() - 1)
            .execute(p.system.holdings[0].raw())
            .await
            .unwrap();
        let result = w.run_once(1).await.unwrap();
        assert_eq!(result.errors.len(), 1);
        assert!(provider.calls.lock().unwrap().is_empty());
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM pos_connections WHERE account_id IS NOT NULL")
                .fetch_one(p.system.holdings[0].raw())
                .await
                .unwrap();
        assert_eq!(count, 0);
    })
    .await;
}
#[tokio::test]
async fn native_stripe_confirmed_money_survives_finance_failure_and_retries_without_provider_io() {
    review::account::with_system(|system|async move{
 let p=review::setup_with_finance(system,false).await;prepare(&p).await;let app=router(&p);let provider=Arc::new(ProviderFixture::default());let w=worker(&p,provider.clone());let(sale,pay)=checkout(&p,&app,&w).await;
 assert!(w.run_once(1).await.unwrap().errors.is_empty());provider.paid.store(true,Ordering::SeqCst);
 sqlx::query("UPDATE finance_accounts SET status='inactive' WHERE id='stripe'").execute(p.system.holdings[0].raw()).await.unwrap();
 let result=w.run_once(1).await.unwrap();assert_eq!(result.errors.len(),1);
 let row:(String,Option<i64>,Option<String>)=sqlx::query_as("SELECT state,provider_received_at,finance_payment_id FROM pos_payments WHERE id=$1").bind(&pay).fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_ne!(row.0,"succeeded");assert_eq!(row.1,Some(1800000000000));assert_eq!(row.2,None);
 let receipts:i64=sqlx::query_scalar("SELECT count(*) FROM finance_payments WHERE company_id='company'").fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(receipts,0);
 let duplicate=app.clone().oneshot(request_op(&p,"/api/v1/holdings/acme/pos/commands/payment.create",&json!({"id":sale,"expectedVersion":3,"method":"stripe_card","amountMinor":10700,"tenderedMinor":10700,"reference":""}).to_string(),"stripe-paid-no-duplicate")).await.unwrap();assert_ne!(duplicate.status(),StatusCode::OK);
 let calls=provider.calls.lock().unwrap().len();
 sqlx::query("UPDATE finance_accounts SET status='active' WHERE id='stripe'").execute(p.system.holdings[0].raw()).await.unwrap();p.system.scenario.clock.advance(120_000);
 let result=w.run_once(1).await.unwrap();assert!(result.errors.is_empty(),"{:?}",result.errors);assert_eq!(provider.calls.lock().unwrap().len(),calls);
 let count:i64=sqlx::query_scalar("SELECT count(*) FROM finance_payments WHERE company_id='company' AND kind='receipt'").fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(count,1);
}).await;
}
#[tokio::test]
async fn native_stripe_cancellation_racing_payment_books_money_and_never_expires_paid_checkout() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        prepare(&p).await;
        let app = router(&p);
        let provider = Arc::new(ProviderFixture::default());
        let w = worker(&p, provider.clone());
        let (_, pay) = checkout(&p, &app, &w).await;
        assert!(w.run_once(1).await.unwrap().errors.is_empty());
        let version: i64 = sqlx::query_scalar("SELECT version FROM pos_payments WHERE id=$1")
            .bind(&pay)
            .fetch_one(p.system.holdings[0].raw())
            .await
            .unwrap();
        command(
            &p,
            &app,
            "payment.cancel",
            json!({"id":pay,"expectedVersion":version}),
            "stripe-paid-race-cancel",
            false,
        )
        .await;
        provider.paid.store(true, Ordering::SeqCst);
        let result = w.run_once(2).await.unwrap();
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert!(
            !provider
                .calls
                .lock()
                .unwrap()
                .iter()
                .any(|r| r.path.ends_with("/expire"))
        );
        let state: String = sqlx::query_scalar("SELECT state FROM pos_payments WHERE id=$1")
            .bind(pay)
            .fetch_one(p.system.holdings[0].raw())
            .await
            .unwrap();
        assert_eq!(state, "succeeded");
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM finance_payments WHERE company_id='company' AND kind='receipt'",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(count, 1);
    })
    .await;
}

fn signed_event(body: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut key = [0u8; 64];
    let secret = b"whsec_fixture_native_pos_test";
    key[..secret.len()].copy_from_slice(secret);
    let mut inside = Sha256::new();
    inside.update(key.map(|b| b ^ 0x36));
    inside.update(b"1800000000.");
    inside.update(body);
    let mut outside = Sha256::new();
    outside.update(key.map(|b| b ^ 0x5c));
    outside.update(inside.finalize());
    format!("t=1800000000,v1={:x}", outside.finalize())
}
#[tokio::test]
async fn native_stripe_signed_http_webhook_replays_once_and_recovers_paid_money_after_cashier_revocation()
 {
    review::account::with_system(|system|async move{
 use erpx_pos_server::public::stripe::{StripeWebhookSecret,PosStripeWebhookTarget,pos_stripe_webhook_router};
 use erpx_platform_composition::pos_stripe::PosStripeWebhookService;
 let p=review::setup_with_finance(system,false).await;prepare(&p).await;let app=router(&p);let provider=Arc::new(ProviderFixture::default());let w=worker(&p,provider.clone());let(_,pay)=checkout(&p,&app,&w).await;assert!(w.run_once(1).await.unwrap().errors.is_empty());
 let session:String=sqlx::query_scalar("SELECT provider_id FROM pos_payments WHERE id=$1").bind(&pay).fetch_one(p.system.holdings[0].raw()).await.unwrap();
 let hook=pos_stripe_webhook_router(vec![PosStripeWebhookTarget{host:"acme.example.test".into(),holding_slug:"acme".into(),secret:Arc::new(StripeWebhookSecret::new("whsec_fixture_native_pos_test".into()).unwrap()),clock:p.system.scenario.clock.clone(),backend:Arc::new(PosStripeWebhookService{pool:p.system.holdings[0].clone(),company:CompanyId::new("company").unwrap(),clock:p.system.scenario.clock.clone()})}]).unwrap();
 let raw=json!({"id":"evt_NativeHTTP","object":"event","account":"acct_TestUSD","livemode":false,"created":1800000000,"type":"checkout.session.completed","data":{"object":{"id":session}}}).to_string();
 let req=|body:String,signature:String,host:&str|Request::builder().method("POST").uri("/api/v1/holdings/acme/pos/stripe/webhook").header("host",host).header("stripe-signature",signature).body(Body::from(body)).unwrap();
 let signature=signed_event(raw.as_bytes());
 let bad=hook.clone().oneshot(req(format!("{raw} "),signature.clone(),"acme.example.test")).await.unwrap();assert_eq!(bad.status(),StatusCode::FORBIDDEN);
 let wrong=hook.clone().oneshot(req(raw.clone(),signature.clone(),"foreign.example.test")).await.unwrap();assert_eq!(wrong.status(),StatusCode::NOT_FOUND);
 let count:i64=sqlx::query_scalar("SELECT count(*) FROM pos_stripe_events").fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(count,0);
 for _ in 0..2{let result=hook.clone().oneshot(req(raw.clone(),signature.clone(),"acme.example.test")).await.unwrap();let status=result.status();let value=json(result).await;assert_eq!(status,StatusCode::OK,"{value}");assert_eq!(value,json!({"received":true}));}
 let rows:i64=sqlx::query_scalar("SELECT count(*) FROM pos_stripe_events WHERE id='evt_NativeHTTP' AND native_verified AND applied_at IS NOT NULL").fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(rows,1);
 let jobs:i64=sqlx::query_scalar("SELECT count(*) FROM pos_jobs WHERE record_id='event:evt_NativeHTTP'").fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(jobs,1);
 assert!(sqlx::query("UPDATE pos_stripe_events SET payload_json='{}' WHERE id='evt_NativeHTTP'").execute(p.system.holdings[0].raw()).await.is_err());
 sqlx::query("UPDATE assignments SET valid_until=$1 WHERE id='finance-fixture-a'").bind(p.system.scenario.clock.now().get()-1).execute(p.system.holdings[0].raw()).await.unwrap();
 provider.paid.store(true,Ordering::SeqCst);let result=w.run_once(2).await.unwrap();assert!(result.errors.is_empty(),"{:?}",result.errors);
 let count:i64=sqlx::query_scalar("SELECT count(*) FROM finance_payments WHERE company_id='company' AND kind='receipt'").fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(count,1);
}).await;
}

#[tokio::test]
async fn native_refresh_replaces_only_an_unattempted_legacy_job() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        prepare(&p).await;
        let app = router(&p);
        let provider = Arc::new(ProviderFixture::default());
        let w = worker(&p, provider.clone());
        command(&p, &app, "connection.create", json!({"livemode": false}), "prepare-native-refresh", false).await;
        assert!(w.run_once(1).await.unwrap().errors.is_empty());
        provider.calls.lock().unwrap().clear();

        let connection = p.system.holdings[0].raw();
        let user: String = sqlx::query_scalar("SELECT user_id FROM assignments WHERE id='finance-fixture-a'")
            .fetch_one(connection).await.unwrap();
        let source = json!({"livemode": false, "userId": user, "holdingSlug": "acme", "assignmentId": "finance-fixture-a"}).to_string();
        let pristine = "d23b7a10-f61c-401b-88e7-d7111c249957";
        let attempted = "562f16a4-a29c-4768-8bf5-270f1094a668";
        sqlx::query("INSERT INTO pos_jobs(id,company_id,kind,record_id,state,attempts,payload_json,created_at) VALUES ('internal-pristine','company','connect_refresh',$1,'pending',0,$3,$4),('internal-attempted','company','connect_refresh',$2,'pending',1,$3,$4)")
            .bind(pristine).bind(attempted).bind(&source).bind(p.system.scenario.clock.now().get())
            .execute(connection).await.unwrap();
        let path = "/api/v1/holdings/acme/pos/commands/connection.refresh";
        let blocked = app.clone().oneshot(request_op(&p, path, &json!({"legacyJobId": attempted}).to_string(), "attempted-legacy-refresh")).await.unwrap();
        assert_eq!(blocked.status(), StatusCode::CONFLICT);

        let retried = "71f8990e-39b5-402e-a44d-534363246fa2";
        let mut retried_source: Value = serde_json::from_str(&source).unwrap();
        retried_source["resolutionReason"] = json!("reviewed by cashier");
        sqlx::query("INSERT INTO pos_jobs(id,company_id,kind,record_id,state,attempts,payload_json,created_at) VALUES ('internal-retried','company','connect_refresh',$1,'pending',0,$2,$3)")
            .bind(retried).bind(retried_source.to_string()).bind(p.system.scenario.clock.now().get())
            .execute(connection).await.unwrap();
        let blocked = app.clone().oneshot(request_op(&p, path, &json!({"legacyJobId": retried}).to_string(), "retried-legacy-refresh")).await.unwrap();
        assert_eq!(blocked.status(), StatusCode::CONFLICT);
        assert!(provider.calls.lock().unwrap().is_empty());

        let body = json!({"legacyJobId": pristine});
        let migrated = command(&p, &app, "connection.refresh", body.clone(), "migrate-legacy-refresh", false).await;
        let replay = command(&p, &app, "connection.refresh", body, "migrate-legacy-refresh", false).await;
        assert_eq!(migrated, replay);
        let legacy: Vec<(String, String, i64, String, Option<String>)> = sqlx::query_as(
            "SELECT id,state,attempts,payload_json,last_error FROM pos_jobs WHERE kind='connect_refresh' ORDER BY id"
        ).fetch_all(connection).await.unwrap();
        assert_eq!(legacy, [
            ("internal-attempted".into(), "pending".into(), 1, source.clone(), None),
            ("internal-pristine".into(), "exception".into(), 0, source, Some("POS_LEGACY_REFRESH_MOVED_TO_NATIVE".into())),
            ("internal-retried".into(), "pending".into(), 0, retried_source.to_string(), None),
        ]);
        assert!(w.run_once(1).await.unwrap().errors.is_empty());
        let result_count: i64 = sqlx::query_scalar("SELECT count(*) FROM pos_stripe_provider_results WHERE job_id=$1")
            .bind(migrated["id"].as_str().unwrap()).fetch_one(connection).await.unwrap();
        assert_eq!(result_count, 1);
        let calls = provider.calls.lock().unwrap();
        assert_eq!(calls.iter().filter(|call| call.path == "account_links").count(), 1);
    }).await;
}

#[tokio::test]
async fn native_stripe_fresh_authority_recovers_connection_exception_without_rewriting_original() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        prepare(&p).await;
        let app = router(&p);
        let provider = Arc::new(ProviderFixture::default());
        let w = worker(&p, provider.clone());
        let old = command(
            &p,
            &app,
            "connection.create",
            json!({"livemode":false}),
            "stripe-connect-original",
            false,
        )
        .await;
        let original: String = sqlx::query_scalar("SELECT payload_json FROM pos_jobs WHERE id=$1")
            .bind(old["id"].as_str().unwrap())
            .fetch_one(p.system.holdings[0].raw())
            .await
            .unwrap();
        sqlx::query("UPDATE assignments SET valid_until=$1 WHERE id='finance-fixture-a'")
            .bind(p.system.scenario.clock.now().get() - 1)
            .execute(p.system.holdings[0].raw())
            .await
            .unwrap();
        assert_eq!(w.run_once(1).await.unwrap().errors.len(), 1);
        assert!(provider.calls.lock().unwrap().is_empty());
        sqlx::query("UPDATE assignments SET valid_until=$1 WHERE id='finance-fixture-a'")
            .bind(p.system.scenario.clock.now().get() + 3600000)
            .execute(p.system.holdings[0].raw())
            .await
            .unwrap();
        let fresh = command(
            &p,
            &app,
            "connection.create",
            json!({"livemode":false}),
            "stripe-connect-fresh",
            false,
        )
        .await;
        assert_ne!(fresh["id"], old["id"]);
        let result = w.run_once(1).await.unwrap();
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let preserved: String = sqlx::query_scalar("SELECT payload_json FROM pos_jobs WHERE id=$1")
            .bind(old["id"].as_str().unwrap())
            .fetch_one(p.system.holdings[0].raw())
            .await
            .unwrap();
        assert_eq!(preserved, original);
        assert_eq!(
            provider
                .calls
                .lock()
                .unwrap()
                .iter()
                .filter(|r| r.path == "accounts")
                .count(),
            1
        );
    })
    .await;
}
#[tokio::test]
async fn native_stripe_unknown_checkout_reauthorization_keeps_exact_original_post_and_payment() {
    review::account::with_system(|system|async move{
 let p=review::setup_with_finance(system,false).await;prepare(&p).await;let app=router(&p);let provider=Arc::new(ProviderFixture::default());let w=worker(&p,provider.clone());let(_,pay)=checkout(&p,&app,&w).await;
 provider.fail_checkout_once.store(true,Ordering::SeqCst);assert_eq!(w.run_once(1).await.unwrap().errors.len(),1);
 let old:Value=sqlx::query_scalar("SELECT request_json FROM pos_stripe_provider_requests r JOIN pos_jobs j ON j.id=r.job_id WHERE j.kind='stripe_native_checkout'").fetch_one(p.system.holdings[0].raw()).await.unwrap();
 // Actual IAM publication changes the captured role revision. The old witness
 // cannot authorize another POST; the authenticated cashier submits a new one.
 sqlx::raw_sql("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) SELECT company_id,role_id,3,permissions_json,grantable_json,scopes_json,created_by,created_at FROM iam_role_revisions WHERE role_id='custom_finance_review' AND revision=2; UPDATE iam_roles SET published_revision=3 WHERE id='custom_finance_review' AND company_id='*'").execute(p.system.holdings[0].raw()).await.unwrap();p.system.scenario.clock.advance(120_000);
 assert_eq!(w.run_once(1).await.unwrap().errors.len(),1);
 command(&p,&app,"payment.retry",json!({"id":pay,"expectedVersion":1}),"stripe-recover-fresh-authority",false).await;
 let result=w.run_once(1).await.unwrap();assert!(result.errors.is_empty(),"{:?}",result.errors);
 let captured:Vec<Value>=sqlx::query_scalar("SELECT request_json FROM pos_stripe_provider_requests r JOIN pos_jobs j ON j.id=r.job_id WHERE j.kind='stripe_native_checkout' ORDER BY r.captured_at,j.id").fetch_all(p.system.holdings[0].raw()).await.unwrap();assert_eq!(captured.len(),2);assert!(captured.iter().all(|r|r==&old));
 let posts=provider.calls.lock().unwrap().iter().filter(|r|r.path=="checkout/sessions").cloned().collect::<Vec<_>>();assert_eq!(posts.len(),2);assert_eq!(posts[0],posts[1]);assert_eq!(provider.sessions.lock().unwrap().len(),1);
 let count:i64=sqlx::query_scalar("SELECT count(*) FROM pos_payments WHERE company_id='company'").fetch_one(p.system.holdings[0].raw()).await.unwrap();assert_eq!(count,1);
}).await;
}


#[tokio::test]
async fn native_completion_waits_for_the_full_payment_without_recording_a_failure() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        prepare(&p).await;
        let app = router(&p);
        let w = worker(&p, Arc::new(ProviderFixture::default()));
        let sale = command(
            &p,
            &app,
            "sale.create",
            json!({"shiftId":"shift","guests":1,"serviceMode":"retail","currency":"USD"}),
            "partial-native-sale",
            false,
        )
        .await["id"]
            .as_str()
            .unwrap()
            .to_owned();
        command(
            &p,
            &app,
            "sale.add",
            json!({"id":sale,"expectedVersion":1,"productId":"product","quantityMilli":1000,"modifierIds":[]}),
            "partial-native-add",
            false,
        )
        .await;
        command(
            &p,
            &app,
            "payment.create",
            json!({"id":sale,"expectedVersion":2,"method":"cash","amountMinor":100,"tenderedMinor":100,"reference":""}),
            "partial-native-tender",
            false,
        )
        .await;
        let pool = p.system.holdings[0].raw();
        let (total, paid): (i64, i64) = sqlx::query_as(
            "SELECT s.total_minor,COALESCE((SELECT SUM(p.amount_minor)::bigint
             FROM pos_payments p WHERE p.sale_id=s.id AND p.state='succeeded'),0)
             FROM pos_sales s WHERE s.id=$1",
        )
        .bind(&sale)
        .fetch_one(pool)
        .await
        .unwrap();
        assert!(0 < paid && paid < total);
        let now = p.system.scenario.clock.now().get();
        sqlx::query(
            "INSERT INTO pos_jobs(id,company_id,kind,record_id,state,payload_json,created_at)
             VALUES('partial-native-completion','company','complete_sale',$1,'pending','{}',$2)",
        )
        .bind(&sale)
        .bind(now)
        .execute(pool)
        .await
        .unwrap();

        let cycle = w.run_once(1).await.unwrap();
        assert!(cycle.errors.is_empty(), "{:?}", cycle.errors);
        let (state, retry_at, attempts, last_error): (String, i64, i64, Option<String>) =
            sqlx::query_as(
                "SELECT state,next_attempt_at,attempts,last_error FROM pos_jobs
                 WHERE id='partial-native-completion'",
            )
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(
            (state.as_str(), retry_at, attempts, last_error),
            ("pending", now + 15_000, 0, None)
        );
        let (sale_state, invoice): (String, Option<String>) =
            sqlx::query_as("SELECT state,invoice_id FROM pos_sales WHERE id=$1")
                .bind(sale)
                .fetch_one(pool)
                .await
                .unwrap();
        assert_ne!(sale_state, "completed");
        assert!(invoice.is_none());
    })
    .await;
}


#[tokio::test]
async fn stripe_completion_posts_on_settlement_date_and_preserves_receipt_date() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        prepare(&p).await;
        let app = router(&p);
        let provider = Arc::new(ProviderFixture::default());
        let w = worker(&p, provider.clone());
        let (sale, _) = checkout(&p, &app, &w).await;
        let initial = w.run_once(1).await.unwrap();
        assert!(initial.errors.is_empty(), "{:?}", initial.errors);

        let pool = p.system.holdings[0].raw();
        sqlx::query(
            "INSERT INTO pos_stock_moves(id,company_id,warehouse_id,product_id,source_id,
                source_number,kind,quantity_milli,value_minor,movement_date,created_at)
             VALUES('later-stripe-move','company','warehouse','product','fixture-return',
                'Fixture return','return',1,1,'2027-01-17',1800000000000)",
        )
        .execute(pool)
        .await
        .unwrap();
        provider.paid_offset_seconds.store(86_400, Ordering::SeqCst);
        p.system.scenario.clock.advance(86_400_000);
        provider.paid.store(true, Ordering::SeqCst);
        let cycle = w.run_once(1).await.unwrap();
        assert!(cycle.errors.is_empty(), "{:?}", cycle.errors);
        let error: String = sqlx::query_scalar(
            "SELECT last_error FROM pos_jobs WHERE record_id=$1 AND kind='complete_sale'",
        )
        .bind(&sale)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(error, "POS_STRIPE_INVENTORY_DATE_INVALID");
        let (invoice, receipts, stock): (Option<String>, i64, i64) = sqlx::query_as(
            "SELECT s.invoice_id,(SELECT count(*) FROM pos_sale_documents d WHERE d.sale_id=s.id),
                    (SELECT quantity_milli FROM commerce_stock WHERE warehouse_id='warehouse'
                        AND product_id='product')
             FROM pos_sales s WHERE s.id=$1",
        )
        .bind(&sale)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!((invoice, receipts, stock), (None, 0, 5000));
        sqlx::query("UPDATE pos_stock_moves SET movement_date='2027-01-16' WHERE id='later-stripe-move'")
            .execute(pool)
            .await
            .unwrap();
        p.system.scenario.clock.advance(60_000);
        let retry = w.run_once(1).await.unwrap();
        assert!(retry.errors.is_empty(), "{:?}", retry.errors);
        let (sale_date, invoice_date, receipt_date, payment_date): (String, String, String, String) =
            sqlx::query_as(
                "SELECT s.business_date,i.invoice_date::text,d.snapshot_json->>'businessDate',
                        f.payment_date::text
                 FROM pos_sales s JOIN finance_invoices i ON i.id=s.invoice_id
                 JOIN pos_sale_documents d ON d.sale_id=s.id
                 JOIN pos_payments p ON p.sale_id=s.id AND p.company_id=s.company_id
                 JOIN finance_payments f ON f.id=p.finance_payment_id AND f.company_id=p.company_id
                 WHERE s.id=$1",
            )
            .bind(&sale)
            .fetch_one(p.system.holdings[0].raw())
            .await
            .unwrap();
        assert_eq!(invoice_date, payment_date);
        assert_ne!(invoice_date, sale_date);
        assert_eq!(receipt_date, sale_date);
    })
    .await;
}
