//! Native PMS refund-context read through a booted private API on disposable DBs.
//!
//! End-to-end cutover proof for the TS combined-row retirement: seed a Company,
//! session, assignment and one failed refund request, boot
//! `erpx-server private-api --test-config`, then exercise
//! `GET /api/v1/holdings/acme/pms/booking-refunds/context` over real loopback
//! HTTP. Asserts the native payload, private headers, the ABSENT 404 contract
//! and malformed-query rejection.
#![allow(dead_code)]
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PoolLimits, connect_pool, load_migrations,
    migrate_database,
};
use sqlx::{AssertSqlSafe, Connection, postgres::PgConnectOptions};
use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const HOST: &str = "acme.e2e.test";
const ORIGIN: &str = "https://acme.e2e.test";
const COMPANY: &str = "acme-co";
const PORT: u16 = 44991;
const TOKEN_PARENT: &str = "pppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppp";
const TOKEN_CHILD: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

struct ServerChild(std::process::Child);

impl Drop for ServerChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

async fn migrate(pool: &DatabasePool, track: MigrationTrack) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let migrations = load_migrations(&root, track).await.unwrap();
    migrate_database(pool, track, &migrations).await.unwrap();
}

fn session_digest(raw: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(b"erpx-account-v1\0");
    hash.update(b"session");
    hash.update([0u8]);
    hash.update(raw.as_bytes());
    hex::encode(hash.finalize())
}

async fn seed(control: &DatabasePool, holding: &DatabasePool, now: i64) {
    let mut c = control.raw().acquire().await.unwrap();
    sqlx::query("INSERT INTO \"user\"(id,name,email,\"emailVerified\",\"createdAt\",\"updatedAt\") VALUES('user','Synthetic','user@example.test',1,$1,$1)")
        .bind(now).execute(&mut *c).await.unwrap();
    // session.token stores the session-purpose digest, not the raw cookie secret.
    let parent_digest = session_digest(TOKEN_PARENT);
    let child_digest = session_digest(TOKEN_CHILD);
    sqlx::query("INSERT INTO session(id,\"userId\",token,\"expiresAt\",\"createdAt\",\"updatedAt\") VALUES('parent','user',$1,to_timestamp(($2::bigint+3600000)::double precision/1000)::text,to_timestamp($2::double precision/1000)::text,to_timestamp($2::double precision/1000)::text),('session','user',$3,to_timestamp(($2::bigint+86400000)::double precision/1000)::text,to_timestamp($2::double precision/1000)::text,to_timestamp($2::double precision/1000)::text)")
        .bind(parent_digest).bind(now).bind(child_digest).execute(&mut *c).await.unwrap();
    sqlx::query("INSERT INTO sso_session_bindings(session_id,audience,environment,parent_session_id,authenticated_at,absolute_expires_at) VALUES('parent','account','development',NULL,$1,$2),('session',$3,'development','parent',$1,$2)")
        .bind(now).bind(now + 3600000).bind(format!("holding:development:h001:{HOST}")).execute(&mut *c).await.unwrap();
    sqlx::query("INSERT INTO account_device_browsers(id,active_session_id,revision,updated_at) VALUES('browser','parent',1,$1)")
        .bind(now).execute(&mut *c).await.unwrap();
    sqlx::query("INSERT INTO account_device_accounts(session_id,browser_id,handle) VALUES('parent','browser','saved-parent')")
        .execute(&mut *c).await.unwrap();
    sqlx::query("INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES('h001','acme','E2E','HOLDING_H001_DB','HOLDING_H001_READ_DB','HOLDING_H001_FILES','active')")
        .execute(&mut *c).await.unwrap();

    let mut h = holding.raw().acquire().await.unwrap();
    sqlx::query("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES($1,'company','acme','Acme',NULL,$1,NULL,'active')")
        .bind(COMPANY).execute(&mut *h).await.unwrap();
    sqlx::query("INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','e2e_pms_reader','E2E',false,1,'active')")
        .execute(&mut *h).await.unwrap();
    sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','e2e_pms_reader',1,'[\"pms.read\",\"module.pms.read\"]','[]','[\"holding\"]','fixture',0)")
        .execute(&mut *h).await.unwrap();
    sqlx::query("INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES('grant','user','e2e_pms_reader','[\"pms\"]',$1,$2,$3,3,'holding')")
        .bind(COMPANY).bind(now - 1000).bind(now + 3600000).execute(&mut *h).await.unwrap();
    sqlx::query("INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES('session','user',$1,'grant',3,7,$2,$3)")
        .bind(COMPANY).bind(now + 3600000).bind(now).execute(&mut *h).await.unwrap();
    sqlx::query("INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) VALUES('prop-1',$1,'branch','Riverside','2026-11-04','open','{}',1,'maker',1)")
        .bind(COMPANY).execute(&mut *h).await.unwrap();
    sqlx::query("INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES('res-1','prop-1','reservation','{\"number\":\"BK-1\"}',1,1)")
        .execute(&mut *h).await.unwrap();
    sqlx::query("INSERT INTO pms_booking_payments(id,property_id,reservation_id,company_id,holding_slug,account_id,livemode,amount_minor,currency,checkout_id,checkout_url,status,expires_at,created_at,updated_at) VALUES('pay-1','prop-1','res-1',$1,'acme','acct-1',false,5000,'THB','cs-1','https://pay.example/cs-1','confirmed',99,1,1)")
        .bind(COMPANY).execute(&mut *h).await.unwrap();
    sqlx::query("INSERT INTO pms_booking_refund_requests(id,payment_id,amount_minor,allocations_json,reason,requested_by,state,generation,created_at,updated_at) VALUES('req-1','pay-1',2000,'[]','Guest asked','user-1','failed',0,1,1)")
        .execute(&mut *h).await.unwrap();
    sqlx::query("INSERT INTO pms_booking_payments(id,property_id,reservation_id,company_id,holding_slug,account_id,livemode,amount_minor,currency,checkout_id,checkout_url,status,expires_at,created_at,updated_at) VALUES('pay-2','prop-1','res-1','other-co','acme','acct-2',false,5000,'THB','cs-2','https://pay.example/cs-2','confirmed',99,1,1)")
        .execute(&mut *h).await.unwrap();
    sqlx::query("INSERT INTO pms_booking_refund_requests(id,payment_id,amount_minor,allocations_json,reason,requested_by,state,generation,created_at,updated_at) VALUES('req-2','pay-2',2000,'[]','Guest asked','user-1','failed',0,1,1)")
        .execute(&mut *h).await.unwrap();
    sqlx::query("INSERT INTO pms_booking_payments(id,property_id,reservation_id,company_id,holding_slug,account_id,livemode,amount_minor,currency,checkout_id,checkout_url,status,expires_at,created_at,updated_at) VALUES('pay-3','prop-1','res-1',$1,'acme','acct-3',false,5000,'THB','cs-3','https://pay.example/cs-3','confirmed',99,1,1)")
        .bind(COMPANY).execute(&mut *h).await.unwrap();
    sqlx::query("INSERT INTO pms_booking_refund_requests(id,payment_id,amount_minor,allocations_json,reason,requested_by,state,generation,created_at,updated_at) VALUES('req-3','pay-3',2000,'[]','Guest asked','user-1','failed',0,1,1)")
        .execute(&mut *h).await.unwrap();
    sqlx::query("INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES('guest-1','prop-1','guest','{\"name\":\"Shared Guest\"}',1,1)")
        .execute(&mut *h).await.unwrap();
    sqlx::query("INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) VALUES('prop-2','other-co','branch','Harbor','2026-11-04','open','{}',1,'maker',1)")
        .execute(&mut *h).await.unwrap();
    sqlx::query("INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES('res-2','prop-2','reservation','{\"number\":\"BK-2\"}',1,1)")
        .execute(&mut *h).await.unwrap();
    sqlx::query("INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES('guest-2','prop-2','guest','{\"name\":\"Shared Guest\"}',1,1)")
        .execute(&mut *h).await.unwrap();
    sqlx::query("INSERT INTO pms_booking_payments(id,property_id,reservation_id,company_id,holding_slug,account_id,livemode,amount_minor,currency,checkout_id,checkout_url,status,expires_at,created_at,updated_at) VALUES('pay-4','prop-2','res-2','other-co','other','acct-4',false,5000,'THB','cs-4','https://pay.example/cs-4','confirmed',99,1,1)")
        .execute(&mut *h).await.unwrap();
    sqlx::query("INSERT INTO pms_booking_refund_requests(id,payment_id,amount_minor,allocations_json,reason,requested_by,state,generation,created_at,updated_at) VALUES('req-4','pay-4',2000,'[]','Guest asked','user-1','failed',0,1,1)")
        .execute(&mut *h).await.unwrap();
}

async fn call(port: u16, path: &str, cookie: Option<&str>) -> (u16, serde_json::Value, String) {
    let mut headers = format!(
        "GET {path} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\nAccept: application/json\r\n"
    );
    if let Some(cookie) = cookie {
        headers.push_str(&format!("Cookie: __Host-erpx-product={cookie}\r\n"));
    }
    headers.push_str("Connection: close\r\n\r\n");
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream.write_all(headers.as_bytes()).await.unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();
    let response = String::from_utf8_lossy(&bytes);
    let (head, body) = response.split_once("\r\n\r\n").unwrap_or((&response, ""));
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap();
    (
        status,
        serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
        head.to_owned(),
    )
}

#[tokio::test]
async fn refund_context_end_to_end_against_native_service() {
    let admin_url = std::env::var("ERPX_TEST_ADMIN_URL")
        .expect("ERPX_TEST_ADMIN_URL required for isolated native Postgres tests");
    // Test-profile database URLs require a non-empty password. Reuse the
    // configured admin credential instead of rotating the shared role, so a
    // failed test cannot lock other suites out of the pre-created admin.
    let db_password = admin_url
        .strip_prefix("postgresql://")
        .and_then(|rest| rest.split('@').next())
        .and_then(|auth| auth.split_once(':'))
        .map(|(_, password)| password.to_owned())
        .filter(|password| !password.is_empty())
        .expect("ERPX_TEST_ADMIN_URL password required");
    let token: String = uuid::Uuid::new_v4().simple().to_string()[..10].to_string();
    let control_name = format!("erpx_test_{token}_control_db");
    let holding_name = format!("erpx_test_{token}_h001_db");
    let pos_name = format!("erpx_test_{token}_h001_pos_db");
    let admin_options = PgConnectOptions::from_str(&admin_url).expect("invalid test admin URL");
    let mut admin = sqlx::PgConnection::connect_with(&admin_options)
        .await
        .unwrap();
    for name in [&control_name, &holding_name, &pos_name] {
        sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE DATABASE \"{name}\" TEMPLATE template0"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
    }
    let control_config =
        DatabaseConfig::from_options(admin_options.clone().database(&control_name)).unwrap();
    let holding_config =
        DatabaseConfig::from_options(admin_options.clone().database(&holding_name)).unwrap();
    let pos_config =
        DatabaseConfig::from_options(admin_options.clone().database(&pos_name)).unwrap();
    let limits = PoolLimits {
        max_connections: 4,
        acquire_timeout: Duration::from_secs(5),
    };
    let control = connect_pool(&control_config, limits).await.unwrap();
    let holding = connect_pool(&holding_config, limits).await.unwrap();
    let pos = connect_pool(&pos_config, limits).await.unwrap();
    migrate(&control, MigrationTrack::Control).await;
    migrate(&holding, MigrationTrack::HoldingWrite).await;
    migrate(&pos, MigrationTrack::HoldingWrite).await;
    {
        let mut c = pos.raw().acquire().await.unwrap();
        sqlx::query("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES($1,'company','acme','Acme',NULL,$1,NULL,'active')")
            .bind(COMPANY).execute(&mut *c).await.unwrap();
        sqlx::query("INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) VALUES('prop-1',$1,'branch','Riverside','2026-11-04','open','{}',1,'maker',1)")
            .bind(COMPANY).execute(&mut *c).await.unwrap();
        sqlx::query("INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES('res-1','prop-1','reservation','{\"number\":\"BK-1\"}',1,1)")
            .execute(&mut *c).await.unwrap();
        sqlx::query("INSERT INTO pms_booking_payments(id,property_id,reservation_id,company_id,holding_slug,account_id,livemode,amount_minor,currency,checkout_id,checkout_url,status,expires_at,created_at,updated_at) VALUES('pay-1','prop-1','res-1',$1,'acme','acct-pos',true,5000,'THB','cs-pos','https://pay.example/cs-pos','confirmed',99,1,1)")
            .bind(COMPANY).execute(&mut *c).await.unwrap();
        sqlx::query("INSERT INTO pms_booking_payments(id,property_id,reservation_id,company_id,holding_slug,account_id,livemode,amount_minor,currency,checkout_id,checkout_url,status,expires_at,created_at,updated_at) VALUES('pay-2','prop-1','res-1','other-co','acme','acct-pos-2',true,5000,'THB','cs-pos-2','https://pay.example/cs-pos-2','confirmed',99,1,1)")
            .execute(&mut *c).await.unwrap();
        sqlx::query("INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) VALUES('prop-2','other-co','branch','Harbor','2026-11-04','open','{}',1,'maker',1)")
            .execute(&mut *c).await.unwrap();
        sqlx::query("INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES('res-2','prop-2','reservation','{\"number\":\"BK-2\"}',1,1)")
            .execute(&mut *c).await.unwrap();
        sqlx::query("INSERT INTO pms_booking_payments(id,property_id,reservation_id,company_id,holding_slug,account_id,livemode,amount_minor,currency,checkout_id,checkout_url,status,expires_at,created_at,updated_at) VALUES('pay-4','prop-2','res-2','other-co','other','acct-4',true,5000,'THB','cs-4','https://pay.example/cs-4','confirmed',99,1,1)")
            .execute(&mut *c).await.unwrap();
    }
    let now = now_ms();
    seed(&control, &holding, now).await;
    let (req_state, req_amt, req_upd, pay_status, pay_upd, req_count) = {
        let mut c = holding.raw().acquire().await.unwrap();
        let req_state: String =
            sqlx::query_scalar("SELECT state FROM pms_booking_refund_requests WHERE id='req-1'")
                .fetch_one(&mut *c)
                .await
                .unwrap();
        let req_amt: i64 = sqlx::query_scalar(
            "SELECT amount_minor FROM pms_booking_refund_requests WHERE id='req-1'",
        )
        .fetch_one(&mut *c)
        .await
        .unwrap();
        let req_upd: i64 = sqlx::query_scalar(
            "SELECT updated_at FROM pms_booking_refund_requests WHERE id='req-1'",
        )
        .fetch_one(&mut *c)
        .await
        .unwrap();
        let pay_status: String =
            sqlx::query_scalar("SELECT status FROM pms_booking_payments WHERE id='pay-1'")
                .fetch_one(&mut *c)
                .await
                .unwrap();
        let pay_upd: i64 =
            sqlx::query_scalar("SELECT updated_at FROM pms_booking_payments WHERE id='pay-1'")
                .fetch_one(&mut *c)
                .await
                .unwrap();
        let req_count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM pms_booking_refund_requests")
                .fetch_one(&mut *c)
                .await
                .unwrap();
        (
            req_state,
            req_amt,
            req_upd,
            pay_status,
            pay_upd,
            req_count,
        )
    };

    let config = serde_json::json!({
        "version": 1,
        "mode": "test",
        "environment": "development",
        "transport": "direct-loopback",
        "listen": format!("127.0.0.1:{PORT}"),
        "accountHost": "account.e2e.test",
        "requireEmailVerification": false,
        "passwordWorkers": 1,
        "maximumRequests": 16,
        "requestTimeoutMs": 10000,
        "control": { "url": format!("postgresql://erpx_test_admin:{db_password}@127.0.0.1:5432/{control_name}") },
        "holdings": [{
            "holdingId": "h001",
            "slug": "acme",
            "host": HOST,
            "writeBinding": "HOLDING_H001_DB",
            "readBinding": "HOLDING_H001_READ_DB",
            "filesBinding": "HOLDING_H001_FILES",
            "database": { "url": format!("postgresql://erpx_test_admin:{db_password}@127.0.0.1:5432/{holding_name}") },
            "productDatabases": [{
                "product": "pos",
                "database": { "url": format!("postgresql://erpx_test_admin:{db_password}@127.0.0.1:5432/{pos_name}") }
            }]
        }],
        "operationsCompanies": [{ "holdingId": "h001", "companyId": COMPANY }],
        "posCompanies": [{ "holdingId": "h001", "companyId": COMPANY }],
        "crmCompanies": [{ "holdingId": "h001", "companyId": COMPANY }],
        "commerceCompanies": [{ "holdingId": "h001", "companyId": COMPANY }]
    });
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private.json");
    std::fs::write(&path, serde_json::to_string(&config).unwrap()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    let socket_path = dir.path().join("clamd.sock");
    let definitions = dir.path().join("clamav-definitions");
    std::fs::create_dir(&definitions).unwrap();
    std::fs::write(definitions.join("daily.cvd"), b"synthetic").unwrap();
    let clamd = tokio::net::UnixListener::bind(&socket_path).unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = clamd.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut request_bytes = Vec::new();
                let mut buf = [0u8; 64];
                loop {
                    let Ok(n) = stream.read(&mut buf).await else {
                        return;
                    };
                    if n == 0 {
                        break;
                    }
                    request_bytes.extend_from_slice(&buf[..n]);
                    if request_bytes.contains(&0) || request_bytes.len() > 64 {
                        break;
                    }
                }
                let request = String::from_utf8_lossy(&request_bytes);
                let response: &[u8] = if request.contains("PING") {
                    b"PONG\0"
                } else {
                    b"ClamAV 1.5.4/1\0"
                };
                let _ = stream.write_all(response).await;
            });
        }
    });
    let preview_bin = std::env::current_exe().unwrap();
    let binary =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/debug/erpx-server");
    assert!(
        std::net::TcpStream::connect(("127.0.0.1", PORT)).is_err(),
        "port {PORT} already listening before spawn; stale native test service"
    );
    let mut child = ServerChild(std::process::Command::new(&binary)
        .arg("private-api")
        .arg("--test-config")
        .arg(&path)
        .env("ERPX_CLAMD_SOCKET", &socket_path)
        .env("ERPX_CLAMAV_DATABASE_DIR", &definitions)
        .env("ERPX_CLAMAV_VERSION", "1.5.4")
        .env("ERPX_FILES_PREVIEW_BIN", &preview_bin)
        .env("ERPX_HEIF_CONVERT", &preview_bin)
        .env("ERPX_PDFTOPPM_BIN", &preview_bin)
        .env("ERPX_ATTACHMENTS_V2", "false")
        .env("ERPX_ATTACHMENT_UPLOAD_FREEZE", "false")
        .env_remove("ERPX_DATA_DIR")
        .env_remove("ERPX_DATABASE_MANIFEST")
        .env_remove("ERPX_RESTORE_BARRIER_CONFIG")
        .env_remove("ERPX_CLAMD_COMMAND_TIMEOUT_MS")
        .env_remove("ERPX_CLAMAV_MAX_DEFINITION_AGE_MS")
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("native test service spawns"));
    let stderr = Arc::new(std::sync::Mutex::new(String::new()));
    {
        let stderr = stderr.clone();
        let mut err = child.0.stderr.take();
        std::thread::spawn(move || {
            use std::io::Read;
            let mut buf = [0u8; 4096];
            if let Some(err) = err.as_mut() {
                while let Ok(n) = err.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    let mut guard = stderr.lock().unwrap();
                    guard.push_str(&String::from_utf8_lossy(&buf[..n]));
                    if guard.len() > 8000 {
                        let overflow = guard.len() - 8000;
                        guard.drain(..overflow);
                    }
                }
            }
        });
    }
    let dead = Arc::new(AtomicBool::new(false));
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    loop {
        if let Ok(Some(_)) = child.0.try_wait() {
            let log = stderr.lock().unwrap().clone();
            panic!("native test service exited during boot: {log}");
        }
        match TcpStream::connect(("127.0.0.1", PORT)).await {
            Ok(_) => break,
            Err(_) if std::time::Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(100)).await
            }
            Err(error) => panic!("native test service never listened: {error}"),
        }
    }
    assert!(
        matches!(child.0.try_wait(), Ok(None)),
        "native test service exited during boot"
    );
    assert!(
        !dead.load(Ordering::SeqCst),
        "native test service exited during boot"
    );
    {
        let mut c = control.raw().acquire().await.unwrap();
        sqlx::query("INSERT INTO runtime_health(service,heartbeat_at,details_json) VALUES('jobs',$1,'{\"attachments\":{\"ready\":true,\"uploadFrozen\":false}}') ON CONFLICT (service) DO UPDATE SET heartbeat_at=EXCLUDED.heartbeat_at,details_json=EXCLUDED.details_json")
            .bind(now_ms()).execute(&mut *c).await.unwrap();
    }
    // Health gate before exercising the route.
    let (health, health_body, _) = call(PORT, "/api/health", None).await;
    assert_eq!(health, 200, "{health_body}");

    let (status, value, head) = call(
        PORT,
        "/api/v1/holdings/acme/pms/booking-refunds/context?request=req-1",
        Some(TOKEN_CHILD),
    )
    .await;
    assert_eq!(status, 200, "{value}");
    assert_eq!(value["data"]["id"], "req-1");
    assert_eq!(value["data"]["payment_id"], "pay-1");
    assert_eq!(value["data"]["amount_minor"], 2000);
    assert_eq!(value["data"]["property_id"], "prop-1");
    assert_eq!(value["data"]["account_id"], "acct-pos");
    assert_eq!(value["data"]["livemode"], true);
    assert_eq!(value["data"]["state"], "failed");
    assert!(head.contains("cache-control: private, no-store"));
    assert!(head.contains("referrer-policy: no-referrer"));

    let (absent, absent_value, _) = call(
        PORT,
        "/api/v1/holdings/acme/pms/booking-refunds/context?request=nope",
        Some(TOKEN_CHILD),
    )
    .await;
    assert_eq!(absent, 404, "{absent_value}");
    assert_eq!(absent_value["error"]["code"], "PMS_REFUND_CONTEXT_ABSENT");

    let (foreign, foreign_value, _) = call(
        PORT,
        "/api/v1/holdings/acme/pms/booking-refunds/context?request=req-2",
        Some(TOKEN_CHILD),
    )
    .await;
    assert_eq!(foreign, 404, "{foreign_value}");
    assert_eq!(
        foreign_value["error"]["code"],
        "PMS_REFUND_CONTEXT_ABSENT"
    );

    let (other_hotel, other_hotel_value, _) = call(
        PORT,
        "/api/v1/holdings/acme/pms/booking-refunds/context?request=req-4",
        Some(TOKEN_CHILD),
    )
    .await;
    assert_eq!(other_hotel, 404, "{other_hotel_value}");
    assert_eq!(
        other_hotel_value["error"]["code"],
        "PMS_REFUND_CONTEXT_ABSENT"
    );

    let (unavailable_status, unavailable_value, _) = call(
        PORT,
        "/api/v1/holdings/acme/pms/booking-refunds/context?request=req-3",
        Some(TOKEN_CHILD),
    )
    .await;
    assert_eq!(unavailable_status, 503, "{unavailable_value}");
    assert!(matches!(
        unavailable_value["error"]["code"].as_str(),
        Some("PMS_REFUND_CONTEXT_UNAVAILABLE" | "PMS_UNAVAILABLE")
    ));

    let (bad, _, _) = call(
        PORT,
        "/api/v1/holdings/acme/pms/booking-refunds/context?unknown=1",
        Some(TOKEN_CHILD),
    )
    .await;
    assert_eq!(bad, 422);

    let (denied, _, _) = call(
        PORT,
        "/api/v1/holdings/acme/pms/booking-refunds/context?request=req-1",
        None,
    )
    .await;
    assert!(
        denied == 401 || denied == 404,
        "unauthenticated must not read: {denied}"
    );

    {
        let mut c = holding.raw().acquire().await.unwrap();
        let now_state: String =
            sqlx::query_scalar("SELECT state FROM pms_booking_refund_requests WHERE id='req-1'")
                .fetch_one(&mut *c)
                .await
                .unwrap();
        assert_eq!(now_state, req_state);
        let now_amt: i64 = sqlx::query_scalar(
            "SELECT amount_minor FROM pms_booking_refund_requests WHERE id='req-1'",
        )
        .fetch_one(&mut *c)
        .await
        .unwrap();
        assert_eq!(now_amt, req_amt);
        let now_upd: i64 = sqlx::query_scalar(
            "SELECT updated_at FROM pms_booking_refund_requests WHERE id='req-1'",
        )
        .fetch_one(&mut *c)
        .await
        .unwrap();
        assert_eq!(now_upd, req_upd);
        let now_pay_status: String =
            sqlx::query_scalar("SELECT status FROM pms_booking_payments WHERE id='pay-1'")
                .fetch_one(&mut *c)
                .await
                .unwrap();
        assert_eq!(now_pay_status, pay_status);
        let now_pay_upd: i64 =
            sqlx::query_scalar("SELECT updated_at FROM pms_booking_payments WHERE id='pay-1'")
                .fetch_one(&mut *c)
                .await
                .unwrap();
        assert_eq!(now_pay_upd, pay_upd);
        let now_count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM pms_booking_refund_requests")
                .fetch_one(&mut *c)
                .await
                .unwrap();
        assert_eq!(now_count, req_count);
        let foreign_state: String =
            sqlx::query_scalar("SELECT state FROM pms_booking_refund_requests WHERE id='req-2'")
                .fetch_one(&mut *c)
                .await
                .unwrap();
        assert_eq!(foreign_state, "failed");
        let other_hotel_state: String =
            sqlx::query_scalar("SELECT state FROM pms_booking_refund_requests WHERE id='req-4'")
                .fetch_one(&mut *c)
                .await
                .unwrap();
        assert_eq!(other_hotel_state, "failed");
        let guest_names: Vec<String> = sqlx::query_scalar(
            "SELECT data_json::jsonb->>'name' FROM pms_records WHERE id IN ('guest-1','guest-2') ORDER BY id",
        )
        .fetch_all(&mut *c)
        .await
        .unwrap();
        assert_eq!(
            guest_names,
            vec![
                "Shared Guest".to_owned(),
                "Shared Guest".to_owned()
            ]
        );
    }
    {
        let mut c = pos.raw().acquire().await.unwrap();
        let pos_account: String =
            sqlx::query_scalar("SELECT account_id FROM pms_booking_payments WHERE id='pay-1'")
                .fetch_one(&mut *c)
                .await
                .unwrap();
        assert_eq!(pos_account, "acct-pos");
    }

    let _ = child.0.kill();
    let _ = child.0.wait();
    control.close().await;
    holding.close().await;
    pos.close().await;
    for name in [&control_name, &holding_name, &pos_name] {
        sqlx::raw_sql(AssertSqlSafe(format!("DROP DATABASE IF EXISTS \"{name}\"")))
            .execute(&mut admin)
            .await
            .unwrap();
    }
}
