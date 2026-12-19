#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_platform_composition::rfq_bind::{
    RfqNoticeAdapter, rfq_actor_of, rfq_enforcement_mode, rfq_evidence_port,
};
use erpx_platform_runtime_server::public::postgres::{
    MigrationTrack, PgUnitOfWork, load_migrations, migrate_database,
};
use erpx_procurement_server::public::native_r3_rfq::{
    RfqActor, RfqHttpBackend, RfqHttpTarget, pg_rfq_http_backend_with_staging, rfq_router,
};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

fn hdrs(permissions: &str, key: Option<&str>) -> Vec<(String, String)> {
    let mut headers = vec![
        ("origin".to_owned(), "https://acme.example.test".to_owned()),
        ("x-erpx-context-user".to_owned(), "maker".to_owned()),
        ("x-erpx-context-company".to_owned(), "company".to_owned()),
        (
            "x-erpx-context-assignment".to_owned(),
            "assignment-a".to_owned(),
        ),
        ("x-erpx-context-revision".to_owned(), "1".to_owned()),
        (
            "x-erpx-context-assignment-version".to_owned(),
            "1".to_owned(),
        ),
        (
            "x-erpx-context-permissions".to_owned(),
            permissions.to_owned(),
        ),
        (
            "x-erpx-context-expires-at".to_owned(),
            "9000000000000".to_owned(),
        ),
        ("x-erpx-context-branch-id".to_owned(), "branch".to_owned()),
        ("x-erpx-context-department-id".to_owned(), "-".to_owned()),
    ];
    if let Some(key) = key {
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
    }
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

fn router(pool: erpx_platform_runtime_server::public::postgres::DatabasePool) -> axum::Router {
    let backend: Arc<dyn RfqHttpBackend> = Arc::new(pg_rfq_http_backend_with_staging(
        PgUnitOfWork::new(pool),
        rfq_actor_of,
        None,
        rfq_enforcement_mode().expect("rfq enforcement mode"),
        Some(Arc::new(|actor: &RfqActor| rfq_evidence_port(actor))),
        Some(Arc::new(RfqNoticeAdapter)),
    ));
    rfq_router(vec![RfqHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend,
    }])
    .unwrap()
}

fn migration_root() -> std::path::PathBuf {
    let mut dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    loop {
        let candidate = dir.join("migrations/postgres");
        if dir.join("migrations").exists() && candidate.is_dir() {
            return candidate;
        }
        if !dir.pop() {
            panic!(
                "workspace migrations/postgres not found from {}",
                env!("CARGO_MANIFEST_DIR")
            );
        }
    }
}

async fn seed(pool: &erpx_platform_runtime_server::public::postgres::DatabasePool) {
    let root = migration_root();
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
         ('company','company','company','Company',NULL,'company','company','active',1),\
         ('branch','branch','branch','Branch','company','company','branch','active',1);\
         INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
         ('chart-1','company','Main chart','THB','fixture',0,0);\
         INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,status,created_at,updated_at) VALUES \
         ('clearing','chart-1','company','1100','Goods receipt clearing','asset','THB','active',0,0),\
         ('inventory-acc','chart-1','company','1200','Inventory','asset','THB','active',0,0),\
         ('payable','chart-1','company','2100','Accounts payable','liability','THB','active',0,0),\
         ('tax-acc','chart-1','company','2200','Input tax','asset','THB','active',0,0),\
         ('receivable','chart-1','company','1101','Accounts receivable','asset','THB','active',0,0),\
         ('revenue','chart-1','company','4000','Revenue','revenue','THB','active',0,0),\
         ('cogs','chart-1','company','5000','COGS','expense','THB','active',0,0),\
         ('output-tax','chart-1','company','2201','Output tax','liability','THB','active',0,0),\
         ('cash','chart-1','company','1000','Cash','asset','THB','active',0,0);\
         INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) VALUES \
         ('company','chart-1','THB','receivable','payable','revenue','inventory-acc','clearing','cogs','tax-acc','output-tax','cash');\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES \
         ('warehouse','company','branch','W1','Warehouse','active',1);\
         INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version) VALUES \
         ('product','company','P1','Live product','each',100,700,'active',1);\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
         ('*','buyer','Buyer',true,1,'active');\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
         ('*','buyer',1,'[\"commerce.read\",\"commerce.purchase\"]','[]','[\"holding\",\"branch\"]','system',0);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
         ('assignment-a','maker','buyer','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn create_body(title: &str) -> String {
    serde_json::json!({
        "title": title,
        "warehouseId": "warehouse",
        "neededDate": "2027-02-01",
        "demandEvidence": "Demand from facilities team",
        "lines": [{"productId": "product", "quantity": "12.5"}]
    })
    .to_string()
}

#[tokio::test]
async fn supply_live_rfq_create_replay_reread_and_denied_role() {
    fixture::with_database(3, |pool| async move {
        seed(&pool).await;
        let addr = serve(router(pool.clone())).await;
        let allowed = "commerce.read,commerce.purchase";
        let body = create_body("Live chairs quote");

        let mut ch = hdrs(allowed, Some("supply-live-create-1"));
        ch.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/procurement-rfqs",
            ch.clone(),
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let id = created["data"]["id"].as_str().expect("rfq id").to_owned();
        assert_eq!(id, "rfq-supply-live-create-1", "{created}");
        assert_eq!(created["data"]["version"], 1, "{created}");

        let (status, replayed) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/procurement-rfqs",
            ch,
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"]["id"], id, "{replayed}");
        assert_eq!(replayed["data"]["version"], 1, "{replayed}");

        let db = pool.raw();
        let row: (String, String, String, String, String, String, i64, String) =
            sqlx::query_as(
                "SELECT id,branch_id,warehouse_id,currency,title,status,version,created_by \
                 FROM procurement_rfqs WHERE id=$1 AND company_id='company'",
            )
            .bind(&id)
            .fetch_one(db)
            .await
            .unwrap();
        assert_eq!(
            row,
            (
                id.clone(),
                "branch".into(),
                "warehouse".into(),
                "THB".into(),
                "Live chairs quote".into(),
                "collecting".into(),
                1,
                "maker".into(),
            )
        );
        let retained: (i64, i64, i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT \
             (SELECT count(*) FROM procurement_rfqs WHERE company_id='company'),\
             (SELECT count(*) FROM procurement_rfq_lines WHERE rfq_id=$1),\
             (SELECT count(*) FROM procurement_rfq_events WHERE rfq_id=$1),\
             (SELECT count(*) FROM command_receipts WHERE command_id='supply-live-create-1'),\
             (SELECT count(*) FROM audit_events WHERE command_id='supply-live-create-1'),\
             (SELECT count(*) FROM outbox_events WHERE command_id='supply-live-create-1'),\
             (SELECT count(*) FROM staff_notifications WHERE record_id=$1)",
        )
        .bind(&id)
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(retained, (1, 1, 1, 1, 1, 1, 1));

        let (status, detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/procurement-rfqs/{id}"),
            hdrs(allowed, None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["rfq"]["id"], id, "{detail}");
        assert_eq!(detail["data"]["rfq"]["title"], "Live chairs quote", "{detail}");
        assert_eq!(detail["data"]["rfq"]["status"], "collecting", "{detail}");
        assert_eq!(detail["data"]["rfq"]["currency"], "THB", "{detail}");
        assert_eq!(detail["data"]["rfq"]["version"], 1, "{detail}");
        let lines = detail["data"]["lines"].as_array().expect("rfq lines");
        assert_eq!(lines.len(), 1, "{detail}");
        assert_eq!(lines[0]["product_id"], "product", "{detail}");
        assert_eq!(lines[0]["quantity_milli"], 12500, "{detail}");

        let (status, list) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/procurement-rfqs",
            hdrs(allowed, None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{list}");
        let rfqs = list["data"]["rfqs"].as_array().expect("rfq items");
        assert!(
            rfqs.iter().any(|row| row["id"] == id && row["title"] == "Live chairs quote"),
            "{list}"
        );

        let mut dh = hdrs("commerce.read", Some("supply-live-denied-1"));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, denied) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/procurement-rfqs",
            dh,
            Some(create_body("Denied chairs quote")),
        )
        .await;
        assert_eq!(status, 403, "{denied}");

        let after: (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT \
             (SELECT count(*)::bigint FROM procurement_rfqs WHERE company_id='company'),\
             (SELECT count(*)::bigint FROM procurement_rfq_lines WHERE rfq_id=$1),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id IN ('supply-live-create-1','supply-live-denied-1')),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id='supply-live-denied-1'),\
             (SELECT count(*)::bigint FROM staff_notifications WHERE record_id='rfq-supply-live-denied-1')",
        )
        .bind(&id)
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(after, (1, 1, 1, 0, 0));

        let (status, detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/procurement-rfqs/{id}"),
            hdrs(allowed, None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["rfq"]["id"], id, "{detail}");
        assert_eq!(detail["data"]["rfq"]["version"], 1, "{detail}");
    })
    .await;
}
