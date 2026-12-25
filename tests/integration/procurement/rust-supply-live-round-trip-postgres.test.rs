#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;
#[allow(dead_code)]
#[path = "../../support/rust-account-revocation.rs"]
mod account;
use erpx_commerce_server::public::commerce_masters_backend::{
    CommerceMastersActor, CommerceMastersBackend, CommerceMastersBackendFuture,
    CommerceMastersSessionPort, CommerceMastersSnapshotPort,
    session_required as masters_session_required,
};
use erpx_commerce_server::public::commerce_masters_http::{
    CommerceMastersHttpBackend, CommerceMastersHttpRequest, CommerceMastersHttpTarget,
    commerce_masters_http_router,
};
use erpx_commerce_server::public::commerce_overview_backend::{
    CommerceOverviewActor, CommerceOverviewBackend, CommerceOverviewBackendFuture,
    CommerceOverviewSessionPort, session_required as overview_session_required,
};
use erpx_commerce_server::public::commerce_overview_http::{
    CommerceOverviewHttpBackend, CommerceOverviewHttpRequest, CommerceOverviewHttpTarget,
    commerce_overview_http_router,
};
use erpx_finance_server::public::money_snapshot::{
    MoneySnapshotInput, lock_money_snapshot_sources, prepare_money_snapshot,
};
use erpx_identity_access_server::public::effective_authority::HoldingWorkAuthorizer;
use erpx_platform_composition::commerce_masters::commerce_masters_composed_router;
use erpx_platform_composition::rfq_bind::{
    RfqNoticeAdapter, rfq_actor_of, rfq_enforcement_mode, rfq_evidence_port,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, load_migrations,
    migrate_database,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use erpx_procurement_server::public::native_r3_rfq::{
    RfqActor, RfqHttpBackend, RfqHttpTarget, pg_rfq_http_backend_with_staging, rfq_router,
};
use sqlx::PgConnection;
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

const CTX_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CTX_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CTX_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const CTX_BRANCH: HeaderName = HeaderName::from_static("x-erpx-context-branch-id");
const CTX_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-context-department-id");

fn ctx(headers: &HeaderMap, name: HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

fn ctx_permissions(headers: &HeaderMap) -> Vec<String> {
    ctx(headers, CTX_PERMISSIONS)
        .unwrap_or_default()
        .split(',')
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect()
}

fn ctx_optional(headers: &HeaderMap, name: HeaderName) -> Option<String> {
    ctx(headers, name).filter(|value| !value.is_empty() && value != "-")
}

fn master_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_MASTER_UNAVAILABLE",
        "The Commerce master catalogue is unavailable.",
    )
}

fn snapshot_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => master_unavailable(),
    }
}

struct FixedNow(i64);

impl Clock for FixedNow {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(self.0)
    }
}

fn utc_date(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

struct SupplierMastersSession {
    pool: DatabasePool,
}

impl CommerceMastersSessionPort for SupplierMastersSession {
    fn resolve<'a>(
        &'a self,
        request: CommerceMastersHttpRequest<'a>,
    ) -> CommerceMastersBackendFuture<'a, CommerceMastersActor> {
        let pool = self.pool.clone();
        let headers = request.headers.clone();
        Box::pin(async move {
            let user_id = ctx(&headers, CTX_USER)
                .filter(|value| !value.is_empty())
                .ok_or_else(masters_session_required)?;
            let company_id = ctx(&headers, CTX_COMPANY)
                .filter(|value| !value.is_empty())
                .ok_or_else(masters_session_required)?;
            let permissions = ctx_permissions(&headers);
            let granted = |name: &str| permissions.iter().any(|value| value == name);
            let currency: Option<String> =
                sqlx::query_scalar("SELECT currency FROM commerce_settings WHERE company_id=$1")
                    .bind(&company_id)
                    .fetch_optional(pool.raw())
                    .await
                    .map_err(|_| master_unavailable())?;
            let currency = currency.ok_or_else(master_unavailable)?;
            Ok(CommerceMastersActor {
                company_id,
                user_id,
                branch_id: ctx_optional(&headers, CTX_BRANCH),
                currency,
                stock: granted("inventory.prepare"),
                sales: granted("commerce.sales"),
                purchase: granted("commerce.purchase"),
            })
        })
    }
}

struct SupplierMoneySnapshot;

impl CommerceMastersSnapshotPort for SupplierMoneySnapshot {
    fn snapshot<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a CommerceMastersActor,
        source_type: &'a str,
        source_id: &'a str,
        amount_kind: &'a str,
        amount_minor: i64,
        currency: &'a str,
        now: i64,
    ) -> CommerceMastersBackendFuture<'a, ()> {
        Box::pin(async move {
            let company =
                CompanyId::new(actor.company_id.clone()).map_err(|_| master_unavailable())?;
            lock_money_snapshot_sources(connection)
                .await
                .map_err(snapshot_business)?;
            let prepared = prepare_money_snapshot(
                connection,
                &company,
                MoneySnapshotInput {
                    source_type: source_type.to_owned(),
                    source_id: source_id.to_owned(),
                    amount_kind: amount_kind.to_owned(),
                    transaction_date: utc_date(now),
                    currency: currency.to_owned(),
                    currency_scale: Some(2),
                    amount_units: amount_minor,
                },
                &FixedNow(now),
            )
            .await
            .map_err(snapshot_business)?;
            prepared
                .persist(connection)
                .await
                .map_err(snapshot_business)
                .map(|_| ())
        })
    }
}

struct SupplierOverviewSession;

impl CommerceOverviewSessionPort for SupplierOverviewSession {
    fn resolve<'a>(
        &'a self,
        request: CommerceOverviewHttpRequest<'a>,
    ) -> CommerceOverviewBackendFuture<'a, CommerceOverviewActor> {
        let headers = request.headers.clone();
        Box::pin(async move {
            let _user = ctx(&headers, CTX_USER)
                .filter(|value| !value.is_empty())
                .ok_or_else(overview_session_required)?;
            let company_id = ctx(&headers, CTX_COMPANY)
                .filter(|value| !value.is_empty())
                .ok_or_else(overview_session_required)?;
            let permissions = ctx_permissions(&headers);
            Ok(CommerceOverviewActor {
                company_id,
                branch_id: ctx_optional(&headers, CTX_BRANCH),
                department_id: ctx_optional(&headers, CTX_DEPARTMENT),
                commerce_read: permissions.iter().any(|value| value == "commerce.read"),
                order_kinds: None,
            })
        })
    }
}

fn supplier_router(pool: DatabasePool) -> axum::Router {
    let masters: Arc<dyn CommerceMastersHttpBackend> = Arc::new(CommerceMastersBackend::new(
        pool.clone(),
        Arc::new(SupplierMastersSession { pool: pool.clone() }),
        Arc::new(SupplierMoneySnapshot),
    ));
    let overview: Arc<dyn CommerceOverviewHttpBackend> = Arc::new(CommerceOverviewBackend::new(
        pool.clone(),
        Arc::new(SupplierOverviewSession),
    ));
    commerce_masters_http_router(vec![CommerceMastersHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: masters,
    }])
    .unwrap()
    .merge(
        commerce_overview_http_router(vec![CommerceOverviewHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: overview,
        }])
        .unwrap(),
    )
}

fn supplier_body(payment_terms_days: i64, expected_version: Option<i64>) -> String {
    let mut body = serde_json::json!({
        "kind": "supplier",
        "code": "SUP-9",
        "name": "Acme Supply",
        "paymentTermsDays": payment_terms_days,
        "creditLimit": "2500.50",
        "status": "active",
        "notificationEmail": "ap@acme.co",
        "notificationConsent": "granted"
    });
    if let Some(expected) = expected_version {
        body["expectedVersion"] = serde_json::json!(expected);
    }
    body.to_string()
}

async fn supplier_overview_party(
    addr: std::net::SocketAddr,
    allowed: &str,
    want_id: &str,
) -> serde_json::Value {
    let (status, overview) = call(
        addr,
        "GET",
        "/api/v1/holdings/acme/commerce",
        hdrs(allowed, None),
        None,
    )
    .await;
    assert_eq!(status, 200, "{overview}");
    let parties = overview["data"]["parties"]
        .as_array()
        .expect("commerce parties");
    parties
        .iter()
        .find(|row| row["id"] == want_id)
        .unwrap_or_else(|| panic!("saved supplier in overview: {overview}"))
        .clone()
}

#[tokio::test]
async fn supply_live_supplier_save_replay_reread_and_denied_role() {
    fixture::with_database(3, |pool| async move {
        seed(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO company_currency_scales(company_id,currency,scale,configured_by,configured_at) \
             VALUES('company','THB',2,'fixture',0);\
             INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) \
             VALUES('supply-thb-rate','company','THB','2020-01-01',30,'fixture',10,'fixture rate')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let addr = serve(supplier_router(pool.clone())).await;
        let allowed = "commerce.read,commerce.purchase";
        let key = "supply-live-supplier-1";
        let want_id = format!("parties-{key}");
        let body = supplier_body(45, None);

        let mut ch = hdrs(allowed, Some(key));
        ch.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/commerce/parties",
            ch.clone(),
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        assert_eq!(created["data"]["id"], want_id, "{created}");
        assert_eq!(created["data"]["version"], 1, "{created}");

        let db = pool.raw();
        type PartyRow = (
            String,
            String,
            String,
            String,
            String,
            i64,
            i64,
            String,
            Option<String>,
            String,
            i64,
        );
        let row: PartyRow = sqlx::query_as(
            "SELECT id,kind,code,name,currency,payment_terms_days,credit_limit_minor,status,notification_email,notification_consent,version \
             FROM finance_parties WHERE id=$1 AND company_id='company'",
        )
        .bind(&want_id)
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(
            row,
            (
                want_id.clone(),
                "supplier".into(),
                "SUP-9".into(),
                "Acme Supply".into(),
                "THB".into(),
                45,
                250050,
                "active".into(),
                None,
                "unknown".into(),
                1,
            )
        );

        let party = supplier_overview_party(addr, allowed, &want_id).await;
        assert_eq!(party["kind"], "supplier", "{party}");
        assert_eq!(party["code"], "SUP-9", "{party}");
        assert_eq!(party["name"], "Acme Supply", "{party}");
        assert_eq!(party["currency"], "THB", "{party}");
        assert_eq!(party["payment_terms_days"], 45, "{party}");
        assert_eq!(party["credit_limit_minor"], 250050, "{party}");
        assert_eq!(party["status"], "active", "{party}");
        assert_eq!(party["version"], 1, "{party}");
        assert!(party["notification_email"].is_null(), "{party}");
        assert_eq!(party["notification_consent"], "unknown", "{party}");

        let (status, replayed) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/commerce/parties",
            ch,
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"]["id"], want_id, "{replayed}");
        assert_eq!(replayed["data"]["version"], 1, "{replayed}");

        let retained: (i64, i64, i64) = sqlx::query_as(
            "SELECT \
             (SELECT count(*) FROM finance_parties WHERE company_id='company' AND kind='supplier'),\
             (SELECT count(*) FROM command_receipts WHERE command_id='supply-live-supplier-1'),\
             (SELECT count(*) FROM money_transaction_snapshots WHERE source_type='commerce_party_revision' AND source_id=$1)",
        )
        .bind(format!("{want_id}:1"))
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(retained, (1, 1, 1));

        let party_after_replay = supplier_overview_party(addr, allowed, &want_id).await;
        assert_eq!(party_after_replay, party);

        let revise_key = "supply-live-supplier-2";
        let revise_body = supplier_body(60, Some(1));
        let mut rh = hdrs(allowed, Some(revise_key));
        rh.push(("content-type".to_owned(), "application/json".to_owned()));
        let revise_path = format!("/api/v1/holdings/acme/commerce/parties/{want_id}");
        let (status, revised) = call(
            addr,
            "POST",
            &revise_path,
            rh.clone(),
            Some(revise_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{revised}");
        assert_eq!(revised["data"]["id"], want_id, "{revised}");
        assert_eq!(revised["data"]["version"], 2, "{revised}");

        let (status, revised_replay) = call(
            addr,
            "POST",
            &revise_path,
            rh,
            Some(revise_body),
        )
        .await;
        assert_eq!(status, 200, "{revised_replay}");
        assert_eq!(revised_replay["data"]["version"], 2, "{revised_replay}");

        let revised_row: PartyRow = sqlx::query_as(
            "SELECT id,kind,code,name,currency,payment_terms_days,credit_limit_minor,status,notification_email,notification_consent,version \
             FROM finance_parties WHERE id=$1 AND company_id='company'",
        )
        .bind(&want_id)
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(
            revised_row,
            (
                want_id.clone(),
                "supplier".into(),
                "SUP-9".into(),
                "Acme Supply".into(),
                "THB".into(),
                60,
                250050,
                "active".into(),
                None,
                "unknown".into(),
                2,
            )
        );
        let after_revise: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT \
             (SELECT count(*) FROM finance_parties WHERE company_id='company' AND kind='supplier'),\
             (SELECT count(*) FROM command_receipts WHERE command_id IN ('supply-live-supplier-1','supply-live-supplier-2')),\
             (SELECT count(*) FROM money_transaction_snapshots WHERE source_type='commerce_party_revision' AND source_id=$1),\
             (SELECT count(*) FROM money_transaction_snapshots WHERE source_type='commerce_party_revision' AND source_id=$2)",
        )
        .bind(format!("{want_id}:1"))
        .bind(format!("{want_id}:2"))
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(after_revise, (1, 2, 1, 1));

        let party_after_revise = supplier_overview_party(addr, allowed, &want_id).await;
        assert_eq!(party_after_revise["payment_terms_days"], 60, "{party_after_revise}");
        assert_eq!(party_after_revise["version"], 2, "{party_after_revise}");

        let denied_key = "supply-live-supplier-denied-1";
        let mut dh = hdrs("commerce.read", Some(denied_key));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, denied) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/commerce/parties",
            dh,
            Some(supplier_body(45, None)),
        )
        .await;
        assert_eq!(status, 403, "{denied}");
        assert_eq!(denied["error"]["code"], "PERMISSION_REQUIRED", "{denied}");

        let after: (i64, i64, i64) = sqlx::query_as(
            "SELECT \
             (SELECT count(*) FROM finance_parties WHERE company_id='company' AND kind='supplier'),\
             (SELECT count(*) FROM command_receipts WHERE command_id=$1),\
             (SELECT count(*) FROM money_transaction_snapshots WHERE source_type='commerce_party_revision' AND source_id=$2)",
        )
        .bind(denied_key)
        .bind(format!("parties-{denied_key}:1"))
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(after, (1, 0, 0));

        let party_final = supplier_overview_party(addr, allowed, &want_id).await;
        assert_eq!(party_final, party_after_revise);
    })
    .await;
}

fn composed_supplier_headers(token: &str, key: &str) -> Vec<(String, String)> {
    vec![
        ("origin".to_owned(), "https://acme.example.test".to_owned()),
        (
            "cookie".to_owned(),
            format!("__Host-erpx-product={token}"),
        ),
        ("x-erpx-context-company".to_owned(), "company".to_owned()),
        (
            "x-erpx-context-assignment".to_owned(),
            "supply-composed-assignment".to_owned(),
        ),
        ("x-erpx-context-revision".to_owned(), "7".to_owned()),
        (
            "x-erpx-context-assignment-version".to_owned(),
            "3".to_owned(),
        ),
        ("idempotency-key".to_owned(), key.to_owned()),
        ("content-type".to_owned(), "application/json".to_owned()),
    ]
}

async fn supplier_retained(pool: &DatabasePool, key: &str, source_id: &str) -> (i64, i64, i64) {
    sqlx::query_as(
        "SELECT \
         (SELECT count(*) FROM finance_parties WHERE company_id='company' AND kind='supplier'),\
         (SELECT count(*) FROM command_receipts WHERE command_id=$1),\
         (SELECT count(*) FROM money_transaction_snapshots WHERE source_type='commerce_party_revision' AND source_id=$2)",
    )
    .bind(key)
    .bind(source_id)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

type SupplierPartyRow = (
    String,
    String,
    String,
    String,
    String,
    i64,
    i64,
    String,
    Option<String>,
    String,
    i64,
);

async fn supplier_party_row(pool: &DatabasePool, want_id: &str) -> SupplierPartyRow {
    sqlx::query_as(
        "SELECT id,kind,code,name,currency,payment_terms_days,credit_limit_minor,status,notification_email,notification_consent,version \
         FROM finance_parties WHERE id=$1 AND company_id='company'",
    )
    .bind(want_id)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

#[tokio::test]
async fn supply_live_supplier_save_through_composed_router_replay_reread() {
    std::env::var("ERPX_TEST_ADMIN_URL")
        .expect("ERPX_TEST_ADMIN_URL required for composed supplier leg");
    account::with_system(|system| async move {
        let central = account::login(&system, "a@example.test", None).await;
        let child = account::child(&system, &central, account::ACME).await;
        let pool = system.holdings[0].clone();
        let clock = system.scenario.clock.clone();
        let now = clock.now().get();
        let expires = now + 3_600_000;
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES \
             ('company','company','acme','Synthetic Acme',NULL,'company',NULL,'active');\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','supply_composed_buyer','Supply composed buyer',false,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','supply_composed_buyer',1,'[\"commerce.read\",\"commerce.purchase\"]','[]','[\"holding\",\"branch\"]','fixture',0);\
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
             INSERT INTO company_currency_scales(company_id,currency,scale,configured_by,configured_at) VALUES \
             ('company','THB',2,'fixture',0);\
             INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES \
             ('supply-composed-thb-rate','company','THB','2020-01-01',30,'fixture',10,'fixture rate')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) \
             VALUES('supply-composed-assignment','fixture-a','supply_composed_buyer','[\"finance\"]','company',$1,$2,3,'holding')",
        )
        .bind(now - 1000)
        .bind(expires)
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) \
             VALUES($1,'fixture-a','company','supply-composed-assignment',3,7,$2,$3)",
        )
        .bind(&child.result.session_id)
        .bind(expires)
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
        let policy = account::fixture::account::policy();
        let authorizer = Arc::new(
            HoldingWorkAuthorizer::new(
                system.control.clone(),
                pool.clone(),
                HoldingId::new("h001").unwrap(),
                policy.clone(),
                clock.clone(),
                account::fixture::account::holding_registry(),
            )
            .unwrap(),
        );
        let app = commerce_masters_composed_router(
            "acme.example.test",
            "acme",
            "https://acme.example.test",
            pool.clone(),
            clock.clone(),
            authorizer,
            Arc::new(policy),
        )
        .unwrap();
        let addr = serve(app).await;
        let key = "supply-composed-supplier-1";
        let want_id = format!("parties-{key}");
        let body = supplier_body(45, None);
        let headers = composed_supplier_headers(child.token.expose(), key);
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/commerce/parties",
            headers.clone(),
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        assert_eq!(created["data"]["id"], want_id, "{created}");
        assert_eq!(created["data"]["version"], 1, "{created}");

        let row = supplier_party_row(&pool, &want_id).await;
        assert_eq!(
            row,
            (
                want_id.clone(),
                "supplier".into(),
                "SUP-9".into(),
                "Acme Supply".into(),
                "THB".into(),
                45,
                250050,
                "active".into(),
                None,
                "unknown".into(),
                1,
            )
        );
        assert_eq!(
            supplier_retained(&pool, key, &format!("{want_id}:1")).await,
            (1, 1, 1)
        );

        let (status, replayed) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/commerce/parties",
            headers,
            Some(body),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed, created);

        assert_eq!(
            supplier_retained(&pool, key, &format!("{want_id}:1")).await,
            (1, 1, 1)
        );
        assert_eq!(supplier_party_row(&pool, &want_id).await, row);
    })
    .await;
}
