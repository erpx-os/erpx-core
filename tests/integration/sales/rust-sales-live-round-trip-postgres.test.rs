#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_commerce_server::public::order_http::{
    commerce_order_http_router, CommerceOrderHttpTarget,
};
use erpx_platform_composition::commerce::{
    CommerceBackend, CommerceConfiguration, CommerceService,
};
use erpx_platform_composition::finance_journal_detail_http::FinanceJournalReadScopeHeaders;
use erpx_platform_composition::sales::{SalesBackend, SalesConfiguration, SalesService};
use erpx_sales_server::public::sales_price_lists_http::{
    PriceListHttpTarget, sales_price_lists_router,
};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

fn hdrs(
    token: &str,
    assignment: &str,
    assignment_version: &str,
    key: Option<&str>,
) -> Vec<(String, String)> {
    let mut headers = vec![
        ("origin".to_owned(), "https://acme.example.test".to_owned()),
        (
            "cookie".to_owned(),
            format!("__Host-erpx-product={token}"),
        ),
        ("x-erpx-context-company".to_owned(), "company".to_owned()),
        (
            "x-erpx-context-assignment".to_owned(),
            assignment.to_owned(),
        ),
        ("x-erpx-context-revision".to_owned(), "7".to_owned()),
        (
            "x-erpx-context-assignment-version".to_owned(),
            assignment_version.to_owned(),
        ),
    ];
    if let Some(key) = key {
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
    }
    headers
}

fn jhdrs(
    token: &str,
    assignment: &str,
    assignment_version: &str,
    key: &str,
) -> Vec<(String, String)> {
    let mut headers = hdrs(token, assignment, assignment_version, Some(key));
    headers.push((
        "content-type".to_owned(),
        "application/json".to_owned(),
    ));
    headers
}

fn exchange(
    addr: std::net::SocketAddr,
    method: &str,
    path: &str,
    headers: Vec<(String, String)>,
    body: Option<String>,
) -> (u16, serde_json::Value) {
    let mut stream = TcpStream::connect(addr).expect("connect test server");
    stream
        .set_read_timeout(Some(Duration::from_secs(120)))
        .expect("read timeout");
    stream
        .set_write_timeout(Some(Duration::from_secs(120)))
        .expect("write timeout");
    let mut req = format!("{method} {path} HTTP/1.1\r\nhost: acme.example.test\r\n");
    for (name, value) in &headers {
        if !name.eq_ignore_ascii_case("host") {
            req.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    if let Some(body) = &body {
        req.push_str(&format!("content-length: {}\r\n", body.len()));
    }
    req.push_str("connection: close\r\n\r\n");
    if let Some(body) = &body {
        req.push_str(body);
    }
    stream.write_all(req.as_bytes()).expect("write request");
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).expect("read response");
    let text = String::from_utf8(raw).expect("response utf8");
    let (head, reply) = text.split_once("\r\n\r\n").expect("response head");
    let status: u16 = head
        .split_whitespace()
        .nth(1)
        .and_then(|token| token.parse().ok())
        .expect("response status");
    let value: serde_json::Value =
        serde_json::from_str(reply).unwrap_or_else(|_| panic!("response json: {reply}"));
    (status, value)
}

async fn call(
    addr: std::net::SocketAddr,
    method: &str,
    path: &str,
    headers: Vec<(String, String)>,
    body: Option<String>,
) -> (u16, serde_json::Value) {
    let method = method.to_owned();
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || exchange(addr, &method, &path, headers, body))
        .await
        .expect("http exchange task")
}

async fn serve(app: axum::Router) -> std::net::SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind test server");
    let addr = listener.local_addr().expect("test server addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    addr
}

fn router(p: &review::Prepared) -> axum::Router {
    let service = SalesService::new(
        p.authorizer.clone(),
        SalesConfiguration::new(
            erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
            erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
        ),
        p.system.scenario.clock.clone(),
    );
    let backend = Arc::new(SalesBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FinanceJournalReadScopeHeaders),
        Arc::new(service),
    ));
    sales_price_lists_router(vec![PriceListHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend,
    }])
    .unwrap()
}

async fn grant(p: &review::Prepared, revision: i64, permissions: &[&str], version: i64) {
    let pool = p.system.holdings[0].raw();
    sqlx::query(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_finance_review',$2,$1::jsonb,'[]','[\"holding\",\"branch\"]','fixture',0)",
    )
    .bind(serde_json::to_string(&permissions).unwrap())
    .bind(revision)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE iam_roles SET published_revision=$1 WHERE company_id='*' AND id='custom_finance_review'",
    )
    .bind(revision)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE assignments SET modules_json='[\"finance\",\"sales\"]',version=$1 WHERE id='finance-fixture-a'",
    )
    .bind(version)
    .execute(pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "UPDATE assignments SET modules_json='[\"finance\",\"sales\"]' WHERE id='finance-fixture-b'",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE active_work_contexts SET assignment_version=$1 WHERE assignment_id='finance-fixture-a'",
    )
    .bind(version)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed(p: &review::Prepared) {
    sqlx::raw_sql(
        "INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) \
         VALUES('company','chart','THB','cash','cash','sales','cash','cash','cash','cash','cash','cash') ON CONFLICT DO NOTHING;\
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,payment_terms_days,credit_limit_minor,status,version,created_at,updated_at) \
         VALUES('customer','company','customer','C1','Live Customer','THB',30,0,'active',1,1,1) ON CONFLICT DO NOTHING;\
         INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version) \
         VALUES('product-1','company','P1','Live product one','each',10000,700,'active',3),\
         ('product-2','company','P2','Live product two','each',20000,700,'active',3) ON CONFLICT DO NOTHING",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

fn pricing(name: &str, first: &str, second: &str, expected_version: Option<i64>) -> String {
    let mut value = serde_json::json!({
        "name": name,
        "currency": "THB",
        "customerId": "customer",
        "validFrom": "2026-11-01",
        "validUntil": "2026-11-30",
        "maxAutoDiscountBps": 500,
        "items": [
            {"productId": "product-1", "price": first, "taxBps": 700},
            {"productId": "product-2", "price": second, "taxBps": 700}
        ]
    });
    if let Some(expected_version) = expected_version {
        value["expectedVersion"] = serde_json::json!(expected_version);
    }
    value.to_string()
}

fn decide(expected_version: i64) -> String {
    serde_json::json!({
        "expectedVersion": expected_version,
        "action": "activate",
        "reason": "Independent pricing review"
    })
    .to_string()
}

#[tokio::test]
async fn sales_live_price_list_round_trip_and_denied_role() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "commerce.read",
                "commerce.sales",
                "commerce.approve",
                "module.sales.read",
                "module.finance.read",
            ],
            4,
        )
        .await;
        seed(&p).await;
        let addr = serve(router(&p)).await;
        let pool = p.system.holdings[0].raw();
        let maker = p.maker_token.expose();
        let reviewer = p.reviewer_token.expose();

        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/sales/pricing",
            jhdrs(maker, "finance-fixture-a", "4", "sales-live-create-1"),
            Some(pricing("Live pricing", "100.00", "200.00", None)),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let id = created["data"]["id"].as_str().expect("price list id").to_owned();
        assert_eq!(id, "price-list-sales-live-create-1", "{created}");
        assert_eq!(created["data"]["status"], "draft", "{created}");
        assert_eq!(created["data"]["version"], 1, "{created}");
        assert_eq!(created["context"]["userId"], "fixture-a", "{created}");
        assert_eq!(created["context"]["companyId"], "company", "{created}");
        assert_eq!(
            created["context"]["assignmentId"], "finance-fixture-a",
            "{created}"
        );
        assert_eq!(
            created["context"]["assignmentScopeKind"], "holding",
            "{created}"
        );

        let row: (String, String, Option<String>, String, i64, String, String) = sqlx::query_as(
            "SELECT name,currency,customer_id,status,version,created_by,prepared_by \
             FROM sales_price_lists WHERE id=$1 AND company_id='company'",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            row,
            (
                "Live pricing".into(),
                "THB".into(),
                Some("customer".into()),
                "draft".into(),
                1,
                "fixture-a".into(),
                "fixture-a".into(),
            )
        );
        let items: Vec<(String, i64, i64, i64)> = sqlx::query_as(
            "SELECT product_id,price_minor,tax_bps,ordinal FROM sales_price_list_items \
             WHERE price_list_id=$1 ORDER BY ordinal",
        )
        .bind(&id)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(
            items,
            vec![
                ("product-1".into(), 10_000, 700, 0),
                ("product-2".into(), 20_000, 700, 1)
            ]
        );

        let (status, replayed) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/sales/pricing",
            jhdrs(maker, "finance-fixture-a", "4", "sales-live-create-1"),
            Some(pricing("Live pricing", "100.00", "200.00", None)),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"]["id"], id, "{replayed}");
        assert_eq!(replayed["data"]["status"], "draft", "{replayed}");
        assert_eq!(replayed["data"]["version"], 1, "{replayed}");
        let retained: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM command_receipts WHERE command_id='sales-live-create-1'),\
             (SELECT count(*) FROM audit_events WHERE command_id='sales-live-create-1'),\
             (SELECT count(*) FROM outbox_events WHERE command_id='sales-live-create-1')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(retained, (1, 1, 1));

        let (status, updated) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/sales/pricing/{id}/edit"),
            jhdrs(maker, "finance-fixture-a", "4", "sales-live-update-1"),
            Some(pricing(
                "Updated live pricing",
                "110.00",
                "210.00",
                Some(1),
            )),
        )
        .await;
        assert_eq!(status, 200, "{updated}");
        assert_eq!(updated["data"]["id"], id, "{updated}");
        assert_eq!(updated["data"]["status"], "draft", "{updated}");
        assert_eq!(updated["data"]["version"], 2, "{updated}");

        let row: (String, i64, String) = sqlx::query_as(
            "SELECT name,version,prepared_by FROM sales_price_lists WHERE id=$1",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(row, ("Updated live pricing".into(), 2, "fixture-a".into()));
        let items: Vec<(String, i64, i64, i64)> = sqlx::query_as(
            "SELECT product_id,price_minor,tax_bps,ordinal FROM sales_price_list_items \
             WHERE price_list_id=$1 ORDER BY ordinal",
        )
        .bind(&id)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(
            items,
            vec![
                ("product-1".into(), 11_000, 700, 0),
                ("product-2".into(), 21_000, 700, 1)
            ]
        );
        let item_ids: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM sales_price_list_items WHERE price_list_id=$1 ORDER BY ordinal",
        )
        .bind(&id)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(
            item_ids,
            vec![format!("{id}-v2-item-0"), format!("{id}-v2-item-1")]
        );

        let (status, stale) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/sales/pricing/{id}/edit"),
            jhdrs(maker, "finance-fixture-a", "4", "sales-live-stale-1"),
            Some(pricing("Stale live pricing", "120.00", "220.00", Some(1))),
        )
        .await;
        assert_eq!(status, 409, "{stale}");
        assert_eq!(stale["error"]["code"], "PRICE_LIST_CHANGED", "{stale}");

        let reloaded: (String, i64, String) = sqlx::query_as(
            "SELECT name,version,prepared_by FROM sales_price_lists WHERE id=$1",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            reloaded,
            ("Updated live pricing".into(), 2, "fixture-a".into())
        );
        let reloaded_items: Vec<(String, i64, i64, i64)> = sqlx::query_as(
            "SELECT product_id,price_minor,tax_bps,ordinal FROM sales_price_list_items \
             WHERE price_list_id=$1 ORDER BY ordinal",
        )
        .bind(&id)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(
            reloaded_items,
            vec![
                ("product-1".into(), 11_000, 700, 0),
                ("product-2".into(), 21_000, 700, 1)
            ]
        );
        let retained: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM command_receipts WHERE command_id='sales-live-stale-1'),\
             (SELECT count(*) FROM audit_events WHERE command_id='sales-live-stale-1'),\
             (SELECT count(*) FROM outbox_events WHERE command_id='sales-live-stale-1')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(retained, (0, 0, 0));

        let (status, self_decided) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/sales/pricing/{id}"),
            jhdrs(maker, "finance-fixture-a", "4", "sales-live-self-activate-1"),
            Some(decide(2)),
        )
        .await;
        assert_eq!(status, 403, "{self_decided}");
        assert_eq!(
            self_decided["error"]["code"], "INDEPENDENT_PRICING_APPROVER_REQUIRED",
            "{self_decided}"
        );

        let (status, activated) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/sales/pricing/{id}"),
            jhdrs(reviewer, "finance-fixture-b", "3", "sales-live-activate-1"),
            Some(decide(2)),
        )
        .await;
        assert_eq!(status, 200, "{activated}");
        assert_eq!(activated["data"]["id"], id, "{activated}");
        assert_eq!(activated["data"]["status"], "active", "{activated}");
        assert_eq!(activated["data"]["version"], 3, "{activated}");
        assert_eq!(activated["context"]["userId"], "fixture-b", "{activated}");
        assert_eq!(
            activated["context"]["assignmentId"], "finance-fixture-b",
            "{activated}"
        );

        let row: (String, i64, Option<String>, Option<String>, String) = sqlx::query_as(
            "SELECT status,version,approved_by,approval_reason,prepared_by \
             FROM sales_price_lists WHERE id=$1",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            row,
            (
                "active".into(),
                3,
                Some("fixture-b".into()),
                Some("Independent pricing review".into()),
                "fixture-a".into(),
            )
        );
        let activated_at: Option<i64> = sqlx::query_scalar(
            "SELECT activated_at FROM sales_price_lists WHERE id=$1",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert!(activated_at.is_some(), "{activated_at:?}");

        let (status, replayed) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/sales/pricing/{id}"),
            jhdrs(reviewer, "finance-fixture-b", "3", "sales-live-activate-1"),
            Some(decide(2)),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"]["status"], "active", "{replayed}");
        assert_eq!(replayed["data"]["version"], 3, "{replayed}");

        let (status, locked) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/sales/pricing/{id}/edit"),
            jhdrs(maker, "finance-fixture-a", "4", "sales-live-locked-1"),
            Some(pricing("Locked live pricing", "130.00", "230.00", Some(3))),
        )
        .await;
        assert_eq!(status, 409, "{locked}");
        assert_eq!(locked["error"]["code"], "PRICE_LIST_LOCKED", "{locked}");

        let retained: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM command_receipts WHERE command_id IN ('sales-live-create-1','sales-live-update-1','sales-live-activate-1')),\
             (SELECT count(*) FROM audit_events WHERE command_id IN ('sales-live-create-1','sales-live-update-1','sales-live-activate-1')),\
             (SELECT count(*) FROM outbox_events WHERE command_id IN ('sales-live-create-1','sales-live-update-1','sales-live-activate-1'))",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(retained, (3, 3, 3));
        let retained: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM command_receipts WHERE command_id IN ('sales-live-stale-1','sales-live-self-activate-1','sales-live-locked-1')),\
             (SELECT count(*) FROM audit_events WHERE command_id IN ('sales-live-stale-1','sales-live-self-activate-1','sales-live-locked-1')),\
             (SELECT count(*) FROM outbox_events WHERE command_id IN ('sales-live-stale-1','sales-live-self-activate-1','sales-live-locked-1'))",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(retained, (0, 0, 0));

        sqlx::raw_sql(
            "INSERT INTO sales_price_lists(id,company_id,name,currency,customer_id,valid_from,valid_until,max_auto_discount_bps,status,version,created_by,prepared_by,approved_by,approval_reason,activated_at,created_at,updated_at) \
             VALUES('foreign-price-list-1','other-company','Foreign pricing','THB',NULL,'2026-11-01','2026-11-30',500,'draft',1,'foreign-maker','foreign-maker',NULL,NULL,NULL,1,1),\
             ('price-list-sales-live-foreign-create','other-company','Foreign create pricing','THB',NULL,'2026-11-01','2026-11-30',500,'draft',1,'foreign-maker','foreign-maker',NULL,NULL,NULL,1,1);\
             INSERT INTO sales_price_list_items(id,price_list_id,product_id,price_minor,tax_bps,ordinal) \
             VALUES('foreign-price-list-1-item-0','foreign-price-list-1','product-1',9900,700,0),\
             ('price-list-sales-live-foreign-create-item-0','price-list-sales-live-foreign-create','product-2',8800,700,0)",
        )
        .execute(pool)
        .await
        .unwrap();

        let (status, foreign_create) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/sales/pricing",
            jhdrs(maker, "finance-fixture-a", "4", "sales-live-foreign-create"),
            Some(pricing("Foreign takeover", "1.00", "2.00", None)),
        )
        .await;
        assert_eq!(status, 409, "{foreign_create}");
        assert_eq!(
            foreign_create["error"]["code"], "IDEMPOTENCY_CONFLICT",
            "{foreign_create}"
        );

        let (status, foreign_update) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/sales/pricing/foreign-price-list-1/edit",
            jhdrs(maker, "finance-fixture-a", "4", "sales-live-foreign-update"),
            Some(pricing("Foreign takeover", "1.00", "2.00", Some(1))),
        )
        .await;
        assert_eq!(status, 404, "{foreign_update}");
        assert_eq!(
            foreign_update["error"]["code"], "PRICE_LIST_NOT_FOUND",
            "{foreign_update}"
        );

        let (status, foreign_decide) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/sales/pricing/foreign-price-list-1",
            jhdrs(
                reviewer,
                "finance-fixture-b",
                "3",
                "sales-live-foreign-activate",
            ),
            Some(decide(1)),
        )
        .await;
        assert_eq!(status, 404, "{foreign_decide}");
        assert_eq!(
            foreign_decide["error"]["code"], "PRICE_LIST_NOT_FOUND",
            "{foreign_decide}"
        );

        let foreign: (String, String, String, i64, String) = sqlx::query_as(
            "SELECT company_id,name,status,version,prepared_by \
             FROM sales_price_lists WHERE id='foreign-price-list-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            foreign,
            (
                "other-company".into(),
                "Foreign pricing".into(),
                "draft".into(),
                1,
                "foreign-maker".into(),
            )
        );
        let foreign_items: Vec<(String, i64, i64, i64)> = sqlx::query_as(
            "SELECT product_id,price_minor,tax_bps,ordinal FROM sales_price_list_items \
             WHERE price_list_id='foreign-price-list-1' ORDER BY ordinal",
        )
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(foreign_items, vec![("product-1".into(), 9900, 700, 0)]);
        let foreign_create_row: (String, String, i64) = sqlx::query_as(
            "SELECT company_id,name,version \
             FROM sales_price_lists WHERE id='price-list-sales-live-foreign-create'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            foreign_create_row,
            ("other-company".into(), "Foreign create pricing".into(), 1)
        );
        let foreign_create_items: Vec<(String, i64, i64, i64)> = sqlx::query_as(
            "SELECT product_id,price_minor,tax_bps,ordinal FROM sales_price_list_items \
             WHERE price_list_id='price-list-sales-live-foreign-create' ORDER BY ordinal",
        )
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(
            foreign_create_items,
            vec![("product-2".into(), 8800, 700, 0)]
        );
        let retained: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM command_receipts WHERE command_id IN ('sales-live-foreign-create','sales-live-foreign-update','sales-live-foreign-activate')),\
             (SELECT count(*) FROM audit_events WHERE command_id IN ('sales-live-foreign-create','sales-live-foreign-update','sales-live-foreign-activate')),\
             (SELECT count(*) FROM outbox_events WHERE command_id IN ('sales-live-foreign-create','sales-live-foreign-update','sales-live-foreign-activate'))",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(retained, (0, 0, 0));

        let main: (String, String, i64, String, Option<String>) = sqlx::query_as(
            "SELECT name,status,version,prepared_by,approved_by \
             FROM sales_price_lists WHERE id=$1 AND company_id='company'",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            main,
            (
                "Updated live pricing".into(),
                "active".into(),
                3,
                "fixture-a".into(),
                Some("fixture-b".into()),
            )
        );

        grant(
            &p,
            3,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "commerce.read",
                "module.sales.read",
                "module.finance.read",
            ],
            5,
        )
        .await;

        let (status, denied) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/sales/pricing",
            jhdrs(maker, "finance-fixture-a", "5", "sales-live-denied-create"),
            Some(pricing("Denied live pricing", "100.00", "200.00", None)),
        )
        .await;
        assert_eq!(status, 403, "{denied}");

        let (status, denied_update) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/sales/pricing/{id}/edit"),
            jhdrs(maker, "finance-fixture-a", "5", "sales-live-denied-update"),
            Some(pricing("Denied live pricing", "100.00", "200.00", Some(3))),
        )
        .await;
        assert_eq!(status, 403, "{denied_update}");

        let (status, denied_decide) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/sales/pricing/{id}"),
            jhdrs(
                reviewer,
                "finance-fixture-b",
                "3",
                "sales-live-denied-activate",
            ),
            Some(decide(3)),
        )
        .await;
        assert_eq!(status, 403, "{denied_decide}");

        let after: (i64, i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT \
             (SELECT count(*)::bigint FROM sales_price_lists WHERE company_id='company'),\
             (SELECT version::bigint FROM sales_price_lists WHERE id=$1),\
             (SELECT count(*)::bigint FROM sales_price_list_items WHERE price_list_id=$1),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id IN ('sales-live-denied-create','sales-live-denied-update','sales-live-denied-activate')),\
             (SELECT count(*)::bigint FROM audit_events WHERE command_id IN ('sales-live-denied-create','sales-live-denied-update','sales-live-denied-activate')),\
             (SELECT count(*)::bigint FROM outbox_events WHERE command_id IN ('sales-live-denied-create','sales-live-denied-update','sales-live-denied-activate'))",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after, (1, 3, 2, 0, 0, 0));
    })
    .await;
}

fn order_router(p: &review::Prepared) -> axum::Router {
    let service = CommerceService::new(
        p.authorizer.clone(),
        CommerceConfiguration::new(
            erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
            erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
        ),
        p.system.scenario.clock.clone(),
    );
    let backend = Arc::new(CommerceBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FinanceJournalReadScopeHeaders),
        Arc::new(service),
    ));
    commerce_order_http_router(vec![CommerceOrderHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend,
    }])
    .unwrap()
}

fn order_body(kind: &str) -> String {
    serde_json::json!({
        "kind": kind,
        "partyId": "customer",
        "warehouseId": "sales-live-warehouse",
        "orderDate": "2026-11-10",
        "dueDate": "2026-11-15",
        "lines": [
            {"productId": "product-1", "quantity": "1", "price": "100", "taxBps": 700},
            {"productId": "product-2", "quantity": "2", "price": "200", "taxBps": 700}
        ]
    })
    .to_string()
}

#[tokio::test]
async fn sales_live_quote_order_round_trip_replay_and_denied_role() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "commerce.read",
                "commerce.sales",
                "commerce.approve",
                "module.sales.read",
                "module.finance.read",
            ],
            4,
        )
        .await;
        seed(&p).await;
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('sales-live-branch','branch','sales-live-branch','Sales live branch','company','company','sales-live-branch','active');\
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES('sales-live-warehouse','company','sales-live-branch','SLW','Sales live warehouse','active',1);\
             INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) VALUES('company','sales',1,'active',0,9000000000000,1,'Synthetic reviewed sales purchase','public synthetic evidence',0);\
             INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) SELECT 'sales-live-sales-origin-grant',company_id,package_id,'fixture-a','synthetic-sales-request',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0 FROM company_package_grants WHERE company_id='company' AND package_id='sales'",
        )
        .execute(p.system.holdings[0].raw())
        .await
        .unwrap();
        let addr = serve(order_router(&p)).await;
        let pool = p.system.holdings[0].raw();
        let maker = p.maker_token.expose();
        let reviewer = p.reviewer_token.expose();

        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/commerce/orders",
            jhdrs(maker, "finance-fixture-a", "4", "sales-live-quote-1"),
            Some(order_body("quote")),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let quote_id = created["data"]["id"]
            .as_str()
            .expect("quote id")
            .to_owned();
        assert!(!quote_id.is_empty(), "{created}");
        assert_eq!(created["data"]["version"], 1, "{created}");

        let row: (String, String, String, String, i64, i64, i64) = sqlx::query_as(
            "SELECT kind,party_id,state,warehouse_id,version,subtotal_minor,tax_minor \
             FROM commerce_orders WHERE id=$1 AND company_id='company'",
        )
        .bind(&quote_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            row,
            (
                "quote".into(),
                "customer".into(),
                "draft".into(),
                "sales-live-warehouse".into(),
                1,
                50_000,
                3_500
            )
        );
        let lines: Vec<(String, i64, i64, i64)> = sqlx::query_as(
            "SELECT product_id,quantity_milli,price_minor,tax_bps \
             FROM commerce_order_lines WHERE order_id=$1 ORDER BY ordinal",
        )
        .bind(&quote_id)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(
            lines,
            vec![
                ("product-1".into(), 1_000, 10_000, 700),
                ("product-2".into(), 2_000, 20_000, 700)
            ]
        );

        let (status, detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/commerce/orders/{quote_id}"),
            hdrs(maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["order"]["id"], quote_id, "{detail}");
        assert_eq!(detail["data"]["order"]["kind"], "quote", "{detail}");
        assert_eq!(detail["data"]["order"]["state"], "draft", "{detail}");
        assert_eq!(
            detail["data"]["order"]["party_id"], "customer",
            "{detail}"
        );
        assert_eq!(detail["data"]["lines"].as_array().map(|v| v.len()), Some(2));
        assert_eq!(
            detail["data"]["lines"][0]["product_id"], "product-1",
            "{detail}"
        );
        assert_eq!(
            detail["data"]["lines"][1]["product_id"], "product-2",
            "{detail}"
        );

        let (status, replayed) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/commerce/orders",
            jhdrs(maker, "finance-fixture-a", "4", "sales-live-quote-1"),
            Some(order_body("quote")),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"]["id"], quote_id, "{replayed}");
        assert_eq!(replayed["data"]["version"], 1, "{replayed}");
        let retained: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM commerce_orders WHERE id=$1),\
             (SELECT count(*) FROM command_receipts WHERE command_id='sales-live-quote-1')",
        )
        .bind(&quote_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(retained, (1, 1));

        let (status, submitted) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/commerce/orders/{quote_id}/transition"),
            jhdrs(maker, "finance-fixture-a", "4", "sales-live-quote-submit-1"),
            Some(
                serde_json::json!({"action": "submit", "expectedVersion": 1})
                    .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{submitted}");
        assert_eq!(submitted["data"]["id"], quote_id, "{submitted}");
        assert_eq!(submitted["data"]["state"], "submitted", "{submitted}");
        assert_eq!(submitted["data"]["version"], 2, "{submitted}");
        assert!(submitted["data"]["salesId"].is_null(), "{submitted}");

        let row: (String, i64) = sqlx::query_as(
            "SELECT state,version FROM commerce_orders WHERE id=$1 AND company_id='company'",
        )
        .bind(&quote_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(row, ("submitted".into(), 2));

        let (status, replayed) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/commerce/orders/{quote_id}/transition"),
            jhdrs(maker, "finance-fixture-a", "4", "sales-live-quote-submit-1"),
            Some(
                serde_json::json!({"action": "submit", "expectedVersion": 1})
                    .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"]["state"], "submitted", "{replayed}");
        assert_eq!(replayed["data"]["version"], 2, "{replayed}");
        let retained: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM commerce_orders WHERE id=$1),\
             (SELECT count(*) FROM command_receipts WHERE command_id='sales-live-quote-submit-1')",
        )
        .bind(&quote_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(retained, (1, 1));

        let (status, self_approved) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/commerce/orders/{quote_id}/transition"),
            jhdrs(maker, "finance-fixture-a", "4", "sales-live-quote-self-approve-1"),
            Some(
                serde_json::json!({"action": "approve", "expectedVersion": 2})
                    .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 403, "{self_approved}");
        assert_eq!(
            self_approved["error"]["code"], "INDEPENDENT_APPROVER_REQUIRED",
            "{self_approved}"
        );
        let retained: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM command_receipts WHERE command_id='sales-live-quote-self-approve-1'),\
             (SELECT count(*) FROM audit_events WHERE command_id='sales-live-quote-self-approve-1'),\
             (SELECT count(*) FROM outbox_events WHERE command_id='sales-live-quote-self-approve-1')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(retained, (0, 0, 0));
        let row: (String, i64) = sqlx::query_as(
            "SELECT state,version FROM commerce_orders WHERE id=$1 AND company_id='company'",
        )
        .bind(&quote_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(row, ("submitted".into(), 2));

        let (status, approved) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/commerce/orders/{quote_id}/transition"),
            jhdrs(reviewer, "finance-fixture-b", "3", "sales-live-quote-approve-1"),
            Some(
                serde_json::json!({"action": "approve", "expectedVersion": 2})
                    .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{approved}");
        assert_eq!(approved["data"]["id"], quote_id, "{approved}");
        assert_eq!(approved["data"]["state"], "confirmed", "{approved}");
        assert_eq!(approved["data"]["version"], 3, "{approved}");
        assert!(approved["data"]["salesId"].is_null(), "{approved}");

        let row: (String, i64, Option<String>) = sqlx::query_as(
            "SELECT state,version,approved_by FROM commerce_orders WHERE id=$1 AND company_id='company'",
        )
        .bind(&quote_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(row, ("confirmed".into(), 3, Some("fixture-b".into())));

        let (status, converted) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/commerce/orders/{quote_id}/transition"),
            jhdrs(maker, "finance-fixture-a", "4", "sales-live-quote-convert-1"),
            Some(
                serde_json::json!({"action": "convert", "expectedVersion": 3})
                    .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{converted}");
        assert_eq!(converted["data"]["id"], quote_id, "{converted}");
        assert_eq!(converted["data"]["state"], "converted", "{converted}");
        assert_eq!(converted["data"]["version"], 4, "{converted}");
        let converted_id = converted["data"]["salesId"]
            .as_str()
            .expect("converted sales id")
            .to_owned();
        assert_eq!(converted_id, "order-sales-live-quote-convert-1", "{converted}");

        let row: (String, i64) = sqlx::query_as(
            "SELECT state,version FROM commerce_orders WHERE id=$1 AND company_id='company'",
        )
        .bind(&quote_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(row, ("converted".into(), 4));
        let row: (String, String, String, String, String, i64, i64, i64) = sqlx::query_as(
            "SELECT kind,party_id,state,warehouse_id,source_id,version,subtotal_minor,tax_minor \
             FROM commerce_orders WHERE id=$1 AND company_id='company'",
        )
        .bind(&converted_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            row,
            (
                "sales".into(),
                "customer".into(),
                "draft".into(),
                "sales-live-warehouse".into(),
                quote_id.clone(),
                1,
                50_000,
                3_500
            )
        );
        let lines: Vec<(String, i64, i64, i64)> = sqlx::query_as(
            "SELECT product_id,quantity_milli,price_minor,tax_bps \
             FROM commerce_order_lines WHERE order_id=$1 ORDER BY ordinal",
        )
        .bind(&converted_id)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(
            lines,
            vec![
                ("product-1".into(), 1_000, 10_000, 700),
                ("product-2".into(), 2_000, 20_000, 700)
            ]
        );

        let (status, detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/commerce/orders/{converted_id}"),
            hdrs(maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["order"]["kind"], "sales", "{detail}");
        assert_eq!(detail["data"]["order"]["state"], "draft", "{detail}");
        assert_eq!(detail["data"]["order"]["source_id"], quote_id, "{detail}");
        assert_eq!(
            detail["data"]["order"]["warehouse_id"], "sales-live-warehouse",
            "{detail}"
        );
        assert_eq!(detail["data"]["lines"].as_array().map(|v| v.len()), Some(2));

        let (status, replayed) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/commerce/orders/{quote_id}/transition"),
            jhdrs(maker, "finance-fixture-a", "4", "sales-live-quote-convert-1"),
            Some(
                serde_json::json!({"action": "convert", "expectedVersion": 3})
                    .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"]["state"], "converted", "{replayed}");
        assert_eq!(replayed["data"]["version"], 4, "{replayed}");
        assert_eq!(replayed["data"]["salesId"], converted_id, "{replayed}");
        let retained: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM commerce_orders WHERE id=$1),\
             (SELECT count(*) FROM commerce_order_lines WHERE order_id=$1),\
             (SELECT count(*) FROM command_receipts WHERE command_id='sales-live-quote-convert-1')",
        )
        .bind(&converted_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(retained, (1, 2, 1));

        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/commerce/orders",
            jhdrs(maker, "finance-fixture-a", "4", "sales-live-order-1"),
            Some(order_body("sales")),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let order_id = created["data"]["id"]
            .as_str()
            .expect("order id")
            .to_owned();
        assert_ne!(order_id, quote_id, "{created}");
        assert_eq!(created["data"]["version"], 1, "{created}");

        let row: (String, String, String, String, i64, i64, i64) = sqlx::query_as(
            "SELECT kind,party_id,state,warehouse_id,version,subtotal_minor,tax_minor \
             FROM commerce_orders WHERE id=$1 AND company_id='company'",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            row,
            (
                "sales".into(),
                "customer".into(),
                "draft".into(),
                "sales-live-warehouse".into(),
                1,
                50_000,
                3_500
            )
        );

        let (status, detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/commerce/orders/{order_id}"),
            hdrs(maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["order"]["id"], order_id, "{detail}");
        assert_eq!(detail["data"]["order"]["kind"], "sales", "{detail}");
        assert_eq!(detail["data"]["order"]["state"], "draft", "{detail}");
        assert_eq!(detail["data"]["lines"].as_array().map(|v| v.len()), Some(2));

        let (status, replayed) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/commerce/orders",
            jhdrs(maker, "finance-fixture-a", "4", "sales-live-order-1"),
            Some(order_body("sales")),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"]["id"], order_id, "{replayed}");
        let retained: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM commerce_orders WHERE id=$1),\
             (SELECT count(*) FROM command_receipts WHERE command_id='sales-live-order-1')",
        )
        .bind(&order_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(retained, (1, 1));

        let (status, foreign) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/other/commerce/orders/{order_id}"),
            hdrs(maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 404, "{foreign}");

        let before: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM commerce_orders WHERE company_id='company'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(before, 3);

        grant(
            &p,
            3,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "commerce.read",
                "module.sales.read",
                "module.finance.read",
            ],
            5,
        )
        .await;

        let (status, denied) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/commerce/orders",
            jhdrs(maker, "finance-fixture-a", "5", "sales-live-denied-quote"),
            Some(order_body("quote")),
        )
        .await;
        assert_eq!(status, 403, "{denied}");

        let (status, denied) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/commerce/orders",
            jhdrs(maker, "finance-fixture-a", "5", "sales-live-denied-order"),
            Some(order_body("sales")),
        )
        .await;
        assert_eq!(status, 403, "{denied}");

        let after: (i64, i64) = sqlx::query_as(
            "SELECT \
             (SELECT count(*)::bigint FROM commerce_orders WHERE company_id='company'),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id IN ('sales-live-denied-quote','sales-live-denied-order'))",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after, (before, 0));
    })
    .await;
}
