#![allow(dead_code)]
#[path = "../../support/runtime/private-session-config.rs"]
mod private_fixture;
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_client::{Transport, TransportResponse};
use erpx_forms_product_ui::{Config, FormError, FormPort, HttpFormPort, Submission};
use erpx_identity_access_server::public::SystemAuthenticationSecrets;
use erpx_platform_composition::private_development_api::{
    DevelopmentApiConfiguration, assemble_development_api,
};
use erpx_platform_runtime_server::public::http_support::serve;
use std::future::Future;
use std::io::{Read, Write};
use std::sync::Arc;
use std::time::Duration;

const REQUEST_DEADLINE: Duration = Duration::from_secs(60);
const QUERY_DEADLINE: Duration = Duration::from_secs(30);
const SEED_DEADLINE: Duration = Duration::from_secs(120);
const SETUP_DEADLINE: Duration = Duration::from_secs(300);
const ASSEMBLE_DEADLINE: Duration = Duration::from_secs(300);
const SHUTDOWN_DEADLINE: Duration = Duration::from_secs(30);
const RUNTIME_CLOSE_DEADLINE: Duration = Duration::from_secs(60);
const REEXEC_DEADLINE: Duration = Duration::from_secs(900);
const SOCKET_CONNECT_DEADLINE: Duration = Duration::from_secs(10);
const SOCKET_IO_DEADLINE: Duration = Duration::from_secs(30);

async fn bounded<T>(phase: &str, deadline: Duration, fut: impl Future<Output = T>) -> T {
    match tokio::time::timeout(deadline, fut).await {
        Ok(value) => value,
        Err(_) => panic!("{phase} exceeded {}s deadline", deadline.as_secs()),
    }
}

struct LoopbackTransport {
    addr: std::net::SocketAddr,
}

fn dechunk(body: &str) -> String {
    let mut out = String::new();
    let mut rest = body;
    loop {
        let Some(index) = rest.find("\r\n") else { break };
        let Ok(size) = usize::from_str_radix(rest[..index].trim(), 16) else { break };
        if size == 0 { break; }
        let start = index + 2;
        let Some(chunk) = rest.get(start..start + size) else { break };
        out.push_str(chunk);
        rest = rest.get(start + size + 2..).unwrap_or("");
    }
    if out.is_empty() { body.to_owned() } else { out }
}

impl LoopbackTransport {
    fn exchange(
        &self,
        method: &str,
        path: &str,
        host: &str,
        headers: &[(String, String)],
        body: Option<&str>,
    ) -> Result<TransportResponse, String> {
        if !self.addr.ip().is_loopback() {
            return Err("non-loopback dial address".to_owned());
        }
        let mut raw = format!("{method} {path} HTTP/1.1\r\nhost: {host}\r\n");
        for (name, value) in headers {
            if !name.eq_ignore_ascii_case("host") {
                raw.push_str(&format!("{name}: {value}\r\n"));
            }
        }
        if let Some(body) = body {
            raw.push_str(&format!("content-length: {}\r\n", body.len()));
        }
        raw.push_str("connection: close\r\n\r\n");
        if let Some(body) = body {
            raw.push_str(body);
        }
        let mut stream = std::net::TcpStream::connect_timeout(&self.addr, SOCKET_CONNECT_DEADLINE).map_err(|error| format!("forms transport connect failed: {error}"))?;
        stream.set_read_timeout(Some(SOCKET_IO_DEADLINE)).map_err(|error| format!("forms transport read timeout setup failed: {error}"))?;
        stream.set_write_timeout(Some(SOCKET_IO_DEADLINE)).map_err(|error| format!("forms transport write timeout setup failed: {error}"))?;
        stream.set_nodelay(true).map_err(|error| format!("forms transport nodelay setup failed: {error}"))?;
        stream.write_all(raw.as_bytes()).map_err(|error| format!("forms transport write failed: {error}"))?;
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).map_err(|error| format!("forms transport read failed: {error}"))?;
        let text = String::from_utf8_lossy(&bytes).to_string();
        let (head, rest) = text.split_once("\r\n\r\n").ok_or("missing header terminator")?;
        let status: u16 = head.lines().next().and_then(|line| line.split_whitespace().nth(1)).and_then(|value| value.parse().ok()).ok_or("missing status")?;
        let body = if head.to_ascii_lowercase().contains("transfer-encoding: chunked") { dechunk(rest) } else { rest.to_owned() };
        Ok(TransportResponse { status, body })
    }

    fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<&str>,
    ) -> Result<TransportResponse, String> {
        let rest = url.strip_prefix("https://").ok_or("off-list destination")?;
        let slash = rest.find('/').ok_or("missing path")?;
        let authority = &rest[..slash];
        const ALLOWED: [&str; 2] = ["acme.example.test", "northstar.example.test"];
        if authority.is_empty()
            || authority.contains(['@', '?', '#'])
            || authority.chars().any(|ch| ch.is_whitespace() || ch.is_control())
            || !ALLOWED.iter().any(|allowed| authority.eq_ignore_ascii_case(allowed))
        {
            return Err("off-list destination".to_owned());
        }
        self.exchange(method, &rest[slash..], authority, headers, body)
    }

    fn raw_get(&self, path: &str, host: &str) -> Result<TransportResponse, String> {
        self.exchange("GET", path, host, &[], None)
    }
}

impl Transport for LoopbackTransport {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.send("GET", url, headers, None)
    }
    fn post(&self, url: &str, headers: &[(String, String)], body: &str) -> Result<TransportResponse, String> {
        self.send("POST", url, headers, Some(body))
    }
    fn patch(&self, url: &str, headers: &[(String, String)], body: &str) -> Result<TransportResponse, String> {
        self.send("PATCH", url, headers, Some(body))
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}

const MARKETING_PUBLIC_CONFIG: &str = "{\"privateBaseUrl\":\"http://127.0.0.1:43119\",\"timeoutMs\":5000,\"holdings\":[{\"origin\":\"https://acme.example.test\",\"holdingSlug\":\"acme\",\"holdingId\":\"h001\",\"companyId\":\"company\"},{\"origin\":\"https://northstar.example.test\",\"holdingSlug\":\"northstar\",\"holdingId\":\"h002\",\"companyId\":\"northstar-company\"}]}";

fn ensure_env() {
    static GATE: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    let gate = GATE.get_or_init(|| std::sync::Mutex::new(()));
    let _guard = gate.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if std::env::var("ERPX_NATIVE_MARKETING_PUBLIC_CONFIG").as_deref() == Ok(MARKETING_PUBLIC_CONFIG) {
        return;
    }
    let mut child = std::process::Command::new(std::env::current_exe().expect("test binary path"))
        .env("ERPX_NATIVE_MARKETING_PUBLIC_CONFIG", MARKETING_PUBLIC_CONFIG)
        .args(std::env::args().skip(1))
        .spawn()
        .expect("re-exec test binary");
    let started = std::time::Instant::now();
    loop {
        match child.try_wait().expect("re-exec test binary status") {
            Some(status) => std::process::exit(status.code().unwrap_or(1)),
            None if started.elapsed() <= REEXEC_DEADLINE => {
                std::thread::sleep(Duration::from_millis(100))
            }
            None => {
                let _ = child.kill();
                let _ = child.wait();
                eprintln!("forms live re-exec exceeded {}s deadline; child terminated", REEXEC_DEADLINE.as_secs());
                std::process::exit(124);
            }
        }
    }
}

async fn seed(pool: &erpx_platform_runtime_server::public::postgres::DatabasePool) {
    let now = now_ms();
    let expires = now + 86_400_000;
    sqlx::query("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)VALUES('branch-1','branch','branch-1','Branch 1','company','company',NULL,'active') ON CONFLICT DO NOTHING")
        .execute(pool.raw())
        .await
        .unwrap();
    sqlx::query("INSERT INTO marketing_campaigns(id,company_id,code,name,created_by,created_at)VALUES('campaign-1','company','FORMS-LIVE','Forms live campaign','synthetic-fixture',$1) ON CONFLICT DO NOTHING")
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
    sqlx::query("INSERT INTO marketing_campaigns(id,company_id,code,name,created_by,created_at)VALUES('campaign-foreign','northstar-company','FORMS-FOREIGN','Foreign forms campaign','synthetic-fixture',$1) ON CONFLICT DO NOTHING")
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
    sqlx::query("INSERT INTO marketing_assets(id,company_id,kind,name,configuration_json,preview_json,status,created_by,reviewed_by,version,created_at,updated_at)VALUES('form-1','company','form','Forms Live Contact','{\"consentRequired\":true}','{\"headline\":\"Forms live headline\",\"summary\":\"Forms live summary\"}','active','synthetic-fixture','synthetic-fixture',2,$1,$1) ON CONFLICT DO NOTHING")
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
    sqlx::query("INSERT INTO marketing_assets(id,company_id,kind,name,configuration_json,preview_json,status,created_by,reviewed_by,version,created_at,updated_at)VALUES('form-draft','company','form','Forms Draft Contact','{\"consentRequired\":true}','{\"headline\":\"Draft\"}','draft','synthetic-fixture',NULL,1,$1,$1) ON CONFLICT DO NOTHING")
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
    for (package, event) in [("sales", "forms-live-sales-grant"), ("sales-marketing", "forms-live-marketing-grant")] {
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at)VALUES('company',$1,1,'active',$2,$3,1,'Synthetic reviewed purchase','public synthetic evidence',$2) ON CONFLICT DO NOTHING")
            .bind(package)
            .bind(now - 86_400_000)
            .bind(expires)
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query("INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)SELECT $1,'company',$2,'fixture-a','synthetic-forms-request',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),$3 FROM company_package_grants WHERE company_id='company'AND package_id=$2")
            .bind(event)
            .bind(package)
            .bind(now)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
}

async fn totals(db: &sqlx::PgPool) -> (i64, i64, i64) {
    bounded("forms totals query", QUERY_DEADLINE, async {
        sqlx::query_as(
            "SELECT (SELECT count(*) FROM marketing_lead_candidates WHERE form_id='form-1'),(SELECT count(*) FROM marketing_public_receipts),(SELECT count(*) FROM marketing_engagement_events e JOIN marketing_lead_candidates c ON c.id=e.candidate_id WHERE c.form_id='form-1')",
        )
        .fetch_one(db)
        .await
    })
    .await
    .unwrap()
}

fn config(slug: &str, form_id: &str, host: &str) -> Config {
    let origin = format!("https://{host}");
    Config::new(origin.clone(), slug, form_id).with_origin(origin)
}

fn submission(campaign_id: Option<&str>) -> Submission {
    Submission {
        contact_name: "Forms Live Contact".to_owned(),
        contact_detail: "forms-live@example.test".to_owned(),
        brief: "Forms live round trip brief".to_owned(),
        consent: true,
        source: "referral".to_owned(),
        campaign_id: campaign_id.map(str::to_owned),
    }
}

async fn load(addr: std::net::SocketAddr, cfg: Config) -> Result<erpx_forms_product_ui::Presentation, FormError> {
    bounded("forms load request", REQUEST_DEADLINE, tokio::task::spawn_blocking(move || HttpFormPort::new(LoopbackTransport { addr }).load(&cfg))).await.expect("forms load task")
}

async fn submit(addr: std::net::SocketAddr, cfg: Config, version: i64, body: Submission, key: &str) -> Result<erpx_forms_product_ui::Receipt, FormError> {
    let key = key.to_owned();
    bounded("forms submit request", REQUEST_DEADLINE, tokio::task::spawn_blocking(move || HttpFormPort::new(LoopbackTransport { addr }).submit(&cfg, version, &body, &key))).await.expect("forms submit task")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn forms_live_round_trip_postgres() {
    ensure_env();
    review::account::with_system(|system| async move {
        let p = bounded("forms fixture setup", SETUP_DEADLINE, review::setup_with_finance(system, false)).await;
        bounded("forms seed", SEED_DEADLINE, seed(&p.system.holdings[0])).await;
        bounded("forms northstar seed", QUERY_DEADLINE, async {
            sqlx::query("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)VALUES('northstar-company','company','northstar','Synthetic Northstar',NULL,'northstar-company',NULL,'active') ON CONFLICT DO NOTHING")
                .execute(p.system.holdings[1].raw())
                .await
        })
        .await
        .unwrap();
        let mut document = bounded("forms private document", SETUP_DEADLINE, private_fixture::document(&p.system.control, &p.system.holdings)).await;
        document["operationsCompanies"] = serde_json::json!([
            {"holdingId": "h001", "companyId": "company"},
            {"holdingId": "h002", "companyId": "northstar-company"}
        ]);
        document["financeJournalReads"] = serde_json::json!([
            {"holdingId": "h001", "companyId": "company"},
            {"holdingId": "h002", "companyId": "northstar-company"}
        ]);
        let configuration = DevelopmentApiConfiguration::parse(&document.to_string()).unwrap();
        let listener = bounded("forms listener bind", SOCKET_CONNECT_DEADLINE, async { tokio::net::TcpListener::bind("127.0.0.1:0").await }).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let runtime = bounded("forms runtime assemble", ASSEMBLE_DEADLINE, assemble_development_api(
            configuration,
            p.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        ))
        .await
        .unwrap();
        let router = runtime.router();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let db_pool = p.system.holdings[0].clone();
        let other_pool = p.system.holdings[1].clone();
        let result = tokio::spawn(async move {
        let db = db_pool.raw();
        let other_db = other_pool.raw();
        let acme = |form_id: &str| config("acme", form_id, "acme.example.test");
        assert_eq!(totals(db).await, (0, 0, 0));
        assert_eq!(totals(other_db).await, (0, 0, 0));
        assert!(addr.ip().is_loopback());
        bounded("forms forged-host request", REQUEST_DEADLINE, tokio::task::spawn_blocking(move || {
            let transport = LoopbackTransport { addr };
            let forged = transport.raw_get("/api/public/marketing/acme/form-1", &addr.to_string()).unwrap();
            assert_eq!(forged.status, 404, "{}", forged.body);
            assert_eq!(forged.body, "Not Found");
            let valid = transport.get("https://acme.example.test/api/public/marketing/acme/form-1", &[]).unwrap();
            assert_eq!(valid.status, 200, "{}", valid.body);
            assert!(valid.body.contains("\"id\":\"form-1\""), "{}", valid.body);
            let admitted_missing = transport.get("https://acme.example.test/api/public/marketing/acme/form-missing", &[]).unwrap();
            assert_eq!(admitted_missing.status, 404, "{}", admitted_missing.body);
            assert!(admitted_missing.body.contains("NOT_FOUND"), "{}", admitted_missing.body);
            assert!(
                transport
                    .get(
                        "https://evil.example.test/api/public/marketing/acme/form-1",
                        &[("host".to_owned(), "acme.example.test".to_owned())],
                    )
                    .is_err()
            );
        })).await.expect("forms forged-host task");
        let off_list = load(addr, config("acme", "form-1", "evil.example.test"))
            .await
            .unwrap_err();
        assert!(matches!(off_list, FormError::Unavailable(_)), "{off_list:?}");
        assert_eq!(totals(db).await, (0, 0, 0));
        assert_eq!(totals(other_db).await, (0, 0, 0));

        let presentation = load(addr, acme("form-1")).await.unwrap();
        assert_eq!(presentation.id, "form-1");
        assert_eq!(presentation.name, "Forms Live Contact");
        assert_eq!(presentation.version, 2);
        assert_eq!(presentation.headline.as_deref(), Some("Forms live headline"));
        assert_eq!(presentation.summary.as_deref(), Some("Forms live summary"));
        assert!(!presentation.approved_text);

        let receipt = submit(addr, acme("form-1"), presentation.version, submission(Some("campaign-1")), "forms-live-submit-1").await.unwrap();
        assert_eq!(receipt.status, "pending");
        assert!(!receipt.id.is_empty());
        let stored: (String, String, i64, String, String) = bounded("forms stored candidate query", QUERY_DEADLINE, async {
            sqlx::query_as(
                "SELECT company_id,branch_id,form_version,status,contact_name FROM marketing_lead_candidates WHERE id=$1",
            )
            .bind(&receipt.id)
            .fetch_one(db)
            .await
        })
        .await
        .unwrap();
        assert_eq!(
            stored,
            (
                "company".to_owned(),
                "branch-1".to_owned(),
                2,
                "pending".to_owned(),
                "Forms Live Contact".to_owned()
            )
        );
        let attribution: String = bounded("forms attribution query", QUERY_DEADLINE, async {
            sqlx::query_scalar("SELECT attribution_json FROM marketing_lead_candidates WHERE id=$1")
                .bind(&receipt.id)
                .fetch_one(db)
                .await
        })
        .await
        .unwrap();
        assert!(attribution.contains("\"campaignId\":\"campaign-1\""), "{attribution}");
        assert!(attribution.contains("\"source\":\"referral\""), "{attribution}");
        assert!(attribution.contains("\"formId\":\"form-1\""), "{attribution}");
        assert_eq!(totals(db).await, (1, 1, 1));
        assert_eq!(totals(other_db).await, (0, 0, 0));

        let replayed = submit(addr, acme("form-1"), presentation.version, submission(Some("campaign-1")), "forms-live-submit-1").await.unwrap();
        assert_eq!(replayed, receipt);
        assert_eq!(totals(db).await, (1, 1, 1));

        let mut changed = submission(Some("campaign-1"));
        changed.brief = "Changed forms live brief".to_owned();
        let conflict = submit(addr, acme("form-1"), presentation.version, changed, "forms-live-submit-1").await.unwrap_err();
        assert!(matches!(conflict, FormError::Unavailable(_)), "{conflict:?}");
        assert_eq!(conflict.message(), "This submission key belongs to a different form.");
        assert_eq!(totals(db).await, (1, 1, 1));

        let campaign = submit(addr, acme("form-1"), presentation.version, submission(Some("campaign-missing")), "forms-live-denied-campaign").await.unwrap_err();
        assert!(matches!(campaign, FormError::Campaign(_)), "{campaign:?}");
        assert_eq!(totals(db).await, (1, 1, 1));

        let stale = submit(addr, acme("form-1"), presentation.version - 1, submission(None), "forms-live-denied-stale").await.unwrap_err();
        assert!(matches!(stale, FormError::Conflict(_)), "{stale:?}");
        assert_eq!(totals(db).await, (1, 1, 1));

        let missing = load(addr, acme("form-missing")).await.unwrap_err();
        assert!(matches!(missing, FormError::NotFound(_)), "{missing:?}");
        let missing_submit = submit(addr, acme("form-missing"), 1, submission(None), "forms-live-denied-missing").await.unwrap_err();
        assert!(matches!(missing_submit, FormError::Gone(_)), "{missing_submit:?}");
        assert_eq!(totals(db).await, (1, 1, 1));

        let draft = load(addr, acme("form-draft")).await.unwrap_err();
        assert!(matches!(draft, FormError::Gone(_)), "{draft:?}");
        let draft_submit = submit(addr, acme("form-draft"), 1, submission(None), "forms-live-denied-draft").await.unwrap_err();
        assert!(matches!(draft_submit, FormError::Gone(_)), "{draft_submit:?}");
        assert_eq!(totals(db).await, (1, 1, 1));

        let foreign = load(addr, config("northstar", "form-1", "northstar.example.test")).await.unwrap_err();
        assert!(matches!(foreign, FormError::NotFound(_)), "{foreign:?}");
        let foreign_submit = submit(addr, config("northstar", "form-1", "northstar.example.test"), 2, submission(None), "forms-live-denied-foreign").await.unwrap_err();
        assert!(matches!(foreign_submit, FormError::Gone(_)), "{foreign_submit:?}");
        assert_eq!(totals(db).await, (1, 1, 1));
        assert_eq!(totals(other_db).await, (0, 0, 0));

        let foreign_campaign = submit(addr, acme("form-1"), presentation.version, submission(Some("campaign-foreign")), "forms-live-denied-foreign-campaign").await.unwrap_err();
        assert!(matches!(foreign_campaign, FormError::Campaign(_)), "{foreign_campaign:?}");
        assert_eq!(totals(db).await, (1, 1, 1));
        assert_eq!(totals(other_db).await, (0, 0, 0));

        let mismatched = load(addr, config("acme", "form-1", "northstar.example.test")).await.unwrap_err();
        assert!(matches!(mismatched, FormError::NotFound(_)), "{mismatched:?}");
        let mismatched_submit = submit(addr, config("acme", "form-1", "northstar.example.test"), 2, submission(None), "forms-live-denied-mismatched").await.unwrap_err();
        assert!(matches!(mismatched_submit, FormError::Unavailable(_)), "{mismatched_submit:?}");
        assert_eq!(totals(db).await, (1, 1, 1));
        assert_eq!(totals(other_db).await, (0, 0, 0));

        let reread = load(addr, acme("form-1")).await.unwrap();
        assert_eq!(reread.version, presentation.version);
        assert_eq!(totals(db).await, (1, 1, 1));
        assert_eq!(totals(other_db).await, (0, 0, 0));
        }).await;
        server.abort();
        if tokio::time::timeout(SHUTDOWN_DEADLINE, server).await.is_err() {
            eprintln!("forms server shutdown exceeded {}s deadline", SHUTDOWN_DEADLINE.as_secs());
        }
        if tokio::time::timeout(RUNTIME_CLOSE_DEADLINE, runtime.close()).await.is_err() {
            eprintln!("forms runtime close exceeded {}s deadline", RUNTIME_CLOSE_DEADLINE.as_secs());
        }
        match result {
            Ok(()) => {}
            Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
            Err(error) => panic!("forms live round-trip body was cancelled: {error}"),
        }
    }).await;
}
