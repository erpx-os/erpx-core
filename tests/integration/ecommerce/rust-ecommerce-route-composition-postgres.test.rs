#[allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::Request,
};
use erpx_ecommerce_server::public::{
    ecommerce_route_command_http::{
        EcommerceRouteCommandHttpTarget, ecommerce_route_command_http_router,
    },
    ecommerce_route_http::{EcommerceRouteHttpTarget, ecommerce_route_http_router},
};
use erpx_platform_composition::{
    ecommerce::{EcommerceBackend, EcommerceConfiguration, EcommerceService},
    ecommerce_listing::{EcommerceListingBackend, EcommerceListingService},
    ecommerce_route::{
        EcommerceRouteCommandBackend, EcommerceRouteCommandService, EcommerceRouteReadBackend,
        EcommerceRouteReadService,
    },
    finance_journal_detail_http::FinanceJournalReadScopeHeaders,
};
use erpx_platform_shared_server::public::{CompanyId, HoldingId};
use serde_json::{Value, json};
use std::sync::Arc;
use tower::ServiceExt;

const HOST: &str = "acme.example.test";
const ORIGIN: &str = "https://acme.example.test";

fn routes(p: &review::Prepared) -> Router {
    let config = || {
        EcommerceConfiguration::new(
            HoldingId::new("h001").unwrap(),
            CompanyId::new("company").unwrap(),
        )
    };
    let policy = Arc::new(review::account::fixture::account::policy());
    let scopes = Arc::new(FinanceJournalReadScopeHeaders);
    let clock = p.system.scenario.clock.clone();
    let commands = ecommerce_route_command_http_router(vec![EcommerceRouteCommandHttpTarget {
        host: HOST.into(),
        holding_slug: "acme".into(),
        origin: ORIGIN.into(),
        company_id: "company".into(),
        channel_backend: Arc::new(EcommerceBackend::new(
            policy.clone(),
            scopes.clone(),
            Arc::new(EcommerceService::new(
                p.authorizer.clone(),
                config(),
                clock.clone(),
            )),
        )),
        listing_backend: Arc::new(EcommerceListingBackend::new(
            policy.clone(),
            scopes.clone(),
            Arc::new(EcommerceListingService::new(
                p.authorizer.clone(),
                config(),
                clock.clone(),
            )),
        )),
        route_backend: Arc::new(EcommerceRouteCommandBackend::new(
            policy.clone(),
            scopes.clone(),
            Arc::new(EcommerceRouteCommandService::new(
                p.authorizer.clone(),
                config(),
                clock.clone(),
            )),
        )),
    }])
    .unwrap();
    commands.merge(
        ecommerce_route_http_router(vec![EcommerceRouteHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
            company_id: "company".into(),
            route_backend: Arc::new(EcommerceRouteReadBackend::new(
                policy,
                scopes,
                Arc::new(EcommerceRouteReadService::new(
                    p.authorizer.clone(),
                    config(),
                    clock,
                    p.pool.clone(),
                )),
            )),
        }])
        .unwrap(),
    )
}

async fn request(
    app: &Router,
    p: &review::Prepared,
    suffix: &str,
    command: Option<(&str, &Value)>,
    expected: u16,
) -> Value {
    request_with_revision(app, p, suffix, command, expected, "7").await
}

async fn request_with_revision(
    app: &Router,
    p: &review::Prepared,
    suffix: &str,
    command: Option<(&str, &Value)>,
    expected: u16,
    revision: &str,
) -> Value {
    let token = |v: &str| {
        !v.is_empty()
            && v.len() <= 64
            && v.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    };
    let phase = match command {
        Some((_, body)) => {
            let entity = body["entity"].as_str().unwrap_or("command");
            match body["action"].as_str() {
                Some(action) if token(entity) && token(action) => format!("{entity}:{action}"),
                _ if token(entity) => entity.to_owned(),
                _ => "command".to_owned(),
            }
        }
        None if suffix.starts_with("/carts/") => "cart-read".to_owned(),
        None if suffix.starts_with("?id=") => "checkout-detail-read".to_owned(),
        None => "read".to_owned(),
    };
    let mut request = Request::builder()
        .uri(format!("/api/v1/holdings/acme/ecommerce{suffix}"))
        .header("host", HOST)
        .header("origin", ORIGIN)
        .header(
            "cookie",
            format!("__Host-erpx-product={}", p.maker_token.expose()),
        )
        .header("x-erpx-context-company", "company")
        .header("x-erpx-workspace-branch", "shop")
        .header("x-erpx-context-assignment", "finance-fixture-a")
        .header("x-erpx-context-revision", revision)
        .header("x-erpx-context-assignment-version", "4");
    let body = if let Some((key, body)) = command {
        request = request
            .method("POST")
            .header("content-type", "application/json")
            .header("idempotency-key", key);
        Body::from(body.to_string())
    } else {
        Body::empty()
    };
    let response = app
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status().as_u16();
    let bytes = to_bytes(response.into_body(), 1_048_576).await.unwrap();
    let value: Value = match serde_json::from_slice(&bytes) {
        Ok(value) => value,
        Err(_) => panic!(
            "Ecommerce {phase} non-JSON response expected={expected} actual={status} revision={revision} bytes={}",
            bytes.len()
        ),
    };
    let code = value["error"]["code"].as_str().unwrap_or("<missing>");
    let message = value["error"]["message"]
        .as_str()
        .filter(|m| m.len() <= 160 && m.bytes().all(|b| b.is_ascii_graphic() || b == b' '))
        .unwrap_or("<missing>");
    let persistence = if code == "ECOMMERCE_UNAVAILABLE" {
        " persistence-class"
    } else {
        ""
    };
    assert_eq!(
        status, expected,
        "Ecommerce {phase} expected={expected} actual={status} revision={revision} error code {code}{persistence} error message {message}"
    );
    if status == 200 {
        assert_eq!(value["context"]["companyId"], "company");
        assert_eq!(value["context"]["branchSlug"], "shop");
        assert_eq!(value["context"]["branchId"], "branch-42");
        assert_eq!(value["context"]["userId"], "fixture-a");
        assert_eq!(value["context"]["assignmentId"], "finance-fixture-a");
        assert_eq!(value["context"]["assignmentVersion"], 4);
        assert_eq!(value["context"]["revision"], 7);
        value["data"].clone()
    } else {
        value["error"]["code"].clone()
    }
}

async fn seed(p: &review::Prepared) {
    sqlx::raw_sql(r#"
        UPDATE assignments SET role='sales_operator',modules_json='["sales","ecommerce"]',version=4 WHERE id='finance-fixture-a';
        UPDATE active_work_contexts SET assignment_version=4 WHERE assignment_id='finance-fixture-a';
        INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy,version)
        VALUES('company','fixture-a','local:fixture-a','active','local',1);
        INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at)
        SELECT 'company',id,1,'active',0,9000000000000,1,'Reviewed synthetic purchase','Synthetic evidence',0
        FROM (VALUES('sales'),('sales-ecommerce')) packages(id);
        INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
        SELECT package_id||'-grant',company_id,package_id,'fixture-a',package_id||'-request',NULL,
            jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
        FROM company_package_grants WHERE company_id='company' AND package_id IN ('sales','sales-ecommerce');
        INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)
        VALUES('branch-42','branch','shop','Shop','company','company','branch-42','active');
        INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,status,created_at,updated_at)
        SELECT 'ec-'||n,'chart','company','EC-'||n,'Account '||n,category,'THB','active',0,0
        FROM (VALUES('1','asset'),('2','liability'),('3','revenue'),('4','asset'),('5','liability'),('6','expense'),('7','asset'),('8','liability'),('9','asset')) a(n,category);
        INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id)
        VALUES('company','chart','THB','ec-1','ec-2','ec-3','ec-4','ec-5','ec-6','ec-7','ec-8','ec-9');
        INSERT INTO finance_parties(id,company_id,kind,code,name,currency,payment_terms_days,credit_limit_minor,status,version,created_at,updated_at)
        VALUES('buyer','company','customer','BUY','Buyer','THB',30,0,'active',1,0,0);
        INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status)
        VALUES('wh','company','branch-42','WH','Warehouse','active');
        INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version,tracking_mode,item_type)
        VALUES('product','company','SKU','Product','each',12500,0,'active',1,'none','stock');
        INSERT INTO ecommerce_channels(id,company_id,name,channel_type,configuration_json,status,created_by,reviewed_by,version,created_at,updated_at)
        VALUES('web','company','Shop','web','{}','active','fixture-a','fixture-b',2,100,200);
        INSERT INTO ecommerce_listings(id,channel_id,product_id,title,currency,price_minor,status,created_by,reviewed_by,version,created_at,updated_at)
        VALUES('listing','web','product','Product','THB',12500,'published','fixture-a','fixture-b',2,100,200);
    "#).execute(p.pool.raw()).await.unwrap();
}

#[tokio::test]
async fn authenticated_cart_checkout_commits_one_order_and_rechecks_authority_on_replay() {
    review::account::with_system(checkout_flow).await;
}

async fn checkout_flow(system: review::account::System) {
    let p = review::setup_with_finance(system, false).await;
    seed(&p).await;
    let app = routes(&p);
    let create = json!({"entity":"cart","channelId":"web","partyId":"buyer","warehouseId":"wh","currency":"THB"});
    let cart = request(&app, &p, "", Some(("cart-create-001", &create)), 200).await;
    let id = cart["id"].as_str().unwrap();
    assert_eq!(cart["version"], 1);
    let line = json!({"entity":"cart-line","cartId":id,"listingId":"listing","listingVersion":2,"expectedVersion":1,"quantity":"2"});
    let added = request(&app, &p, "", Some(("cart-line-001", &line)), 200).await;
    assert_eq!(added["version"], 2);
    let path = format!("/carts/{id}");
    let open = request(&app, &p, &path, None, 200).await;
    assert_eq!(open["branchId"], "branch-42");
    assert_eq!(open["status"], "open");
    assert_eq!(open["lines"][0]["quantityMilli"], 2000);
    let checkout = json!({"entity":"checkout","cartId":id,"expectedVersion":2,"orderDate":"2026-01-02","dueDate":"2026-01-09"});
    let key = "checkout-001";
    assert_eq!(
        request_with_revision(&app, &p, "", Some((key, &checkout)), 409, "6").await,
        "WORK_CONTEXT_CHANGED"
    );
    assert_eq!(request(&app, &p, &path, None, 200).await, open);
    let submitted = request(&app, &p, "", Some((key, &checkout)), 200).await;
    assert_eq!(submitted["status"], "submitted");
    assert_eq!(
        request(&app, &p, "", Some((key, &checkout)), 200).await,
        submitted
    );
    let mut collision = checkout.clone();
    collision["dueDate"] = "2026-01-10".into();
    assert_eq!(
        request(&app, &p, "", Some((key, &collision)), 409).await,
        "IDEMPOTENCY_CONFLICT"
    );
    let saved = request(&app, &p, &path, None, 200).await;
    assert_eq!(saved["status"], "checked_out");
    assert_eq!(saved["version"], 3);
    assert_eq!(saved["lines"], open["lines"]);
    let checkout_id = submitted["id"].as_str().unwrap();
    let detail = request(&app, &p, &format!("?id={checkout_id}"), None, 200).await;
    let order = &detail["order"]["order"];
    assert_eq!(detail["checkout"]["cart_id"], id);
    assert_eq!(detail["checkout"]["cart_version"], 2);
    assert_eq!(detail["checkout"]["sales_order_id"], order["id"]);
    assert_eq!(detail["checkout"]["sales_order_version"], order["version"]);
    assert_eq!(order["version"], 2);
    assert_eq!(order["state"], "submitted");
    assert_eq!(order["company_id"], "company");
    assert_eq!(order["created_by"], "fixture-a");
    assert_eq!(order["subtotal_minor"], 25000);
    assert_eq!(order["due_date"], "2026-01-09");
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM commerce_orders WHERE company_id='company' AND kind='sales'",
    )
    .fetch_one(p.pool.raw())
    .await
    .unwrap();
    assert_eq!(count, 1);
    sqlx::query("UPDATE assignments SET version=version+1 WHERE id='finance-fixture-a'")
        .execute(p.pool.raw())
        .await
        .unwrap();
    assert_eq!(
        request(&app, &p, "", Some((key, &checkout)), 409).await,
        "WORK_ROLE_UNAVAILABLE"
    );
}

async fn cart_count(p: &review::Prepared) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM ecommerce_carts WHERE company_id='company'")
        .fetch_one(p.pool.raw())
        .await
        .unwrap()
}

async fn denied_create(p: &review::Prepared, app: &Router, key: &str, code: &str) {
    let create = json!({"entity":"cart","channelId":"web","partyId":"buyer","warehouseId":"wh","currency":"THB"});
    assert_eq!(request(app, p, "", Some((key, &create)), 403).await, code);
    assert_eq!(cart_count(p).await, 0);
}

#[tokio::test]
async fn cart_create_denied_without_sales_ecommerce_package() {
    if ensure_enforced("cart_create_denied_without_sales_ecommerce_package") {
        return;
    }
    review::account::with_system(missing_package_flow).await;
}

const ENFORCEMENT_REEXEC_ENV: &str = "ERPX_ECOMMERCE_ENFORCEMENT_REEXEC";

fn ensure_enforced(test: &str) -> bool {
    let enforced = std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT").as_deref() == Ok("enforced")
        && std::env::var("ERPX_ENVIRONMENT").as_deref() == Ok("local");
    if std::env::var(ENFORCEMENT_REEXEC_ENV).as_deref() == Ok(test) {
        assert!(
            enforced,
            "ecommerce enforcement re-exec child missing enforced local environment"
        );
        assert!(
            std::env::var("ERPX_TEST_ADMIN_URL").is_ok_and(|value| !value.is_empty()),
            "ecommerce enforcement re-exec child requires ERPX_TEST_ADMIN_URL"
        );
        return false;
    }
    if enforced {
        assert!(
            std::env::var("ERPX_TEST_ADMIN_URL").is_ok_and(|value| !value.is_empty()),
            "ecommerce enforcement tests require ERPX_TEST_ADMIN_URL"
        );
        return false;
    }
    let mut child = std::process::Command::new(
        std::env::current_exe().expect("ecommerce enforcement test binary path"),
    );
    child.env_clear();
    for name in [
        "PATH",
        "HOME",
        "TMPDIR",
        "ERPX_TEST_ADMIN_URL",
        "ERPX_TEST_PG_BIN",
        "ERPX_CATALOG_TRUST_CONFIG",
        "ERPX_FINANCE_WORKFLOW_MANIFEST",
    ] {
        if let Some(value) = std::env::var_os(name) {
            child.env(name, value);
        }
    }
    let output = child
        .env("ERPX_COMMERCE_PACKAGE_ENFORCEMENT", "enforced")
        .env("ERPX_ENVIRONMENT", "local")
        .env(ENFORCEMENT_REEXEC_ENV, test)
        .args([test, "--exact"])
        .output()
        .expect("ecommerce enforcement child run");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "ecommerce enforcement child {test} failed ({}):\n{stdout}\n{stderr}",
        output.status
    );
    assert!(
        stdout.contains(&format!("test {test} ... ok")),
        "ecommerce enforcement child {test} did not execute:\n{stdout}\n{stderr}"
    );
    assert!(
        stdout.contains("1 passed"),
        "ecommerce enforcement child {test} did not execute:\n{stdout}\n{stderr}"
    );
    true
}

async fn missing_package_flow(system: review::account::System) {
    let p = review::setup_with_finance(system, false).await;
    seed(&p).await;
    sqlx::query(
        "DELETE FROM company_package_grants WHERE company_id='company' AND package_id='sales-ecommerce'",
    )
    .execute(p.pool.raw())
    .await
    .unwrap();
    let app = routes(&p);
    denied_create(&p, &app, "cart-create-missing-package", "PACKAGE_REQUIRED").await;
}

#[tokio::test]
async fn cart_create_denied_for_role_without_commerce_sales() {
    if ensure_enforced("cart_create_denied_for_role_without_commerce_sales") {
        return;
    }
    review::account::with_system(no_sales_role_flow).await;
}

async fn no_sales_role_flow(system: review::account::System) {
    let p = review::setup_with_finance(system, false).await;
    seed(&p).await;
    sqlx::query("UPDATE assignments SET role='purchasing_operator' WHERE id='finance-fixture-a'")
        .execute(p.pool.raw())
        .await
        .unwrap();
    let app = routes(&p);
    denied_create(&p, &app, "cart-create-role-without-sales", "MODULE_UNAVAILABLE").await;
}

#[tokio::test]
async fn cart_create_denied_when_assignment_excludes_ecommerce() {
    if ensure_enforced("cart_create_denied_when_assignment_excludes_ecommerce") {
        return;
    }
    review::account::with_system(no_module_flow).await;
}

async fn no_module_flow(system: review::account::System) {
    let p = review::setup_with_finance(system, false).await;
    seed(&p).await;
    sqlx::query(r#"UPDATE assignments SET modules_json='["sales"]' WHERE id='finance-fixture-a'"#)
        .execute(p.pool.raw())
        .await
        .unwrap();
    let app = routes(&p);
    denied_create(&p, &app, "cart-create-no-ecommerce-module", "MODULE_UNAVAILABLE").await;
}
