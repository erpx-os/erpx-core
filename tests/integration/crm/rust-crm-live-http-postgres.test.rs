#![allow(dead_code)]
#[path = "../../support/runtime/private-session-config.rs"]
mod private_fixture;
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_identity_access_server::public::SystemAuthenticationSecrets;
use erpx_platform_composition::private_development_api::{
    DevelopmentApiConfiguration, assemble_development_api,
};
use erpx_platform_runtime_server::public::http_support::serve;
use erpx_platform_shared_server::public::Clock;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const LEAD: &str = r#"{"branchId":"branch-1","title":"CRM live round trip","contactName":"Live Contact","contactDetail":"live@example.test","source":"referral","brief":"Live round trip brief","dueDate":"2026-12-20"}"#;
const DENIED_LEAD: &str = r#"{"branchId":"branch-1","title":"CRM denied attempt","contactName":"Live Contact","contactDetail":"live@example.test","source":"referral","brief":"Live round trip brief","dueDate":"2026-12-20"}"#;
const CLOSE_LEAD: &str = r#"{"action":"disqualify","expectedVersion":1,"reason":"Customer confirmed no need"}"#;
const CLOSE_CHANGED: &str = r#"{"action":"disqualify","expectedVersion":1,"reason":"Customer confirmed demand"}"#;

async fn seed(p: &review::Prepared) {
    let pool = &p.system.holdings[0];
    let now = p.system.scenario.clock.now().get();
    let expires = now + 3_600_000;
    sqlx::raw_sql(
        "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES('*','custom_crm_journey','Synthetic CRM journey',false,1,'active') ON CONFLICT DO NOTHING;\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','custom_crm_journey',1,'[\"commerce.read\",\"commerce.sales\",\"module.crm.read\"]','[]','[\"holding\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING;\
         INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)VALUES('branch-1','branch','branch-1','Branch 1','company','company',NULL,'active') ON CONFLICT DO NOTHING;",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at)VALUES('crm-person-a','fixture-a','company','Synthetic CRM seller','TH','active',1,'synthetic-fixture',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at)VALUES('crm-engagement-a','crm-person-a','company','employee','salaried','active','2026-01-01',NULL,'CRM seller','THB',1,'synthetic-fixture',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version)VALUES('company','fixture-a','local:fixture-a','crm-person-a','active','local',1) ON CONFLICT DO NOTHING;",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)\
         VALUES('crm-fixture-a','fixture-a','custom_crm_journey','[\"crm\"]','company',$1,$2,3,'holding')",
    )
    .bind(0_i64)
    .bind(expires)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "UPDATE active_work_contexts SET assignment_id='crm-fixture-a',assignment_version=3,revision=7,expires_at=$1,updated_at=$2 WHERE user_id='fixture-a'",
    )
    .bind(expires)
    .bind(now)
    .execute(pool.raw())
    .await
    .unwrap();
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::query("INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at)VALUES('company','sales',1,'active',$1,$2,1,'Synthetic reviewed sales purchase','public synthetic evidence',$1)").bind(now).bind(expires).execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)SELECT 'crm-journey-origin-grant','company','sales','fixture-a','synthetic-crm-request',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),$1 FROM company_package_grants WHERE company_id='company'AND package_id='sales'").bind(now).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
}

fn request_host(method: &str, path: &str, host: &str, token: &str, assignment: &str, key: Option<&str>, body: Option<&str>) -> String {
    let mut raw = format!(
        "{method} {path} HTTP/1.1\r\nhost: {host}\r\ncookie: __Host-erpx-product={token}\r\norigin: https://{host}\r\nx-erpx-context-company: company\r\nx-erpx-context-assignment: {assignment}\r\nx-erpx-context-revision: 7\r\nx-erpx-context-assignment-version: 3\r\n"
    );
    if let Some(key) = key {
        raw.push_str(&format!("idempotency-key: {key}\r\n"));
    }
    if let Some(body) = body {
        raw.push_str(&format!("content-type: application/json\r\ncontent-length: {}\r\n", body.len()));
    }
    raw.push_str("connection: close\r\n\r\n");
    if let Some(body) = body {
        raw.push_str(body);
    }
    raw
}

fn request(method: &str, path: &str, token: &str, assignment: &str, key: Option<&str>, body: Option<&str>) -> String {
    request_host(method, path, "acme.example.test", token, assignment, key, body)
}

async fn counts(db: &sqlx::PgPool, lead: &str, key: &str) -> (i64, i64, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM crm_leads WHERE id=$1),(SELECT count(*) FROM command_receipts WHERE command_id=$2),(SELECT count(*) FROM audit_events WHERE command_id=$2),(SELECT count(*) FROM outbox_events WHERE command_id=$2)",
    )
    .bind(lead)
    .bind(key)
    .fetch_one(db)
    .await
    .unwrap()
}

fn decode_chunked(body: &str) -> String {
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

async fn call(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream.write_all(raw.as_bytes()).await.unwrap();
    let mut bytes = Vec::new();
    tokio::time::timeout(std::time::Duration::from_secs(30), stream.read_to_end(&mut bytes))
        .await
        .expect("read timeout")
        .expect("read response");
    let text = String::from_utf8_lossy(&bytes).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status: u16 = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
        .unwrap();
    let body = if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        decode_chunked(body)
    } else {
        body.to_owned()
    };
    (
        status,
        serde_json::from_str(&body).unwrap_or(serde_json::Value::Null),
    )
}

fn has_lead(value: &serde_json::Value, id: &str) -> bool {
    value["data"]["items"]
        .as_array()
        .map(|items| items.iter().any(|item| item["id"] == id))
        .unwrap_or(false)
}

#[tokio::test]
async fn crm_live_round_trip_over_private_api_http() {
    async fn exercise(p: review::Prepared, addr: std::net::SocketAddr) {
        let maker = p.maker_token.expose().to_owned();
        let reviewer = p.reviewer_token.expose().to_owned();
        let db = p.system.holdings[0].raw();

        let (status, initial) = call(
            addr,
            request("GET", "/api/v1/holdings/acme/crm/leads", &maker, "crm-fixture-a", None, None),
        )
        .await;
        assert_eq!(status, 200, "{initial}");
        assert_eq!(initial["context"]["userId"], "fixture-a");
        assert_eq!(initial["context"]["companyId"], "company");
        assert_eq!(initial["context"]["assignmentId"], "crm-fixture-a");
        assert_eq!(initial["context"]["role"], "custom_crm_journey");
        assert_eq!(initial["data"]["canCreate"], true);
        assert!(!has_lead(&initial, "lead-crm-live-create-1"));

        for (key, expected, code) in [
            ("crm-unstamped", 422, "CRM_CONTEXT_REQUIRED"),
            ("crm-stale", 409, "WORK_CONTEXT_CHANGED"),
        ] {
            let raw = request("POST", "/api/v1/holdings/acme/crm/leads", &maker, "crm-fixture-a", Some(key), Some(LEAD));
            let raw = if expected == 422 {
                raw.split("\r\n").filter(|line| !line.starts_with("x-erpx-context-")).collect::<Vec<_>>().join("\r\n")
            } else {
                raw.replace("x-erpx-context-revision: 7", "x-erpx-context-revision: 6")
            };
            let (status, denied) = call(addr, raw).await;
            assert_eq!(status, expected, "{denied}");
            assert_eq!(denied["error"]["code"], code);
            assert_eq!(counts(db, &format!("lead-{key}"), key).await, (0, 0, 0, 0));
        }

        let invalid_raw = request(
            "POST",
            "/api/v1/holdings/acme/crm/leads",
            "invalid-session",
            "crm-fixture-a",
            Some("crm-invalid-cookie"),
            Some(LEAD),
        )
        .replacen("\r\n\r\n", "\r\nx-erpx-context-user: fixture-a\r\n\r\n", 1);
        let (status, invalid) = call(addr, invalid_raw).await;
        assert_eq!(status, 401, "{invalid}");
        assert_eq!(invalid["error"]["code"], "UNAUTHENTICATED");
        assert_eq!(
            counts(db, "lead-crm-invalid-cookie", "crm-invalid-cookie").await,
            (0, 0, 0, 0)
        );

        for (label, cookie, key, expected, code) in [
            (
                "bare",
                "cookie: __Host-erpx-product",
                "crm-bare-cookie",
                422,
                "INVALID_COOKIE_HEADER",
            ),
            (
                "empty",
                "cookie: __Host-erpx-product=",
                "crm-empty-cookie",
                401,
                "UNAUTHENTICATED",
            ),
            (
                "duplicate",
                "cookie: __Host-erpx-product=abc; __Host-erpx-product=def",
                "crm-duplicate-cookie",
                422,
                "AMBIGUOUS_COOKIE_HEADER",
            ),
            (
                "non-utf8",
                "cookie: __Host-erpx-product=\u{e9}",
                "crm-nonutf8-cookie",
                422,
                "INVALID_COOKIE_HEADER",
            ),
            (
                "malformed-field",
                "cookie: __Host-erpx-product abc",
                "crm-malformed-cookie",
                422,
                "INVALID_COOKIE_HEADER",
            ),
        ] {
            let raw = request(
                "POST",
                "/api/v1/holdings/acme/crm/leads",
                "invalid-session",
                "crm-fixture-a",
                Some(key),
                Some(LEAD),
            )
            .replacen("cookie: __Host-erpx-product=invalid-session", cookie, 1)
            .replacen("\r\n\r\n", "\r\nx-erpx-context-user: fixture-a\r\n\r\n", 1);
            let (status, denied) = call(addr, raw).await;
            assert_eq!(status, expected, "{label}: {denied}");
            assert_eq!(denied["error"]["code"], code, "{label}: {denied}");
            assert_eq!(
                counts(db, &format!("lead-{key}"), key).await,
                (0, 0, 0, 0),
                "{label}"
            );
        }

        let (status, created) = call(
            addr,
            request(
                "POST",
                "/api/v1/holdings/acme/crm/leads",
                &maker,
                "crm-fixture-a",
                Some("crm-live-create-1"),
                Some(LEAD),
            ),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        assert_eq!(created["data"]["id"], "lead-crm-live-create-1");
        assert_eq!(created["data"]["version"], 1);
        assert_eq!(created["context"]["userId"], "fixture-a");
        assert_eq!(created["context"]["companyId"], "company");

        let read = |path: &str| request("GET", path, &maker, "crm-fixture-a", None, None);
        let (status, detail) = call(addr, read("/api/v1/holdings/acme/crm/leads/lead-crm-live-create-1")).await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["row"]["id"], created["data"]["id"]);
        let (status, absent) = call(addr, read("/api/v1/holdings/acme/crm/leads/lead-absent")).await;
        assert_eq!(status, 404, "{absent}");
        assert_eq!(absent["error"]["code"], "CRM_LEAD_NOT_FOUND");

        sqlx::query("INSERT INTO crm_accounts(id,company_id,kind,name,created_by,version,created_at,updated_at) VALUES ('crm-live-account','company','business','Live account','fixture-a',1,1,1)")
            .execute(db).await.unwrap();
        let (status, identities) = call(addr, read("/api/v1/holdings/acme/crm/identities")).await;
        assert_eq!(status, 200, "{identities}");
        assert!(identities["data"]["accounts"].as_array().unwrap().iter().any(|row| row["id"] == "crm-live-account"));

        let path = "/api/v1/holdings/acme/workspace-preference";
        let (status, before) = call(addr, read(path)).await;
        assert_eq!(status, 404, "{before}");
        let revision = 0;
        let change = serde_json::json!({"sectionId":"crm","expectedRevision":revision}).to_string();
        let (status, saved) = call(addr, request("POST", path, &maker, "crm-fixture-a", None, Some(&change))).await;
        assert_eq!(status, 200, "{saved}");
        let (status, after) = call(addr, read(path)).await;
        assert_eq!(status, 200, "{after}");
        assert_eq!(after["data"]["sectionId"], "crm");
        assert!(saved["data"]["revision"].as_u64().unwrap() > 0);
        assert_eq!(after["data"]["revision"], saved["data"]["revision"]);

        let stored: (String, String, String) = sqlx::query_as(
            "SELECT title,branch_id,owner_id FROM crm_leads WHERE id='lead-crm-live-create-1' AND company_id='company'",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(
            stored,
            (
                "CRM live round trip".to_owned(),
                "branch-1".to_owned(),
                "fixture-a".to_owned()
            )
        );
        let effects: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM command_receipts WHERE command_id='crm-live-create-1'),(SELECT count(*) FROM audit_events WHERE command_id='crm-live-create-1'),(SELECT count(*) FROM outbox_events WHERE command_id='crm-live-create-1')",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(effects, (1, 1, 1));

        let (status, replayed) = call(
            addr,
            request(
                "POST",
                "/api/v1/holdings/acme/crm/leads",
                &maker,
                "crm-fixture-a",
                Some("crm-live-create-1"),
                Some(LEAD),
            ),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"]["id"], "lead-crm-live-create-1");
        assert_eq!(replayed["data"]["version"], 1);
        assert_eq!(
            counts(db, "lead-crm-live-create-1", "crm-live-create-1").await,
            (1, 1, 1, 1)
        );

        let (status, changed) = call(
            addr,
            request(
                "POST",
                "/api/v1/holdings/acme/crm/leads",
                &maker,
                "crm-fixture-a",
                Some("crm-live-create-1"),
                Some(DENIED_LEAD),
            ),
        )
        .await;
        assert_eq!(status, 409, "{changed}");
        assert_eq!(
            counts(db, "lead-crm-live-create-1", "crm-live-create-1").await,
            (1, 1, 1, 1)
        );
        let title: String = sqlx::query_scalar(
            "SELECT title FROM crm_leads WHERE id='lead-crm-live-create-1' AND company_id='company'",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(title, "CRM live round trip");

        let (status, reread) = call(
            addr,
            request("GET", "/api/v1/holdings/acme/crm/leads", &maker, "crm-fixture-a", None, None),
        )
        .await;
        assert_eq!(status, 200, "{reread}");
        assert!(has_lead(&reread, "lead-crm-live-create-1"), "{reread}");
        let item = reread["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == "lead-crm-live-create-1")
            .unwrap();
        assert_eq!(item["title"], "CRM live round trip");
        assert_eq!(item["version"], 1);

        let other_db = p.system.holdings[1].raw();
        for (host, path) in [
            ("acme.example.test", "/api/v1/holdings/northstar/crm/leads"),
            ("northstar.example.test", "/api/v1/holdings/acme/crm/leads"),
            (
                "northstar.example.test",
                "/api/v1/holdings/northstar/crm/leads",
            ),
        ] {
            let (status, foreign) = call(
                addr,
                request_host("GET", path, host, &maker, "crm-fixture-a", None, None),
            )
            .await;
            assert_eq!(status, 404, "{host} {path}: {foreign}");
            assert_eq!(foreign["error"]["code"], "NOT_FOUND", "{host} {path}");
            assert!(!has_lead(&foreign, "lead-crm-live-create-1"), "{foreign}");
        }
        assert_eq!(
            counts(other_db, "lead-crm-live-create-1", "crm-live-create-1").await,
            (0, 0, 0, 0)
        );

        for (host, path) in [
            ("northstar.example.test", "/api/v1/holdings/northstar/crm/leads"),
            ("acme.example.test", "/api/v1/holdings/northstar/crm/leads"),
        ] {
            let (status, foreign) = call(
                addr,
                request_host(
                    "POST",
                    path,
                    host,
                    &maker,
                    "crm-fixture-a",
                    Some("crm-live-cross-write-1"),
                    Some(LEAD),
                ),
            )
            .await;
            assert_eq!(status, 404, "{host} {path}: {foreign}");
            assert_eq!(foreign["error"]["code"], "NOT_FOUND", "{host} {path}");
        }
        let (status, foreign) = call(
            addr,
            request_host(
                "POST",
                "/api/v1/holdings/northstar/crm/leads",
                "northstar.example.test",
                &maker,
                "crm-fixture-a",
                Some("crm-live-cross-write-1"),
                Some(LEAD),
            ),
        )
        .await;
        assert_eq!(status, 404, "{foreign}");
        assert_eq!(
            counts(db, "lead-crm-live-cross-write-1", "crm-live-cross-write-1").await,
            (0, 0, 0, 0)
        );
        assert_eq!(
            counts(
                other_db,
                "lead-crm-live-cross-write-1",
                "crm-live-cross-write-1"
            )
            .await,
            (0, 0, 0, 0)
        );

        let (status, denied) = call(
            addr,
            request(
                "POST",
                "/api/v1/holdings/acme/crm/leads",
                &reviewer,
                "finance-fixture-b",
                Some("crm-live-denied-1"),
                Some(DENIED_LEAD),
            ),
        )
        .await;
        assert_eq!(status, 403, "{denied}");
        let written: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM crm_leads WHERE id='lead-crm-live-denied-1'),(SELECT count(*) FROM command_receipts WHERE command_id='crm-live-denied-1'),(SELECT count(*) FROM audit_events WHERE command_id='crm-live-denied-1'),(SELECT count(*) FROM outbox_events WHERE command_id='crm-live-denied-1')",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(written, (0, 0, 0, 0));
        assert_eq!(
            counts(other_db, "lead-crm-live-denied-1", "crm-live-denied-1").await,
            (0, 0, 0, 0)
        );

        let (status, denied) = call(
            addr,
            request(
                "POST",
                "/api/v1/holdings/acme/crm/leads",
                &reviewer,
                "finance-fixture-b",
                Some("crm-live-denied-1"),
                Some(DENIED_LEAD),
            ),
        )
        .await;
        assert_eq!(status, 403, "{denied}");
        assert_eq!(
            counts(db, "lead-crm-live-denied-1", "crm-live-denied-1").await,
            (0, 0, 0, 0)
        );
        assert_eq!(
            counts(other_db, "lead-crm-live-denied-1", "crm-live-denied-1").await,
            (0, 0, 0, 0)
        );

        let (status, after_denied) = call(
            addr,
            request("GET", "/api/v1/holdings/acme/crm/leads", &maker, "crm-fixture-a", None, None),
        )
        .await;
        assert_eq!(status, 200, "{after_denied}");
        assert!(has_lead(&after_denied, "lead-crm-live-create-1"), "{after_denied}");
        assert!(!has_lead(&after_denied, "lead-crm-live-denied-1"), "{after_denied}");
        assert!(
            !has_lead(&after_denied, "lead-crm-live-cross-write-1"),
            "{after_denied}"
        );

        for (host, path) in [
            (
                "northstar.example.test",
                "/api/v1/holdings/northstar/crm/leads/lead-crm-live-create-1/changes",
            ),
            (
                "acme.example.test",
                "/api/v1/holdings/northstar/crm/leads/lead-crm-live-create-1/changes",
            ),
            (
                "northstar.example.test",
                "/api/v1/holdings/acme/crm/leads/lead-crm-live-create-1/changes",
            ),
        ] {
            let (status, foreign) = call(
                addr,
                request_host(
                    "POST",
                    path,
                    host,
                    &maker,
                    "crm-fixture-a",
                    Some("crm-live-close-foreign-1"),
                    Some(CLOSE_LEAD),
                ),
            )
            .await;
            assert_eq!(status, 404, "{host} {path}: {foreign}");
            assert_eq!(foreign["error"]["code"], "NOT_FOUND", "{host} {path}");
        }
        assert_eq!(
            counts(db, "lead-crm-live-create-1", "crm-live-close-foreign-1").await,
            (1, 0, 0, 0)
        );
        assert_eq!(
            counts(other_db, "lead-crm-live-create-1", "crm-live-close-foreign-1").await,
            (0, 0, 0, 0)
        );
        let untouched: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM crm_leads WHERE id='lead-crm-live-create-1' AND company_id='company'",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(untouched, ("open".to_owned(), 1));

        let (status, denied_close) = call(
            addr,
            request(
                "POST",
                "/api/v1/holdings/acme/crm/leads/lead-crm-live-create-1/changes",
                &reviewer,
                "finance-fixture-b",
                Some("crm-live-close-denied-1"),
                Some(CLOSE_LEAD),
            ),
        )
        .await;
        assert_eq!(status, 403, "{denied_close}");
        assert_eq!(
            counts(db, "lead-crm-live-create-1", "crm-live-close-denied-1").await,
            (1, 0, 0, 0)
        );
        assert_eq!(
            counts(other_db, "lead-crm-live-create-1", "crm-live-close-denied-1").await,
            (0, 0, 0, 0)
        );
        let after_denied_close: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM crm_leads WHERE id='lead-crm-live-create-1' AND company_id='company'",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(after_denied_close, ("open".to_owned(), 1));
        let denied_events: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM crm_case_events WHERE lead_id='lead-crm-live-create-1' AND action='disqualify'",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(denied_events, 0);

        let (status, closed) = call(
            addr,
            request(
                "POST",
                "/api/v1/holdings/acme/crm/leads/lead-crm-live-create-1/changes",
                &maker,
                "crm-fixture-a",
                Some("crm-live-close-1"),
                Some(CLOSE_LEAD),
            ),
        )
        .await;
        assert_eq!(status, 200, "{closed}");
        assert_eq!(closed["id"], "lead-crm-live-create-1");
        assert_eq!(closed["version"], 2);
        assert!(closed["opportunityId"].is_null(), "{closed}");
        let after_close: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM crm_leads WHERE id='lead-crm-live-create-1' AND company_id='company'",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(after_close, ("disqualified".to_owned(), 2));
        let events: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM crm_case_events WHERE lead_id='lead-crm-live-create-1' AND action='disqualify'",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(events, 1);
        assert_eq!(
            counts(db, "lead-crm-live-create-1", "crm-live-close-1").await,
            (1, 1, 1, 1)
        );
        assert_eq!(
            counts(other_db, "lead-crm-live-create-1", "crm-live-close-1").await,
            (0, 0, 0, 0)
        );

        let (status, replayed_close) = call(
            addr,
            request(
                "POST",
                "/api/v1/holdings/acme/crm/leads/lead-crm-live-create-1/changes",
                &maker,
                "crm-fixture-a",
                Some("crm-live-close-1"),
                Some(CLOSE_LEAD),
            ),
        )
        .await;
        assert_eq!(status, 200, "{replayed_close}");
        assert_eq!(replayed_close["id"], "lead-crm-live-create-1");
        assert_eq!(replayed_close["version"], 2);
        assert!(replayed_close["opportunityId"].is_null(), "{replayed_close}");

        let (status, changed_close) = call(
            addr,
            request(
                "POST",
                "/api/v1/holdings/acme/crm/leads/lead-crm-live-create-1/changes",
                &maker,
                "crm-fixture-a",
                Some("crm-live-close-1"),
                Some(CLOSE_CHANGED),
            ),
        )
        .await;
        assert_eq!(status, 409, "{changed_close}");
        assert_eq!(
            counts(db, "lead-crm-live-create-1", "crm-live-close-1").await,
            (1, 1, 1, 1)
        );
        assert_eq!(
            counts(other_db, "lead-crm-live-create-1", "crm-live-close-1").await,
            (0, 0, 0, 0)
        );
        let after_replay: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM crm_leads WHERE id='lead-crm-live-create-1' AND company_id='company'",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(after_replay, ("disqualified".to_owned(), 2));
        let events: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM crm_case_events WHERE lead_id='lead-crm-live-create-1' AND action='disqualify'",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(events, 1);
    }
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        seed(&p).await;
        let mut document = private_fixture::document(&p.system.control, &p.system.holdings).await;
        document["crmCompanies"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
        document["financeJournalReads"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
        let configuration = DevelopmentApiConfiguration::parse(&document.to_string()).unwrap();
        let runtime = assemble_development_api(
            configuration,
            p.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = runtime.router();
        let mut server = tokio::task::JoinSet::new();
        server.spawn(async move {
            let _ = serve(listener, router).await;
        });
        let outcome = tokio::spawn(exercise(p, addr)).await;
        server.shutdown().await;
        runtime.close().await;
        outcome.unwrap();
    })
    .await;
}

#[tokio::test]
async fn crm_route_command_http_replay_and_stale_postgres() {
    async fn exercise(p: review::Prepared, addr: std::net::SocketAddr) {
        let maker = p.maker_token.expose().to_owned();
        let reviewer = p.reviewer_token.expose().to_owned();
        let db = p.system.holdings[0].raw();
        let other_db = p.system.holdings[1].raw();
        let route = "/api/v1/holdings/acme/crm";

        let (status, created) = call(
            addr,
            request("POST", route, &maker, "crm-fixture-a", Some("crm528-create-1"), Some(LEAD)),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let lead = created["data"]["id"].as_str().unwrap().to_owned();
        assert_eq!(created["data"]["version"], 1);
        assert_eq!(created["context"]["userId"], "fixture-a");
        assert_eq!(counts(db, &lead, "crm528-create-1").await, (1, 1, 1, 1));

        let (status, replayed) = call(
            addr,
            request("POST", route, &maker, "crm-fixture-a", Some("crm528-create-1"), Some(LEAD)),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"]["id"], lead.as_str());
        assert_eq!(replayed["data"]["version"], 1);
        assert_eq!(counts(db, &lead, "crm528-create-1").await, (1, 1, 1, 1));

        let close = format!(
            "{{\"id\":\"{lead}\",\"action\":\"disqualify\",\"expectedVersion\":1,\"reason\":\"Customer confirmed no need\"}}"
        );
        let (status, closed) = call(
            addr,
            request("POST", route, &maker, "crm-fixture-a", Some("crm528-close-1"), Some(&close)),
        )
        .await;
        assert_eq!(status, 200, "{closed}");
        assert_eq!(closed["id"], lead.as_str());
        assert_eq!(closed["version"], 2);
        assert_eq!(counts(db, &lead, "crm528-close-1").await, (1, 1, 1, 1));

        let (status, replayed_close) = call(
            addr,
            request("POST", route, &maker, "crm-fixture-a", Some("crm528-close-1"), Some(&close)),
        )
        .await;
        assert_eq!(status, 200, "{replayed_close}");
        assert_eq!(replayed_close["id"], lead.as_str());
        assert_eq!(replayed_close["version"], 2);
        assert_eq!(counts(db, &lead, "crm528-close-1").await, (1, 1, 1, 1));

        let (status, stale) = call(
            addr,
            request("POST", route, &maker, "crm-fixture-a", Some("crm528-stale-1"), Some(&close)),
        )
        .await;
        assert_eq!(status, 409, "{stale}");
        assert_eq!(stale["error"]["code"], "CRM_LEAD_VERSION_CHANGED");
        assert_eq!(counts(db, &lead, "crm528-stale-1").await, (1, 0, 0, 0));
        let stored: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM crm_leads WHERE id=$1 AND company_id='company'",
        )
        .bind(&lead)
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(stored, ("disqualified".to_owned(), 2));
        let events: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM crm_case_events WHERE lead_id=$1 AND action='disqualify'",
        )
        .bind(&lead)
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(events, 1);

        let reassign = format!(
            "{{\"id\":\"{lead}\",\"action\":\"reassign\",\"expectedVersion\":2,\"reason\":\"Territory change\",\"ownerId\":\"fixture-a\",\"dueDate\":\"2026-12-20\"}}"
        );
        let (status, denied_manage) = call(
            addr,
            request("POST", route, &maker, "crm-fixture-a", Some("crm528-manage-1"), Some(&reassign)),
        )
        .await;
        assert_eq!(status, 403, "{denied_manage}");
        assert_eq!(denied_manage["error"]["code"], "PERMISSION_REQUIRED");
        assert_eq!(counts(db, &lead, "crm528-manage-1").await, (1, 0, 0, 0));

        let (status, denied) = call(
            addr,
            request("POST", route, &reviewer, "finance-fixture-b", Some("crm528-denied-1"), Some(LEAD)),
        )
        .await;
        assert_eq!(status, 403, "{denied}");
        assert_eq!(
            counts(db, "lead-crm528-denied-1", "crm528-denied-1").await,
            (0, 0, 0, 0)
        );
        assert_eq!(
            counts(other_db, "lead-crm528-denied-1", "crm528-denied-1").await,
            (0, 0, 0, 0)
        );

        let (status, foreign) = call(
            addr,
            request_host(
                "POST",
                "/api/v1/holdings/northstar/crm",
                "northstar.example.test",
                &maker,
                "crm-fixture-a",
                Some("crm528-foreign-1"),
                Some(LEAD),
            ),
        )
        .await;
        assert_eq!(status, 404, "{foreign}");
        assert_eq!(foreign["error"]["code"], "NOT_FOUND");
        assert_eq!(
            counts(other_db, "lead-crm528-foreign-1", "crm528-foreign-1").await,
            (0, 0, 0, 0)
        );

        let (status, reread) = call(
            addr,
            request("GET", "/api/v1/holdings/acme/crm/leads", &maker, "crm-fixture-a", None, None),
        )
        .await;
        assert_eq!(status, 200, "{reread}");
        assert!(has_lead(&reread, &lead), "{reread}");
        assert!(!has_lead(&reread, "lead-crm528-denied-1"), "{reread}");
        let stored: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM crm_leads WHERE id=$1 AND company_id='company'",
        )
        .bind(&lead)
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(stored, ("disqualified".to_owned(), 2));
    }
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        seed(&p).await;
        let mut document = private_fixture::document(&p.system.control, &p.system.holdings).await;
        document["crmCompanies"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
        document["financeJournalReads"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
        let configuration = DevelopmentApiConfiguration::parse(&document.to_string()).unwrap();
        let runtime = assemble_development_api(
            configuration,
            p.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = runtime.router();
        let mut server = tokio::task::JoinSet::new();
        server.spawn(async move {
            let _ = serve(listener, router).await;
        });
        let outcome = tokio::spawn(exercise(p, addr)).await;
        server.shutdown().await;
        runtime.close().await;
        outcome.unwrap();
    })
    .await;
}
async fn cprep566_reviewer(db: &sqlx::PgPool) {
    sqlx::raw_sql(
        "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES('*','custom_crm_manager','Synthetic CRM manager',false,1,'active') ON CONFLICT DO NOTHING;\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','custom_crm_manager',1,'[\"commerce.read\",\"commerce.sales\",\"commerce.approve\",\"module.crm.read\"]','[]','[\"holding\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING;\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES('*','custom_crm_noread','Synthetic CRM no read',false,1,'active') ON CONFLICT DO NOTHING;\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','custom_crm_noread',1,'[\"commerce.sales\",\"commerce.approve\",\"module.crm.read\"]','[]','[\"holding\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING;\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES('*','custom_crm_nomodule','Synthetic CRM no module',false,1,'active') ON CONFLICT DO NOTHING;\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','custom_crm_nomodule',1,'[\"commerce.read\",\"commerce.sales\",\"commerce.approve\"]','[]','[\"holding\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING;",
    )
    .execute(db)
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at)VALUES('crm-person-b','fixture-b','company','Synthetic CRM manager','TH','active',1,'synthetic-fixture',0,0);\
         INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at)VALUES('crm-engagement-b','crm-person-b','company','employee','salaried','active','2026-01-01',NULL,'CRM manager','THB',1,'synthetic-fixture',0,0);\
         INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version)VALUES('company','fixture-b','local:fixture-b','crm-person-b','active','local',1);",
    )
    .execute(db)
    .await
    .unwrap();
}

async fn cprep566_assign(db: &sqlx::PgPool, assignment: &str, role: &str, now: i64, expires: i64) {
    sqlx::query(
        "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)\
         VALUES($1,'fixture-b',$2,'[\"crm\"]','company',0,$3,3,'holding')",
    )
    .bind(assignment)
    .bind(role)
    .bind(expires)
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE active_work_contexts SET assignment_id=$1,assignment_version=3,revision=7,expires_at=$2,updated_at=$3 WHERE user_id='fixture-b'",
    )
    .bind(assignment)
    .bind(expires)
    .bind(now)
    .execute(db)
    .await
    .unwrap();
}

async fn cprep566_select(db: &sqlx::PgPool, assignment: &str, now: i64, expires: i64) {
    sqlx::query(
        "UPDATE active_work_contexts SET assignment_id=$1,assignment_version=3,revision=7,expires_at=$2,updated_at=$3 WHERE user_id='fixture-b'",
    )
    .bind(assignment)
    .bind(expires)
    .bind(now)
    .execute(db)
    .await
    .unwrap();
}

#[tokio::test]
async fn crm_route_command_http_gates_postgres() {
    async fn exercise(p: review::Prepared, addr: std::net::SocketAddr) {
        assert!(
            std::env::var("ERPX_TEST_ADMIN_URL").is_ok_and(|value| !value.is_empty()),
            "ERPX_TEST_ADMIN_URL must be set for real PG gates"
        );
        let maker = p.maker_token.expose().to_owned();
        let reviewer = p.reviewer_token.expose().to_owned();
        let db = p.system.holdings[0].raw();
        let route = "/api/v1/holdings/acme/crm";
        let now = p.system.scenario.clock.now().get();
        let expires = now + 3_600_000;

        let (status, created) = call(
            addr,
            request("POST", route, &maker, "crm-fixture-a", Some("cprep566-create-1"), Some(LEAD)),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let lead = created["data"]["id"].as_str().unwrap().to_owned();
        assert_eq!(created["data"]["version"], 1);
        assert_eq!(counts(db, &lead, "cprep566-create-1").await, (1, 1, 1, 1));

        let reassign = format!(
            "{{\"id\":\"{lead}\",\"action\":\"reassign\",\"expectedVersion\":1,\"reason\":\"Territory change\",\"ownerId\":\"fixture-a\",\"dueDate\":\"2026-12-20\"}}"
        );
        let (status, denied_manage) = call(
            addr,
            request("POST", route, &maker, "crm-fixture-a", Some("cprep566-manage-denied-1"), Some(&reassign)),
        )
        .await;
        assert_eq!(status, 403, "{denied_manage}");
        assert_eq!(denied_manage["error"]["code"], "PERMISSION_REQUIRED");
        assert_eq!(counts(db, &lead, "cprep566-manage-denied-1").await, (1, 0, 0, 0));
        let stored: (String, String, i64) = sqlx::query_as(
            "SELECT owner_id,status,version FROM crm_leads WHERE id=$1 AND company_id='company'",
        )
        .bind(&lead)
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(stored, ("fixture-a".to_owned(), "open".to_owned(), 1));

        cprep566_reviewer(db).await;
        cprep566_assign(db, "crm-fixture-b-manager", "custom_crm_manager", now, expires).await;
        let (status, managed) = call(
            addr,
            request("POST", route, &reviewer, "crm-fixture-b-manager", Some("cprep566-manage-1"), Some(&reassign)),
        )
        .await;
        assert_eq!(status, 200, "{managed}");
        assert_eq!(managed["id"], lead.as_str());
        assert_eq!(managed["version"], 2);
        assert_eq!(counts(db, &lead, "cprep566-manage-1").await, (1, 1, 1, 1));
        let stored: (String, String, i64) = sqlx::query_as(
            "SELECT owner_id,status,version FROM crm_leads WHERE id=$1 AND company_id='company'",
        )
        .bind(&lead)
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(stored, ("fixture-a".to_owned(), "open".to_owned(), 2));

        cprep566_assign(db, "crm-fixture-b-noread", "custom_crm_noread", now, expires).await;
        let (status, denied_read) = call(
            addr,
            request("POST", route, &reviewer, "crm-fixture-b-noread", Some("cprep566-noread-1"), Some(LEAD)),
        )
        .await;
        assert_eq!(status, 403, "{denied_read}");
        assert_eq!(denied_read["error"]["code"], "PERMISSION_REQUIRED");
        assert_eq!(
            counts(db, "lead-cprep566-noread-1", "cprep566-noread-1").await,
            (0, 0, 0, 0)
        );

        cprep566_assign(db, "crm-fixture-b-nomodule", "custom_crm_nomodule", now, expires).await;
        let (status, denied_module) = call(
            addr,
            request("POST", route, &reviewer, "crm-fixture-b-nomodule", Some("cprep566-nomodule-1"), Some(LEAD)),
        )
        .await;
        assert_eq!(status, 403, "{denied_module}");
        assert_eq!(denied_module["error"]["code"], "MODULE_UNAVAILABLE");
        assert_eq!(
            counts(db, "lead-cprep566-nomodule-1", "cprep566-nomodule-1").await,
            (0, 0, 0, 0)
        );

        cprep566_select(db, "crm-fixture-b-manager", now, expires).await;
        let mut lapse = db.begin().await.unwrap();
        let lapsed = sqlx::query(
            "UPDATE company_package_grants SET state='inactive',version=version+1,updated_at=$1 WHERE company_id='company' AND package_id='sales'",
        )
        .bind(now + 1)
        .execute(&mut *lapse)
        .await
        .unwrap();
        assert_eq!(lapsed.rows_affected(), 1);
        sqlx::query(
            "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) SELECT 'cprep566-lapse-grant','company',package_id,'crm-fixture-b-manager','cprep566-lapse-grant',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),$1 FROM company_package_grants WHERE company_id='company' AND package_id='sales'",
        )
        .bind(now + 1)
        .execute(&mut *lapse)
        .await
        .unwrap();
        lapse.commit().await.unwrap();
        let (status, denied_package) = call(
            addr,
            request("POST", route, &reviewer, "crm-fixture-b-manager", Some("cprep566-nopackage-1"), Some(LEAD)),
        )
        .await;
        assert_eq!(status, 403, "{denied_package}");
        assert_eq!(denied_package["error"]["code"], "PACKAGE_INACTIVE");
        assert_eq!(
            counts(db, "lead-cprep566-nopackage-1", "cprep566-nopackage-1").await,
            (0, 0, 0, 0)
        );

        let mut restore = db.begin().await.unwrap();
        let restored = sqlx::query(
            "UPDATE company_package_grants SET state='active',ends_at=$1,version=version+1,updated_at=$2 WHERE company_id='company' AND package_id='sales'",
        )
        .bind(expires)
        .bind(now + 2)
        .execute(&mut *restore)
        .await
        .unwrap();
        assert_eq!(restored.rows_affected(), 1);
        sqlx::query(
            "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) SELECT 'cprep566-restore-grant','company',package_id,'crm-fixture-b-manager','cprep566-restore-grant',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),$1 FROM company_package_grants WHERE company_id='company' AND package_id='sales'",
        )
        .bind(now + 2)
        .execute(&mut *restore)
        .await
        .unwrap();
        restore.commit().await.unwrap();
        let (status, restored_lead) = call(
            addr,
            request("POST", route, &reviewer, "crm-fixture-b-manager", Some("cprep566-restore-1"), Some(LEAD)),
        )
        .await;
        assert_eq!(status, 200, "{restored_lead}");
        let restored_id = restored_lead["data"]["id"].as_str().unwrap().to_owned();
        assert_eq!(restored_lead["data"]["version"], 1);
        assert_eq!(counts(db, &restored_id, "cprep566-restore-1").await, (1, 1, 1, 1));

        let (status, reread) = call(
            addr,
            request("GET", "/api/v1/holdings/acme/crm/leads", &maker, "crm-fixture-a", None, None),
        )
        .await;
        assert_eq!(status, 200, "{reread}");
        assert!(has_lead(&reread, &lead), "{reread}");
        assert!(has_lead(&reread, &restored_id), "{reread}");
        assert!(!has_lead(&reread, "lead-cprep566-noread-1"), "{reread}");
        assert!(!has_lead(&reread, "lead-cprep566-nomodule-1"), "{reread}");
        assert!(!has_lead(&reread, "lead-cprep566-nopackage-1"), "{reread}");
    }
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        seed(&p).await;
        let mut document = private_fixture::document(&p.system.control, &p.system.holdings).await;
        document["crmCompanies"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
        document["financeJournalReads"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
        let configuration = DevelopmentApiConfiguration::parse(&document.to_string()).unwrap();
        let runtime = assemble_development_api(
            configuration,
            p.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = runtime.router();
        let mut server = tokio::task::JoinSet::new();
        server.spawn(async move {
            let _ = serve(listener, router).await;
        });
        let outcome = tokio::spawn(exercise(p, addr)).await;
        server.shutdown().await;
        runtime.close().await;
        outcome.unwrap();
    })
    .await;
}
#[tokio::test]
async fn crm_journey_workspace_detail_and_identity_write_postgres() {
    async fn exercise(p: review::Prepared, addr: std::net::SocketAddr) {
        let maker = p.maker_token.expose().to_owned();
        let db = p.system.holdings[0].raw();
        let account_key = "crmjour621-account-1";
        let account_id = "account-crmjour621-account-1";
        let account =
            r#"{"action":"create-account","kind":"business","name":"Journey621 Account"}"#;
        let account_changed =
            r#"{"action":"create-account","kind":"business","name":"Journey621 Changed"}"#;

        let (status, created) = call(
            addr,
            request(
                "POST",
                "/api/v1/holdings/acme/crm/leads",
                &maker,
                "crm-fixture-a",
                Some("crmjour621-create-1"),
                Some(LEAD),
            ),
        )
        .await;
        assert_eq!(status, 200);
        let lead = created["data"]["id"].as_str().unwrap().to_owned();
        assert_eq!(created["data"]["version"], 1);
        assert_eq!(counts(db, &lead, "crmjour621-create-1").await, (1, 1, 1, 1));

        let (status, detail) = call(
            addr,
            request(
                "GET",
                &format!("/api/v1/holdings/acme/crm/workspace/{lead}"),
                &maker,
                "crm-fixture-a",
                None,
                None,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(detail["data"]["row"]["id"], lead.as_str());
        assert_eq!(detail["context"]["userId"], "fixture-a");

        let (status, drawer) = call(
            addr,
            request(
                "GET",
                &format!("/api/v1/holdings/acme/crm/workspace/{lead}?support=0"),
                &maker,
                "crm-fixture-a",
                None,
                None,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(drawer["data"]["row"]["id"], lead.as_str());

        let (status, absent) = call(
            addr,
            request(
                "GET",
                "/api/v1/holdings/acme/crm/workspace/lead-jour621-absent",
                &maker,
                "crm-fixture-a",
                None,
                None,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(absent["error"]["code"], "CRM_LEAD_NOT_FOUND");

        let (status, workspace) = call(
            addr,
            request(
                "GET",
                "/api/v1/holdings/acme/crm/workspace",
                &maker,
                "crm-fixture-a",
                None,
                None,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert!(has_lead(&workspace, &lead));

        let identity_path = "/api/v1/holdings/acme/crm/identity/changes";
        let (status, made) = call(
            addr,
            request(
                "POST",
                identity_path,
                &maker,
                "crm-fixture-a",
                Some(account_key),
                Some(account),
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(made["data"]["id"], account_id);
        assert_eq!(made["data"]["version"], 1);
        assert_eq!(made["context"]["userId"], "fixture-a");

        let (status, replayed) = call(
            addr,
            request(
                "POST",
                identity_path,
                &maker,
                "crm-fixture-a",
                Some(account_key),
                Some(account),
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(replayed["data"]["id"], account_id);
        assert_eq!(replayed["data"]["version"], 1);
        let accounts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM crm_accounts WHERE id=$1 AND company_id='company'",
        )
        .bind(account_id)
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(accounts, 1);
        let receipts: i64 =
            sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id=$1")
                .bind(account_key)
                .fetch_one(db)
                .await
                .unwrap();
        assert_eq!(receipts, 1);

        let (status, changed) = call(
            addr,
            request(
                "POST",
                identity_path,
                &maker,
                "crm-fixture-a",
                Some(account_key),
                Some(account_changed),
            ),
        )
        .await;
        assert_eq!(status, 409);
        let accounts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM crm_accounts WHERE id=$1 AND company_id='company'",
        )
        .bind(account_id)
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(accounts, 1);
        let receipts: i64 =
            sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id=$1")
                .bind(account_key)
                .fetch_one(db)
                .await
                .unwrap();
        assert_eq!(receipts, 1);

        let (status, identities) = call(
            addr,
            request(
                "GET",
                "/api/v1/holdings/acme/crm/identities",
                &maker,
                "crm-fixture-a",
                None,
                None,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert!(
            identities["data"]["accounts"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == account_id)
        );

        let stored: (String, String, String, i64) = sqlx::query_as(
            "SELECT kind,name,created_by,version FROM crm_accounts WHERE id=$1 AND company_id='company'",
        )
        .bind(account_id)
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(
            stored,
            (
                "business".to_owned(),
                "Journey621 Account".to_owned(),
                "fixture-a".to_owned(),
                1
            )
        );
    }
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        seed(&p).await;
        let mut document = private_fixture::document(&p.system.control, &p.system.holdings).await;
        document["crmCompanies"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
        document["financeJournalReads"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
        let configuration = DevelopmentApiConfiguration::parse(&document.to_string()).unwrap();
        let runtime = assemble_development_api(
            configuration,
            p.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = runtime.router();
        let mut server = tokio::task::JoinSet::new();
        server.spawn(async move {
            let _ = serve(listener, router).await;
        });
        let outcome = tokio::spawn(exercise(p, addr)).await;
        server.shutdown().await;
        runtime.close().await;
        outcome.unwrap();
    })
    .await;
}
#[tokio::test]
async fn crm_get_denial_http_gates_postgres() {
    async fn exercise(p: review::Prepared, addr: std::net::SocketAddr) {
        assert!(
            std::env::var("ERPX_TEST_ADMIN_URL").is_ok_and(|value| !value.is_empty()),
            "ERPX_TEST_ADMIN_URL must be set for real PG gates"
        );
        let maker = p.maker_token.expose().to_owned();
        let reviewer = p.reviewer_token.expose().to_owned();
        let db = p.system.holdings[0].raw();
        let list = "/api/v1/holdings/acme/crm/leads";
        let now = p.system.scenario.clock.now().get();
        let expires = now + 3_600_000;

        let (status, created) = call(
            addr,
            request(
                "POST",
                "/api/v1/holdings/acme/crm/leads",
                &maker,
                "crm-fixture-a",
                Some("crmget587-create-1"),
                Some(LEAD),
            ),
        )
        .await;
        assert_eq!(status, 200);
        let lead = created["data"]["id"].as_str().unwrap().to_owned();
        assert_eq!(counts(db, &lead, "crmget587-create-1").await, (1, 1, 1, 1));

        let (status, maker_list) = call(
            addr,
            request("GET", list, &maker, "crm-fixture-a", None, None),
        )
        .await;
        assert_eq!(status, 200);
        assert!(has_lead(&maker_list, &lead));

        cprep566_reviewer(db).await;
        cprep566_assign(
            db,
            "crm-fixture-b-manager",
            "custom_crm_manager",
            now,
            expires,
        )
        .await;
        let (status, manager_list) = call(
            addr,
            request("GET", list, &reviewer, "crm-fixture-b-manager", None, None),
        )
        .await;
        assert_eq!(status, 200);
        assert!(has_lead(&manager_list, &lead));

        cprep566_assign(
            db,
            "crm-fixture-b-noread",
            "custom_crm_noread",
            now,
            expires,
        )
        .await;
        let (status, denied_read) = call(
            addr,
            request("GET", list, &reviewer, "crm-fixture-b-noread", None, None),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(denied_read["error"]["code"], "PERMISSION_REQUIRED");
        assert!(!has_lead(&denied_read, &lead));
        assert!(denied_read["data"].is_null());
        assert!(!denied_read.to_string().contains(&lead));
        assert!(!denied_read.to_string().contains("CRM live round trip"));
        let (status, denied_detail) = call(
            addr,
            request("GET", &format!("{list}/{lead}"), &reviewer, "crm-fixture-b-noread", None, None),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(denied_detail["error"]["code"], "PERMISSION_REQUIRED");
        assert!(denied_detail["data"].is_null());
        assert!(!denied_detail.to_string().contains(&lead));
        assert!(!denied_detail.to_string().contains("CRM live round trip"));

        cprep566_assign(
            db,
            "crm-fixture-b-nomodule",
            "custom_crm_nomodule",
            now,
            expires,
        )
        .await;
        let (status, denied_module) = call(
            addr,
            request("GET", list, &reviewer, "crm-fixture-b-nomodule", None, None),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(denied_module["error"]["code"], "MODULE_UNAVAILABLE");
        assert!(!has_lead(&denied_module, &lead));
        assert!(denied_module["data"].is_null());
        assert!(!denied_module.to_string().contains(&lead));
        assert!(!denied_module.to_string().contains("CRM live round trip"));
        let (status, denied_detail) = call(
            addr,
            request("GET", &format!("{list}/{lead}"), &reviewer, "crm-fixture-b-nomodule", None, None),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(denied_detail["error"]["code"], "MODULE_UNAVAILABLE");
        assert!(denied_detail["data"].is_null());
        assert!(!denied_detail.to_string().contains(&lead));
        assert!(!denied_detail.to_string().contains("CRM live round trip"));

        cprep566_select(db, "crm-fixture-b-manager", now, expires).await;
        let mut lapse = db.begin().await.unwrap();
        let lapsed = sqlx::query(
            "UPDATE company_package_grants SET state='inactive',version=version+1,updated_at=$1 WHERE company_id='company' AND package_id='sales'",
        )
        .bind(now + 1)
        .execute(&mut *lapse)
        .await
        .unwrap();
        assert_eq!(lapsed.rows_affected(), 1);
        sqlx::query(
            "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) SELECT 'crmget598-lapse-grant','company',package_id,'crm-fixture-b-manager','crmget598-lapse-grant',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),$1 FROM company_package_grants WHERE company_id='company' AND package_id='sales'",
        )
        .bind(now + 1)
        .execute(&mut *lapse)
        .await
        .unwrap();
        lapse.commit().await.unwrap();
        let (status, denied_package) = call(
            addr,
            request("GET", list, &reviewer, "crm-fixture-b-manager", None, None),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(denied_package["error"]["code"], "PACKAGE_REQUIRED");
        assert!(!has_lead(&denied_package, &lead));
        assert!(denied_package["data"].is_null());
        assert!(!denied_package.to_string().contains(&lead));
        assert!(!denied_package.to_string().contains("CRM live round trip"));
        let (status, detail) = call(
            addr,
            request("GET", &format!("{list}/{lead}"), &reviewer, "crm-fixture-b-manager", None, None),
        )
        .await;
        if matches!(
            std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT").as_deref(),
            Ok("shadow" | "enforced")
        ) {
            assert_eq!(status, 403);
            assert_eq!(detail["error"]["code"], "PACKAGE_REQUIRED");
            assert!(detail["data"].is_null());
            assert!(!detail.to_string().contains(&lead));
            assert!(!detail.to_string().contains("CRM live round trip"));
        } else {
            assert_eq!(status, 200);
            assert!(!detail["data"].is_null());
            assert!(detail.to_string().contains(&lead));
        }

        let mut restore = db.begin().await.unwrap();
        let restored = sqlx::query(
            "UPDATE company_package_grants SET state='active',ends_at=$1,version=version+1,updated_at=$2 WHERE company_id='company' AND package_id='sales'",
        )
        .bind(expires)
        .bind(now + 2)
        .execute(&mut *restore)
        .await
        .unwrap();
        assert_eq!(restored.rows_affected(), 1);
        sqlx::query(
            "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) SELECT 'crmget598-restore-grant','company',package_id,'crm-fixture-b-manager','crmget598-restore-grant',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),$1 FROM company_package_grants WHERE company_id='company' AND package_id='sales'",
        )
        .bind(now + 2)
        .execute(&mut *restore)
        .await
        .unwrap();
        restore.commit().await.unwrap();
        let (status, restored_list) = call(
            addr,
            request("GET", list, &reviewer, "crm-fixture-b-manager", None, None),
        )
        .await;
        assert_eq!(status, 200);
        assert!(has_lead(&restored_list, &lead));

        assert_eq!(counts(db, &lead, "crmget587-create-1").await, (1, 1, 1, 1));
        let stored: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM crm_leads WHERE id=$1 AND company_id='company'",
        )
        .bind(&lead)
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(stored, ("open".to_owned(), 1));
    }
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        seed(&p).await;
        let mut document = private_fixture::document(&p.system.control, &p.system.holdings).await;
        document["crmCompanies"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
        document["financeJournalReads"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
        let configuration = DevelopmentApiConfiguration::parse(&document.to_string()).unwrap();
        let runtime = assemble_development_api(
            configuration,
            p.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = runtime.router();
        let mut server = tokio::task::JoinSet::new();
        server.spawn(async move {
            let _ = serve(listener, router).await;
        });
        let outcome = tokio::spawn(exercise(p, addr)).await;
        server.shutdown().await;
        runtime.close().await;
        outcome.unwrap();
    })
    .await;
}

#[tokio::test]
async fn crm_j6_qualify_activity_win_live_http_postgres() {
    async fn exercise(p: review::Prepared, addr: std::net::SocketAddr) {
        fn receipt(value: &serde_json::Value) -> &serde_json::Value {
            if value["data"].is_object() {
                &value["data"]
            } else {
                value
            }
        }
        fn with_user(raw: String, user: &str) -> String {
            raw.replacen("\r\n\r\n", &format!("\r\nx-erpx-context-user: {user}\r\n\r\n"), 1)
        }
        let maker = p.maker_token.expose().to_owned();
        let reviewer = p.reviewer_token.expose().to_owned();
        let db = p.system.holdings[0].raw();
        let other_db = p.system.holdings[1].raw();
        let now = p.system.scenario.clock.now().get();
        let expires = now + 3_600_000;
        sqlx::query("INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) VALUES('company','chart','THB','cash','cash','sales','cash','cash','cash','cash','cash','cash') ON CONFLICT DO NOTHING")
            .execute(db)
            .await
            .unwrap();
        let currency: String = sqlx::query_scalar(
            "SELECT currency FROM commerce_settings WHERE company_id='company'",
        )
        .fetch_one(db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at) VALUES('crmj6-customer','company','customer','C-J6','J6 Customer',$1,'active',1,1,1)")
            .bind(&currency)
            .execute(db)
            .await
            .unwrap();

        let (status, created) = call(
            addr,
            with_user(
                request(
                    "POST",
                    "/api/v1/holdings/acme/crm/leads",
                    &maker,
                    "crm-fixture-a",
                    Some("crmj6-create-1"),
                    Some(LEAD),
                ),
                "fixture-a",
            ),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let lead = created["data"]["id"].as_str().unwrap().to_owned();
        assert_eq!(created["data"]["version"], 1);
        let account: String = sqlx::query_scalar(
            "SELECT account_id FROM crm_leads WHERE id=$1 AND company_id='company'",
        )
        .bind(&lead)
        .fetch_one(db)
        .await
        .unwrap();

        cprep566_reviewer(db).await;
        cprep566_assign(db, "crm-j6-manager", "custom_crm_manager", now, expires).await;
        let link_finance = format!(
            "{{\"action\":\"link-finance\",\"accountId\":\"{account}\",\"customerId\":\"crmj6-customer\",\"expectedVersion\":1,\"evidence\":\"Independent customer review\"}}"
        );
        let (status, linked) = call(
            addr,
            with_user(
                request(
                    "POST",
                    "/api/v1/holdings/acme/crm/identity/changes",
                    &reviewer,
                    "crm-j6-manager",
                    Some("crmj6-link-1"),
                    Some(&link_finance),
                ),
                "fixture-b",
            ),
        )
        .await;
        assert_eq!(status, 200, "{linked}");
        assert_eq!(receipt(&linked)["id"], account.as_str());
        assert_eq!(receipt(&linked)["version"], 2);

        let qualify = r#"{"action":"qualify","expectedVersion":1,"customerId":"crmj6-customer","expectedValue":"1000.00","closeDate":"2026-12-20","reason":"Reviewed customer confirmed"}"#;
        let qualify_path = format!("/api/v1/holdings/acme/crm/leads/{lead}/qualification/changes");
        let (status, qualified) = call(
            addr,
            with_user(request("POST", &qualify_path, &maker, "crm-fixture-a", Some("crmj6-qualify-1"), Some(qualify)), "fixture-a"),
        )
        .await;
        assert_eq!(status, 200, "{qualified}");
        assert_eq!(qualified["data"]["id"], lead.as_str());
        assert_eq!(qualified["data"]["version"], 2);
        let opportunity = qualified["data"]["opportunityId"].as_str().unwrap().to_owned();
        assert_eq!(opportunity, "opportunity-crmj6-qualify-1");
        assert_eq!(counts(db, &lead, "crmj6-qualify-1").await, (1, 1, 1, 1));
        let (status, replayed) = call(
            addr,
            with_user(request("POST", &qualify_path, &maker, "crm-fixture-a", Some("crmj6-qualify-1"), Some(qualify)), "fixture-a"),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"]["opportunityId"], opportunity.as_str());
        assert_eq!(counts(db, &lead, "crmj6-qualify-1").await, (1, 1, 1, 1));
        let stored: (String, i64, String, i64, i64, String) = sqlx::query_as(
            "SELECT l.status,l.version,o.stage,o.version,o.expected_minor,o.currency FROM crm_leads l JOIN crm_opportunities o ON o.lead_id=l.id WHERE l.id=$1 AND o.id=$2 AND l.company_id='company'",
        )
        .bind(&lead)
        .bind(&opportunity)
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(
            stored,
            ("qualified".to_owned(), 2, "discovery".to_owned(), 1, 100000, currency.clone())
        );
        let qualify_events: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM crm_case_events WHERE lead_id=$1 AND action='qualify'",
        )
        .bind(&lead)
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(qualify_events, 2);

        let activity_create = format!(
            "{{\"leadId\":\"{lead}\",\"expectedVersion\":2,\"activityType\":\"call\",\"subject\":\"Customer follow-up call\",\"details\":\"Confirm requirements and next step\",\"ownerId\":\"fixture-a\",\"dueDate\":\"2026-12-20\"}}"
        );
        let (status, activity) = call(
            addr,
            request(
                "POST",
                "/api/v1/holdings/acme/crm/activities",
                &maker,
                "crm-fixture-a",
                Some("crmj6-activity-1"),
                Some(&activity_create),
            ),
        )
        .await;
        assert_eq!(status, 200, "{activity}");
        let activity_id = receipt(&activity)["id"].as_str().unwrap().to_owned();
        assert!(!activity_id.is_empty(), "{activity}");
        assert_eq!(receipt(&activity)["version"], 1);
        let (stored_activity, stored_owner): (String, String) = sqlx::query_as(
            "SELECT status,owner_id FROM crm_lead_activities WHERE id=$1 AND lead_id=$2 AND company_id='company'",
        )
        .bind(&activity_id)
        .bind(&lead)
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(
            (stored_activity, stored_owner),
            ("open".to_owned(), "fixture-a".to_owned())
        );

        let complete = r#"{"action":"complete","expectedVersion":1,"reason":"Customer confirmed requirements"}"#;
        let activity_path = format!("/api/v1/holdings/acme/crm/activities/{activity_id}/changes");
        let (status, completed) = call(
            addr,
            request("POST", &activity_path, &maker, "crm-fixture-a", Some("crmj6-activity-complete-1"), Some(complete)),
        )
        .await;
        assert_eq!(status, 200, "{completed}");
        assert_eq!(receipt(&completed)["id"], activity_id.as_str());
        assert_eq!(receipt(&completed)["version"], 2);
        assert_eq!(receipt(&completed)["status"], "completed");
        let (status, replayed_activity) = call(
            addr,
            request("POST", &activity_path, &maker, "crm-fixture-a", Some("crmj6-activity-complete-1"), Some(complete)),
        )
        .await;
        assert_eq!(status, 200, "{replayed_activity}");
        let (act_status, outcome, act_version, events): (String, Option<String>, i64, i64) = sqlx::query_as(
            "SELECT a.status,a.outcome,a.version,(SELECT count(*) FROM crm_lead_activity_events e WHERE e.activity_id=a.id AND e.action='complete') FROM crm_lead_activities a WHERE a.id=$1 AND a.company_id='company'",
        )
        .bind(&activity_id)
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(act_status, "completed");
        assert_eq!(outcome.as_deref(), Some("Customer confirmed requirements"));
        assert_eq!((act_version, events), (2, 1));
        let receipts: i64 =
            sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id='crmj6-activity-complete-1'")
                .fetch_one(db)
                .await
                .unwrap();
        assert_eq!(receipts, 1);

        sqlx::query("INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,currency,order_date,due_date,state,subtotal_minor,tax_minor,source_id,version,created_by,created_at,updated_at) VALUES('crmj6-quote','company','branch-1',NULL,'quote','Q-J6','crmj6-customer',$1,'2026-12-01','2026-12-20','confirmed',100000,0,NULL,1,'fixture-a',1,1)")
            .bind(&currency)
            .execute(db)
            .await
            .unwrap();
        sqlx::query("INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,currency,order_date,due_date,state,subtotal_minor,tax_minor,source_id,version,created_by,created_at,updated_at) VALUES('crmj6-sale','company','branch-1',NULL,'sales','S-J6','crmj6-customer',$1,'2026-12-01','2026-12-20','confirmed',100000,0,'crmj6-quote',1,'fixture-a',1,1)")
            .bind(&currency)
            .execute(db)
            .await
            .unwrap();

        let opportunity_path = format!("/api/v1/holdings/acme/crm/leads/{lead}/opportunity/changes");
        let win = r#"{"action":"win","expectedVersion":1,"leadVersion":2,"salesId":"crmj6-sale","salesVersion":1,"reason":"Confirmed source sales order wins"}"#;
        let (status, early_win) = call(
            addr,
            request("POST", &opportunity_path, &maker, "crm-fixture-a", Some("crmj6-win-early-1"), Some(win)),
        )
        .await;
        assert_eq!(status, 409, "{early_win}");
        assert_eq!(early_win["error"]["code"], "CRM_QUOTATION_REQUIRED");
        assert_eq!(counts(db, &lead, "crmj6-win-early-1").await, (1, 0, 0, 0));

        let link_quote = r#"{"action":"link-quote","expectedVersion":1,"leadVersion":2,"quoteId":"crmj6-quote","quoteVersion":1,"reason":"Approved quotation linked"}"#;
        let (status, linked_quote) = call(
            addr,
            request("POST", &opportunity_path, &maker, "crm-fixture-a", Some("crmj6-linkquote-1"), Some(link_quote)),
        )
        .await;
        assert_eq!(status, 200, "{linked_quote}");
        assert_eq!(receipt(&linked_quote)["id"], lead.as_str());
        assert_eq!(receipt(&linked_quote)["version"], 2);
        assert_eq!(receipt(&linked_quote)["leadVersion"], 3);
        assert_eq!(receipt(&linked_quote)["stage"], "proposal");
        assert_eq!(counts(db, &lead, "crmj6-linkquote-1").await, (1, 1, 1, 1));

        sqlx::query("UPDATE commerce_orders SET state='converted' WHERE id='crmj6-quote' AND company_id='company'")
            .execute(db)
            .await
            .unwrap();
        let win = r#"{"action":"win","expectedVersion":2,"leadVersion":3,"salesId":"crmj6-sale","salesVersion":1,"reason":"Confirmed source sales order wins"}"#;
        let (status, won) = call(
            addr,
            request("POST", &opportunity_path, &maker, "crm-fixture-a", Some("crmj6-win-1"), Some(win)),
        )
        .await;
        assert_eq!(status, 200, "{won}");
        assert_eq!(receipt(&won)["id"], lead.as_str());
        assert_eq!(receipt(&won)["version"], 3);
        assert_eq!(receipt(&won)["leadVersion"], 4);
        assert_eq!(receipt(&won)["stage"], "won");
        assert_eq!(counts(db, &lead, "crmj6-win-1").await, (1, 1, 1, 1));
        let (status, replayed_win) = call(
            addr,
            request("POST", &opportunity_path, &maker, "crm-fixture-a", Some("crmj6-win-1"), Some(win)),
        )
        .await;
        assert_eq!(status, 200, "{replayed_win}");
        assert_eq!(receipt(&replayed_win)["stage"], "won");
        assert_eq!(counts(db, &lead, "crmj6-win-1").await, (1, 1, 1, 1));
        assert_eq!(counts(other_db, &lead, "crmj6-win-1").await, (0, 0, 0, 0));

        let (lead_status, lead_version, stage, opp_version, sales_id, win_source, expected): (
            String,
            i64,
            String,
            i64,
            Option<String>,
            Option<String>,
            i64,
        ) = sqlx::query_as(
            "SELECT l.status,l.version,o.stage,o.version,o.sales_id,o.win_source,o.expected_minor FROM crm_leads l JOIN crm_opportunities o ON o.lead_id=l.id WHERE l.id=$1 AND o.id=$2 AND l.company_id='company'",
        )
        .bind(&lead)
        .bind(&opportunity)
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(lead_status, "qualified");
        assert_eq!(lead_version, 4);
        assert_eq!(stage, "won");
        assert_eq!(opp_version, 3);
        assert_eq!(sales_id.as_deref(), Some("crmj6-sale"));
        assert_eq!(win_source.as_deref(), Some("sales"));
        assert_eq!(expected, 100000);
        let win_events: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM crm_case_events WHERE lead_id=$1 AND opportunity_id=$2 AND action='win'",
        )
        .bind(&lead)
        .bind(&opportunity)
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(win_events, 1);

        let (status, detail) = call(
            addr,
            request("GET", &format!("/api/v1/holdings/acme/crm/leads/{lead}"), &maker, "crm-fixture-a", None, None),
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["row"]["id"], lead.as_str());
    }
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        seed(&p).await;
        let mut document = private_fixture::document(&p.system.control, &p.system.holdings).await;
        document["crmCompanies"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
        document["financeJournalReads"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
        let configuration = DevelopmentApiConfiguration::parse(&document.to_string()).unwrap();
        let runtime = assemble_development_api(
            configuration,
            p.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = runtime.router();
        let mut server = tokio::task::JoinSet::new();
        server.spawn(async move {
            let _ = serve(listener, router).await;
        });
        let outcome = tokio::spawn(exercise(p, addr)).await;
        server.shutdown().await;
        runtime.close().await;
        outcome.unwrap();
    })
    .await;
}
