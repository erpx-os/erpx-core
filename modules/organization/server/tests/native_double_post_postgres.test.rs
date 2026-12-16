//! Real-Postgres double-POST acceptance for the native spending-template
//! and position default-pay saves: the same idempotency key and payload
//! posted twice returns 200 both times (the second is the stored-receipt
//! replay read-back, before the version guard), and the same key with a
//! different payload returns 409 `IDEMPOTENCY_CONFLICT`.
//!
//! Owner-local harness note: this crate carries no fixture module of its
//! own under `server/tests/`; the only support is the shared leased-database
//! fixture at repo-root `tests/support/rust-postgres.rs`, included read-only
//! via `#[path]` exactly as the registered root parity suites do (planning
//! package-obligations precedent). Like that suite, the Postgres test skips
//! when `ERPX_TEST_ADMIN_URL` is absent; the receipt-boundary unit pins
//! below always run.
#![allow(dead_code)]
#[path = "../../../../tests/support/rust-postgres.rs"]
mod fixture;

use erpx_organization_server::public::native_default_pay::{
    OPERATION as PAY_OPERATION, RECEIPT_INSERT_SQL as PAY_RECEIPT_INSERT_SQL,
    RECEIPT_READ_SQL as PAY_RECEIPT_READ_SQL, LaneTarget as PayTarget, router as pay_router,
};
use erpx_organization_server::public::native_spending_template::{
    OPERATION as SPENDING_OPERATION, RECEIPT_INSERT_SQL as SPENDING_RECEIPT_INSERT_SQL,
    RECEIPT_READ_SQL as SPENDING_RECEIPT_READ_SQL, LaneTarget as SpendingTarget,
    router as spending_router,
};
use erpx_platform_runtime_server::public::http_support::{Router, serde_json};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};

const HOST: &str = "acme.example.test";
const SPENDING_PATH: &str = "/api/v1/holdings/acme/people/organization/spending-template";
const PAY_PATH: &str =
    "/api/v1/holdings/acme/people/organization/positions/pos-1/default-pay";
const SPENDING_KEY: &str = "spending-double-post-0001";
const PAY_KEY: &str = "pay-double-post-0001";
const SPENDING_BODY: &str = r#"{"expectedVersion":1,"reason":"Company default routing","exceptions":[{"positionId":"pos-1","requestKind":null,"action":"skip_supervisor","supervisorUserId":null,"reason":"No supervisor needed"}]}"#;
const SPENDING_BODY_CHANGED: &str = r#"{"expectedVersion":1,"reason":"Company default routing revised","exceptions":[{"positionId":"pos-1","requestKind":null,"action":"skip_supervisor","supervisorUserId":null,"reason":"No supervisor needed"}]}"#;
const PAY_BODY: &str =
    r#"{"payGroupId":"group-1","currency":"THB","monthlyAmount":5000000,"expectedVersion":0}"#;
const PAY_BODY_CHANGED: &str =
    r#"{"payGroupId":"group-1","currency":"THB","monthlyAmount":6000000,"expectedVersion":0}"#;

/// Tx-boundary pins that run without a database: both receipt reads lock
/// the stored row (`FOR UPDATE`) and both inserts are do-nothing on key
/// conflict inside the same owner unit as the publish/insert, under the
/// retained operation names. The Postgres test below proves the runtime
/// replay/conflict behaviour those boundaries produce.
#[test]
fn receipt_boundary_sql_is_locked_and_insert_is_do_nothing_on_conflict() {
    for read in [SPENDING_RECEIPT_READ_SQL, PAY_RECEIPT_READ_SQL] {
        assert!(read.contains("command_receipts"), "{read}");
        assert!(read.contains("FOR UPDATE"), "{read}");
    }
    for insert in [SPENDING_RECEIPT_INSERT_SQL, PAY_RECEIPT_INSERT_SQL] {
        assert!(insert.contains("ON CONFLICT(command_id) DO NOTHING"), "{insert}");
    }
    assert_eq!(SPENDING_OPERATION, "spending.template.save");
    assert_eq!(PAY_OPERATION, "position.pay-default.save");
}

fn admin_absent() -> bool {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping native double-POST Postgres: ERPX_TEST_ADMIN_URL absent");
        true
    } else {
        false
    }
}

async fn seed(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) \
         VALUES('company','company','acme','Synthetic Acme',NULL,'company',NULL,'active');\
         INSERT INTO staff_levels(id,company_id,code,name,rank,active,version,created_at,updated_at,level_number) \
         VALUES('l3','company','L3','Level 3',3,1,1,0,0,3);\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) \
         VALUES('*','custom_organization','Synthetic organization authority',false,1,'active'),\
               ('*','custom_pay','Synthetic people-pay authority',false,1,'active');\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
         VALUES('*','custom_organization',1,'[\"organization.manage\"]','[]','[\"holding\"]','fixture',0),\
               ('*','custom_pay',1,'[\"people.manage\",\"people.compensation.read\"]','[]','[\"holding\"]','fixture',0);\
         UPDATE iam_roles SET published_revision=1 WHERE company_id='*' AND id IN ('custom_organization','custom_pay');\
         INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) \
         VALUES('person-owner','owner','company','Owner','TH','active',1,'fixture',0,0);\
         INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) \
         VALUES('company','owner','local:owner','person-owner','active','local',1);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) \
         VALUES('assignment-owner','owner','custom_organization','[\"people\"]','company',0,9999999999999,1,'holding'),\
               ('assignment-pay','owner','custom_pay','[\"people\"]','company',0,9999999999999,1,'holding');\
         INSERT INTO organization_positions(id,company_id,branch_id,department_id,title,level_id,is_ceo,active,version,created_by,created_at,updated_at) \
         VALUES('pos-1','company',NULL,NULL,'Position 1','l3',0,1,1,'fixture',0,0);\
         INSERT INTO hr_pay_groups(id,company_id,name,country_code,currency,frequency,timezone,calendar_json,status,created_by,created_at,updated_at) \
         VALUES('group-1','company','Monthly','TH','THB','monthly','UTC','{}','active','fixture',0,0);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn header_end(bytes: &[u8]) -> Option<usize> {
    bytes.windows(4).position(|window| window == b"\r\n\r\n")
}

fn content_length(headers: &[u8]) -> Option<usize> {
    String::from_utf8_lossy(headers).lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case("content-length")
            .then(|| value.trim().parse().ok())
            .flatten()
    })
}

async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream.write_all(raw.as_bytes()).await.unwrap();
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 4096];
    let read = async {
        loop {
            if let Some(end) = header_end(&bytes) {
                if let Some(length) = content_length(&bytes[..end]) {
                    if bytes.len() >= end + 4 + length {
                        break;
                    }
                }
            }
            let count = stream.read(&mut chunk).await.unwrap();
            if count == 0 {
                break;
            }
            bytes.extend_from_slice(&chunk[..count]);
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(10), read)
        .await
        .expect("native double-POST response timed out");
    let text = String::from_utf8_lossy(&bytes);
    let status = text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
        .unwrap();
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
    (
        status,
        serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
    )
}

async fn spawn(router: Router) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
    });
    (addr, server)
}

fn raw_request(
    path: &str,
    assignment: &str,
    permissions: &str,
    key: &str,
    body: &str,
) -> String {
    format!(
        "POST {path} HTTP/1.1\r\nHost: {HOST}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nx-erpx-context-company: company\r\nx-erpx-context-user: owner\r\nx-erpx-context-assignment: {assignment}\r\nx-erpx-context-permissions: {permissions}\r\nx-erpx-context-scope: holding\r\nidempotency-key: {key}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

async fn scalar(pool: &DatabasePool, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool.raw()).await.unwrap()
}

async fn receipt_count(pool: &DatabasePool, key: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id=$1")
        .bind(key)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

#[tokio::test]
async fn double_post_replays_same_payload_and_conflicts_on_different_payload() {
    if admin_absent() {
        return;
    }
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;

        // Spending template: first POST publishes version 2; the identical
        // second POST can only return 200 from the receipt replay, because
        // the version guard (expected 1 vs stored 2) would now conflict.
        let spending = spending_router(
            pool.clone(),
            vec![SpendingTarget {
                host: HOST.into(),
                holding_slug: "acme".into(),
            }],
        )
        .unwrap();
        let (addr, server) = spawn(spending).await;
        let first = http(
            addr,
            raw_request(
                SPENDING_PATH,
                "assignment-owner",
                "organization.manage",
                SPENDING_KEY,
                SPENDING_BODY,
            ),
        )
        .await;
        assert_eq!(first.0, 200, "spending first POST: {}", first.1);
        assert_eq!(first.1["data"]["id"], "company");
        assert_eq!(first.1["data"]["version"], 2);

        let second = http(
            addr,
            raw_request(
                SPENDING_PATH,
                "assignment-owner",
                "organization.manage",
                SPENDING_KEY,
                SPENDING_BODY,
            ),
        )
        .await;
        assert_eq!(second.0, 200, "spending replay POST: {}", second.1);
        assert_eq!(second.1, first.1, "replay returns the stored result verbatim");

        let conflict = http(
            addr,
            raw_request(
                SPENDING_PATH,
                "assignment-owner",
                "organization.manage",
                SPENDING_KEY,
                SPENDING_BODY_CHANGED,
            ),
        )
        .await;
        assert_eq!(conflict.0, 409, "spending conflict POST: {}", conflict.1);
        assert_eq!(conflict.1["error"]["code"], "IDEMPOTENCY_CONFLICT");
        server.abort();
        let _ = server.await;

        assert_eq!(
            scalar(
                &pool,
                "SELECT CAST(version AS bigint) FROM spending_approval_templates WHERE company_id='company'"
            )
            .await,
            2
        );
        assert_eq!(receipt_count(&pool, SPENDING_KEY).await, 1);

        // Default pay: first POST inserts version 1; the identical second
        // POST returns 200 from replay before the facts/version guard,
        // which would now see max version 1 against expected 0.
        let pay = pay_router(
            pool.clone(),
            vec![PayTarget {
                host: HOST.into(),
                holding_slug: "acme".into(),
            }],
        )
        .unwrap();
        let (addr, server) = spawn(pay).await;
        let permissions = "people.manage,people.compensation.read";
        let first = http(
            addr,
            raw_request(PAY_PATH, "assignment-pay", permissions, PAY_KEY, PAY_BODY),
        )
        .await;
        assert_eq!(first.0, 200, "default-pay first POST: {}", first.1);
        assert_eq!(first.1["data"]["id"], format!("position-pay-{PAY_KEY}"));
        assert_eq!(first.1["data"]["version"], 1);

        let second = http(
            addr,
            raw_request(PAY_PATH, "assignment-pay", permissions, PAY_KEY, PAY_BODY),
        )
        .await;
        assert_eq!(second.0, 200, "default-pay replay POST: {}", second.1);
        assert_eq!(second.1, first.1, "replay returns the stored result verbatim");

        let conflict = http(
            addr,
            raw_request(
                PAY_PATH,
                "assignment-pay",
                permissions,
                PAY_KEY,
                PAY_BODY_CHANGED,
            ),
        )
        .await;
        assert_eq!(conflict.0, 409, "default-pay conflict POST: {}", conflict.1);
        assert_eq!(conflict.1["error"]["code"], "IDEMPOTENCY_CONFLICT");
        server.abort();
        let _ = server.await;

        assert_eq!(
            scalar(&pool, "SELECT count(*) FROM position_pay_defaults WHERE company_id='company'")
                .await,
            1
        );
        assert_eq!(receipt_count(&pool, PAY_KEY).await, 1);
    })
    .await;
}
