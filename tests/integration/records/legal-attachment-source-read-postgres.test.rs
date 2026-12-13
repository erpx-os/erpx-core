//! PostgreSQL integration test for the native Records owner read families.
//!
//! Three owner paths are covered over a real migrated Holding database:
//!
//! 1. The command-plan read `records_rd_legal_request_source_image`. The owner
//!    HTTP router plans the exact allow-listed statement, which is then executed
//!    on the same freshly opened serializable transaction as the fixture rows.
//!    The native connection-bound port must return the identical image.
//!    The returned `image` must contain the request, its time-ordered events,
//!    company-scoped children and approvals with id-ordered steps and decisions,
//!    and must exclude foreign-company rows. Nothing commits.
//! 2. The caller-bound plan path the live TypeScript callers use
//!    (`employee-evidence-read.ts`, `evidence-attachment-read.ts`): the
//!    Records leases and the before/after witness image run on the caller's
//!    already-open serializable connection, never on a second transaction.
//!    This suite pins the lease placement, the serializable requirement and
//!    the witness pair that path relies on. No composition `content_owner`
//!    mount is claimed: the former unused composition owners were deleted
//!    (OCW727) in favour of this plan bridge.
//! 3. The department override pending read. The owner route executes the
//!    statement on the Holding pool and returns typed rows: only the company's
//!    pending department-approval requests, in `updated_at` order, with the
//!    PostgreSQL `bigint` columns kept as exact numbers and the JSON payloads
//!    kept as strings. The route is merged into the mounted lane-35 router, so
//!    the production mount reaches the owner statement without a composition
//!    change.
//!
//! The planned Rust literal's SHA-256 is asserted byte-for-byte by
//! `tests/unit/records/native-records-read.test.ts`; `sha2` is not a dev
//! dependency of this crate, so the checksum is not recomputed here.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_platform_runtime_server::public::http_support::{serde_json, serve};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, RecordId};
use erpx_records_server::public::legal_request_attachment_source::{
    legal_request_attachment_source_image, lock_legal_request_attachment_sources,
};
use erpx_records_server::public::native_department_override_read::{
    PendingRequestsTarget, router_for_holdings as pending_router_for_holdings,
};
use erpx_records_server::public::native_lane_35::{
    LaneTarget, router_for_holdings as lane35_router_for_holdings,
};
use erpx_records_server::public::record_registry_http::{
    RecordsRegistryHttpBackend, RecordsRegistryHttpFuture, RecordsRegistryHttpRequest,
    RecordsRegistryHttpResponse, RecordsRegistryHttpTarget, records_registry_http_router,
};
use sqlx::{AssertSqlSafe, Connection, Row};
use std::sync::Arc;

const ID: &str = "req-main";
const COMPANY: &str = "company";

/// The read-plan path never calls an owner backend.
struct Noop;

impl RecordsRegistryHttpBackend for Noop {
    fn execute<'a>(
        &'a self,
        _: RecordsRegistryHttpRequest<'a>,
    ) -> RecordsRegistryHttpFuture<'a, RecordsRegistryHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ))
        })
    }
}

/// The owner statement uses `?` binds; translate them to Postgres positional binds.
fn pg(sql: &str) -> String {
    let mut out = String::new();
    let mut chunks = sql.split('?');
    if let Some(first) = chunks.next() {
        out.push_str(first);
        for (index, chunk) in chunks.enumerate() {
            out.push_str(&format!("${}", index + 1));
            out.push_str(chunk);
        }
    }
    out
}

async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream.write_all(raw.as_bytes()).await.unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();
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

/// Ask the real owner router for the command plan of the source-image read.
async fn plan() -> serde_json::Value {
    let router = records_registry_http_router(vec![RecordsRegistryHttpTarget {
        host: "ezze.example.test".into(),
        holding_slug: "ezze".into(),
        origin: "https://ezze.example.test".into(),
        backend: Arc::new(Noop),
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let body = format!(
        r#"{{"kind":"records_rd_legal_request_source_image","values":["{ID}","{COMPANY}"]}}"#
    );
    let raw = format!(
        "POST /api/v1/holdings/ezze/records/command-plan HTTP/1.1\r\nHost: ezze.example.test\r\nOrigin: https://ezze.example.test\r\nCookie: erpx=session\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let (status, response) = http(addr, raw).await;
    server.abort();
    assert_eq!(status, 200, "command-plan must be planned by the owner");
    response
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
}

/// One uncommitted source tree plus a whole foreign-company tree the read must
/// never observe. Both tests insert it on their own caller-owned unit.
async fn seed_source_rows(tx: &mut sqlx::PgConnection) {
    sqlx::raw_sql(
        "INSERT INTO employee_requests(id,company_id,kind,category,title,description,requester_user_id,created_by,parent_request_id,state,created_at,updated_at,version) VALUES \
         ('req-main','company','service','legal','Source request','main','maker','maker',NULL,'awaiting_approval',100,200,2),\
         ('req-child','company','purchase','legal','Child request','child','maker','maker','req-main','draft',110,210,1),\
         ('req-foreign','foreign','service','legal','Foreign request','foreign','maker','maker',NULL,'draft',120,220,1);\
         INSERT INTO employee_request_events(id,company_id,request_id,request_version,action,actor_id,note,created_at) VALUES \
         ('evt-2','company','req-main',2,'approve','reviewer','second',200),\
         ('evt-1','company','req-main',1,'submit','maker','first',100),\
         ('evt-foreign','foreign','req-foreign',1,'submit','maker','foreign',50);\
         INSERT INTO approval_instances(id,company_id,record_type,record_id,phase,cycle,requester_user_id,state,created_at,updated_at) VALUES \
         ('appr-2','company','task','req-main','request',2,'maker','approved',150,250),\
         ('appr-1','company','task','req-main','request',1,'maker','pending',120,220),\
         ('appr-foreign','foreign','task','req-foreign','request',1,'maker','pending',130,230);\
         INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state) VALUES \
         ('step-2','appr-1',2,'reviewer','named','pending'),\
         ('step-1','appr-1',1,'maker','named','approved'),\
         ('step-3','appr-2',1,'reviewer','named','approved');\
         INSERT INTO approval_decisions(id,instance_id,action,actor_user_id,reason,reviewed_version,command_id,created_at) VALUES \
         ('dec-2','appr-1','approve','reviewer','approved',2,'cmd-2',210),\
         ('dec-1','appr-1','initialize','maker','started',1,'cmd-1',110);",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
}

#[tokio::test]
async fn planned_source_image_reads_one_snapshot_without_foreign_rows() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping Records source-image read: ERPX_TEST_ADMIN_URL absent");
        return;
    }
    fixture::with_database(1, |pool| async move {
        setup(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        let company = CompanyId::new(COMPANY).unwrap();
        let request = RecordId::new(ID).unwrap();
        assert!(
            legal_request_attachment_source_image(&mut connection, &company, &request)
                .await
                .is_err()
        );
        assert!(lock_legal_request_attachment_sources(&mut connection).await.is_err());
        let mut tx = connection
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_legal_request_attachment_sources(&mut tx).await.unwrap();

        // Every fixture row lives in this one uncommitted unit; the planned read
        // must observe it all in the same snapshot.
        seed_source_rows(&mut tx).await;

        let planned = plan().await;
        let statements = planned["data"]["statements"].as_array().expect("statements");
        assert_eq!(statements.len(), 1, "exactly one planned statement");
        let statement = &statements[0];
        let sql = statement["sql"].as_str().expect("planned sql");
        let values = statement["values"].as_array().expect("planned values");
        assert_eq!(values.len(), 2, "exact [id, company_id] bind count");
        assert_eq!(values[0], serde_json::json!(ID));
        assert_eq!(values[1], serde_json::json!(COMPANY));
        assert!(sql.starts_with("SELECT "), "read-only statement");
        assert!(!sql.contains(';'), "one statement only");
        assert_eq!(sql.matches('?').count(), 2, "two SQL binds");

        let row = sqlx::query(AssertSqlSafe(pg(sql)))
            .bind(ID)
            .bind(COMPANY)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        let native_image = legal_request_attachment_source_image(&mut tx, &company, &request)
            .await
            .unwrap()
            .expect("uncommitted source image");
        assert_eq!(native_image, row.get::<String, _>("image"));
        let image: serde_json::Value = serde_json::from_str(&native_image).expect("image JSON");
        assert_eq!(
            legal_request_attachment_source_image(
                &mut tx,
                &company,
                &RecordId::new("req-foreign").unwrap(),
            )
            .await
            .unwrap(),
            None
        );

        assert_eq!(image["request"]["id"], serde_json::json!(ID));
        assert_eq!(image["request"]["company_id"], serde_json::json!(COMPANY));

        let events = image["events"].as_array().expect("events");
        assert_eq!(events.len(), 2, "events ordered by created_at,id");
        assert_eq!(events[0]["id"], serde_json::json!("evt-1"));
        assert_eq!(events[1]["id"], serde_json::json!("evt-2"));

        let children = image["children"].as_array().expect("children");
        assert_eq!(children.len(), 1, "children ordered by id, company scoped");
        assert_eq!(children[0]["id"], serde_json::json!("req-child"));

        let approvals = image["approvals"].as_array().expect("approvals");
        assert_eq!(approvals.len(), 2, "approvals ordered by id, company scoped");
        assert_eq!(approvals[0]["instance"]["id"], serde_json::json!("appr-1"));
        assert_eq!(approvals[1]["instance"]["id"], serde_json::json!("appr-2"));

        // A whole foreign-company request tree was inserted; none of it leaked.
        assert!(
            !image.to_string().contains("foreign"),
            "foreign-company rows must be excluded"
        );

        let steps = approvals[0]["steps"].as_array().expect("steps");
        assert_eq!(steps.len(), 2, "steps ordered by id");
        assert_eq!(steps[0]["id"], serde_json::json!("step-1"));
        assert_eq!(steps[1]["id"], serde_json::json!("step-2"));

        let decisions = approvals[0]["decisions"].as_array().expect("decisions");
        assert_eq!(decisions.len(), 2, "decisions ordered by id");
        assert_eq!(decisions[0]["id"], serde_json::json!("dec-1"));
        assert_eq!(decisions[1]["id"], serde_json::json!("dec-2"));

        sqlx::query("UPDATE employee_requests SET title=$1 WHERE id=$2")
            .bind("Updated in the caller transaction")
            .bind(ID)
            .execute(&mut *tx)
            .await
            .unwrap();
        let changed_image = legal_request_attachment_source_image(&mut tx, &company, &request)
            .await
            .unwrap()
            .expect("updated uncommitted source image");
        assert_ne!(native_image, changed_image);

        tx.rollback().await.unwrap();
        let mut tx = connection
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_legal_request_attachment_sources(&mut tx).await.unwrap();
        assert_eq!(
            legal_request_attachment_source_image(&mut tx, &company, &request)
                .await
                .unwrap(),
            None
        );
        tx.rollback().await.unwrap();
    })
    .await;
}

/// Relations the employee-evidence and Legal-preservation fences take on the
/// caller's unit, in the order both live TypeScript callers use.
const EVIDENCE_LEASE_RELATIONS: &[&str] = &[
    "employee_requests",
    "employee_request_events",
    "approval_instances",
    "approval_steps",
    "approval_decisions",
];

/// The caller-bound plan path: the Records leases land on the caller's
/// already-open serializable connection and the before/after witness is
/// observed in that one unit, so no separate transaction is opened.
#[tokio::test]
async fn caller_bound_records_port_witnesses_the_callers_serializable_unit() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping Records caller-bound witness: ERPX_TEST_ADMIN_URL absent");
        return;
    }
    fixture::with_database(1, |pool| async move {
        setup(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        let company = CompanyId::new(COMPANY).unwrap();
        let request = RecordId::new(ID).unwrap();

        // A plain unit is not the caller's serializable evidence transaction:
        // the leases are transportable, the witness read is not.
        let mut plain = connection.begin().await.unwrap();
        assert!(lock_legal_request_attachment_sources(&mut plain).await.is_ok());
        assert!(
            legal_request_attachment_source_image(&mut plain, &company, &request)
                .await
                .is_err()
        );
        plain.rollback().await.unwrap();

        // The caller's own serializable unit, opened before any fence.
        let mut tx = connection
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_legal_request_attachment_sources(&mut tx).await.unwrap();

        // Every lease belongs to this caller's transaction, proven by the
        // session's own locks: no second connection or transaction was opened.
        let leases = sqlx::query(
            "SELECT c.relname,mode FROM pg_locks l \
             JOIN pg_class c ON c.oid=l.relation \
             WHERE l.pid=pg_backend_pid() AND l.locktype='relation'",
        )
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        for relation in EVIDENCE_LEASE_RELATIONS {
            let held = leases.iter().any(|row| {
                row.get::<String, _>("relname") == *relation
                    && row.get::<String, _>("mode") == "ShareRowExclusiveLock"
            });
            assert!(held, "the caller unit must hold the lease on {relation}");
        }

        seed_source_rows(&mut tx).await;
        let before = legal_request_attachment_source_image(&mut tx, &company, &request)
            .await
            .unwrap()
            .expect("uncommitted caller-bound source image");

        // The unchanged witness: the callers' before/after pair accepts.
        assert_eq!(
            legal_request_attachment_source_image(&mut tx, &company, &request)
                .await
                .unwrap()
                .as_deref(),
            Some(before.as_str())
        );

        // A source change inside the caller's own unit is the witness refusal.
        sqlx::query("UPDATE employee_requests SET title=$1 WHERE id=$2")
            .bind("Changed in the caller transaction")
            .bind(ID)
            .execute(&mut *tx)
            .await
            .unwrap();
        assert_ne!(
            legal_request_attachment_source_image(&mut tx, &company, &request)
                .await
                .unwrap()
                .as_deref(),
            Some(before.as_str())
        );

        tx.rollback().await.unwrap();
        // The Legal preservation guard: an absent original evidence owner is
        // never witnessed, exactly like the retired 404 refusal.
        let mut empty = connection
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_legal_request_attachment_sources(&mut empty).await.unwrap();
        assert_eq!(
            legal_request_attachment_source_image(
                &mut empty,
                &company,
                &RecordId::new("req-absent").unwrap(),
            )
            .await
            .unwrap(),
            None
        );
        empty.rollback().await.unwrap();
    })
    .await;
}

/// The company whose pending department-approval requests are readable.
const PENDING_COMPANY: &str = "company";

/// Seed the pending department-approval rows of one company plus the rows the
/// owner statement must not admit: another approval stage, a draft and a
/// foreign company.
async fn seed_pending_requests(pool: &DatabasePool) {
    let mut connection = pool.raw().acquire().await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO employee_requests(id,company_id,kind,category,title,description,requester_user_id,created_by,state,approval_json,created_at,updated_at,version) VALUES \
         ('req-pending','company','purchase','it','Pending','first','maker','maker','awaiting_approval','{\"currentStep\":0,\"route\":{\"steps\":[{\"stage\":\"department_approval\",\"userId\":\"reviewer\"}]}}',100,300,2),\
         ('req-newer','company','service','it','Newer','second','maker','maker','awaiting_approval','{\"currentStep\":0,\"route\":{\"steps\":[{\"stage\":\"department_approval\",\"userId\":\"reviewer\"}]}}',110,400,1),\
         ('req-other-stage','company','purchase','it','Other','third','maker','maker','awaiting_approval','{\"currentStep\":0,\"route\":{\"steps\":[{\"stage\":\"finance_approval\",\"userId\":\"reviewer\"}]}}',120,500,1),\
         ('req-foreign','foreign','purchase','it','Foreign','fourth','maker','maker','awaiting_approval','{\"currentStep\":0,\"route\":{\"steps\":[{\"stage\":\"department_approval\",\"userId\":\"reviewer\"}]}}',130,600,1),\
         ('req-draft','company','purchase','it','Draft','fifth','maker','maker','draft','{}',140,700,1);",
    )
    .execute(&mut *connection)
    .await
    .unwrap();
}

fn pending_request(host: &str, company: &str, body: &str) -> String {
    format!(
        "POST /api/v1/holdings/acme/records/department-override-pending-requests HTTP/1.1\r\n\
         Host: {host}\r\n\
         x-erpx-context-company: {company}\r\n\
         Content-Type: application/json\r\n\
         Content-Length: {length}\r\n\
         Connection: close\r\n\r\n\
         {body}",
        length = body.len(),
    )
}

/// The owner route executes the statement on the Holding pool and returns the
/// pending department-approval rows of that company only.
#[tokio::test]
async fn owner_route_returns_the_pending_department_rows() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping Records department override pending read: ERPX_TEST_ADMIN_URL absent");
        return;
    }
    fixture::with_database(1, |pool| async move {
        setup(&pool).await;
        seed_pending_requests(&pool).await;

        let router = pending_router_for_holdings(vec![(
            PendingRequestsTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
            },
            pool.clone(),
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });

        let (status, body) = http(
            addr,
            pending_request(
                "acme.example.test",
                PENDING_COMPANY,
                &format!(r#"{{"companyId":"{PENDING_COMPANY}"}}"#),
            ),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        let rows = body["data"].as_array().expect("rows");
        assert_eq!(rows.len(), 2, "only the pending department rows");
        assert_eq!(rows[0]["id"], "req-newer");
        assert_eq!(rows[1]["id"], "req-pending");

        let row = &rows[1];
        assert_eq!(row["company_id"], PENDING_COMPANY);
        assert_eq!(row["state"], "awaiting_approval");
        assert_eq!(row["kind"], "purchase");
        assert_eq!(row["title"], "Pending");
        assert_eq!(row["version"], 2);
        assert_eq!(row["evidence_version"], 1);
        assert_eq!(row["created_at"], 100);
        assert_eq!(row["updated_at"], 300);
        assert_eq!(row["branch_id"], serde_json::Value::Null);
        assert_eq!(row["department_id"], serde_json::Value::Null);
        assert_eq!(row["engagement_id"], serde_json::Value::Null);
        // JSON payloads stay serialized strings, exactly like the retired read.
        assert_eq!(row["items_json"], "[]");
        assert!(row["approval_json"]
            .as_str()
            .expect("approval_json")
            .contains("department_approval"));

        // A foreign company never leaks into another company's answer.
        assert!(!body.to_string().contains("foreign"));
    })
    .await;
}

/// The route is merged into the already-mounted owner router, so the production
/// mount reaches the owner statement without a composition change.
#[tokio::test]
async fn mounted_owner_router_serves_the_pending_route() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping Records department override mounted read: ERPX_TEST_ADMIN_URL absent");
        return;
    }
    fixture::with_database(1, |pool| async move {
        setup(&pool).await;
        seed_pending_requests(&pool).await;

        let router = lane35_router_for_holdings(vec![(
            LaneTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
            },
            pool.clone(),
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });

        let (status, body) = http(
            addr,
            pending_request(
                "acme.example.test",
                PENDING_COMPANY,
                &format!(r#"{{"companyId":"{PENDING_COMPANY}"}}"#),
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"].as_array().expect("rows").len(), 2);

        // Another Host never reaches the pool.
        let (rejected, _) = http(
            addr,
            pending_request(
                "attacker.example.test",
                PENDING_COMPANY,
                &format!(r#"{{"companyId":"{PENDING_COMPANY}"}}"#),
            ),
        )
        .await;
        assert_eq!(rejected, 404);

        // Another Company in the scope header never reaches the pool.
        let (mismatch, _) = http(
            addr,
            pending_request("acme.example.test", PENDING_COMPANY, r#"{"companyId":"other"}"#),
        )
        .await;
        assert_eq!(mismatch, 422);
        server.abort();
    })
    .await;
}
