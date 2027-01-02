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
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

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
        "UPDATE assignments SET modules_json='[\"finance\",\"manufacturing\"]',version=$1 WHERE id='finance-fixture-a'",
    )
    .bind(version)
    .execute(pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "UPDATE assignments SET modules_json='[\"finance\",\"manufacturing\"]' WHERE id='finance-fixture-b'",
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
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) \
         VALUES('branch','branch','branch','Branch','company','company','branch','active') ON CONFLICT DO NOTHING;\
         INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version) \
         VALUES('output','company','OUT','Bounded output','each',1000,0,'active',1),\
         ('material-a','company','MA','Material A','each',100,0,'active',1),\
         ('material-b','company','MB','Material B','each',250,0,'active',1) ON CONFLICT DO NOTHING;\
         INSERT INTO production_resources(id,company_id,branch_id,code,name,daily_minutes,work_weekdays_json,status,version,created_by,created_at,updated_at) \
         VALUES('resource','company','branch','CELL','Assembly cell',480,'[1,2,3,4,5]','active',1,'fixture-a',10,20) ON CONFLICT DO NOTHING",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

const CREATE_BODY: &str = r#"{"name":"Live assembly","mode":"bom","outputProductId":"output","batchQuantity":"10","expectedYieldBps":9800,"lines":[{"productId":"material-a","quantity":"1.5","substitutionGroup":"secondary"},{"productId":"material-b","quantity":"2.5"}],"operations":[{"resourceId":"resource","name":"Assemble","setupMinutes":5,"runMinutesPerBatch":30}]}"#;

fn request(
    method: &str,
    path: &str,
    token: &str,
    assignment: &str,
    version: &str,
    key: Option<&str>,
    body: Option<&str>,
) -> String {
    let mut raw = format!(
        "{method} {path} HTTP/1.1\r\nhost: acme.example.test\r\ncookie: __Host-erpx-product={token}\r\norigin: https://acme.example.test\r\nx-erpx-context-company: company\r\nx-erpx-context-assignment: {assignment}\r\nx-erpx-context-revision: 7\r\nx-erpx-context-assignment-version: {version}\r\n"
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
    stream.read_to_end(&mut bytes).await.unwrap();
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

#[tokio::test]
async fn manufacturing_gateway_specification_cas_stale_rejected_fresh_accepted() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
                "finance.read",
                "records.read",
                "records.write",
                "records.review",
                "module.manufacturing.read",
            ],
            4,
        )
        .await;
        seed(&p).await;
        let mut document = private_fixture::document(&p.system.control, &p.system.holdings).await;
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
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let maker = p.maker_token.expose().to_owned();
        let reviewer = p.reviewer_token.expose().to_owned();
        let pool = p.system.holdings[0].raw();

        let (status, created) = call(
            addr,
            request(
                "POST",
                "/api/v1/holdings/acme/manufacturing/specifications",
                &maker,
                "finance-fixture-a",
                "4",
                Some("mfg-gw-cas-create-1"),
                Some(CREATE_BODY),
            ),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let id = created["data"]["id"].as_str().expect("specification id").to_owned();
        assert_eq!(created["data"]["status"], "draft", "{created}");
        assert_eq!(created["data"]["version"], 1, "{created}");

        let (status, approved) = call(
            addr,
            request(
                "POST",
                &format!("/api/v1/holdings/acme/manufacturing/specifications/{id}"),
                &reviewer,
                "finance-fixture-b",
                "3",
                Some("mfg-gw-cas-approve-1"),
                Some(r#"{"action":"approve","expectedVersion":1,"reason":"Independent review of live specification."}"#),
            ),
        )
        .await;
        assert_eq!(status, 200, "{approved}");
        assert_eq!(approved["data"]["status"], "approved", "{approved}");
        assert_eq!(approved["data"]["version"], 2, "{approved}");

        let (status, replayed_approve) = call(
            addr,
            request(
                "POST",
                &format!("/api/v1/holdings/acme/manufacturing/specifications/{id}"),
                &reviewer,
                "finance-fixture-b",
                "3",
                Some("mfg-gw-cas-approve-1"),
                Some(r#"{"action":"approve","expectedVersion":1,"reason":"Independent review of live specification."}"#),
            ),
        )
        .await;
        assert_eq!(status, 200, "{replayed_approve}");
        assert_eq!(replayed_approve["data"]["id"], id, "{replayed_approve}");
        assert_eq!(replayed_approve["data"]["status"], "approved", "{replayed_approve}");
        assert_eq!(replayed_approve["data"]["version"], 2, "{replayed_approve}");

        let after_replay: (String, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT status FROM manufacturing_specifications WHERE id=$1 AND company_id='company'),\
             (SELECT version FROM manufacturing_specifications WHERE id=$1 AND company_id='company'),\
             (SELECT count(*)::bigint FROM command_receipts WHERE record_id=$1),\
             (SELECT count(*)::bigint FROM audit_events WHERE record_id=$1 AND record_type='manufacturing_specification'),\
             (SELECT count(*)::bigint FROM outbox_events WHERE aggregate_id=$1 AND aggregate_type='manufacturing_specification')",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after_replay, ("approved".to_owned(), 2, 2, 2, 2));

        let (status, stale_approve) = call(
            addr,
            request(
                "POST",
                &format!("/api/v1/holdings/acme/manufacturing/specifications/{id}"),
                &reviewer,
                "finance-fixture-b",
                "3",
                Some("mfg-gw-cas-stale-approve"),
                Some(r#"{"action":"approve","expectedVersion":1,"reason":"Stale approve attempt over live HTTP."}"#),
            ),
        )
        .await;
        assert_eq!(status, 409, "{stale_approve}");
        assert_eq!(stale_approve["error"]["code"], "CONFLICT", "{stale_approve}");

        let (status, stale_retire) = call(
            addr,
            request(
                "POST",
                &format!("/api/v1/holdings/acme/manufacturing/specifications/{id}"),
                &maker,
                "finance-fixture-a",
                "4",
                Some("mfg-gw-cas-stale-retire"),
                Some(r#"{"action":"retire","expectedVersion":1,"reason":"Stale retire attempt over live HTTP."}"#),
            ),
        )
        .await;
        assert_eq!(status, 409, "{stale_retire}");
        assert_eq!(stale_retire["error"]["code"], "CONFLICT", "{stale_retire}");

        let (status, retired) = call(
            addr,
            request(
                "POST",
                &format!("/api/v1/holdings/acme/manufacturing/specifications/{id}"),
                &maker,
                "finance-fixture-a",
                "4",
                Some("mfg-gw-cas-retire-2"),
                Some(r#"{"action":"retire","expectedVersion":2,"reason":"Fresh retire over live HTTP."}"#),
            ),
        )
        .await;
        assert_eq!(status, 200, "{retired}");
        assert_eq!(retired["data"]["status"], "retired", "{retired}");
        assert_eq!(retired["data"]["version"], 3, "{retired}");

        let row: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM manufacturing_specifications WHERE id=$1 AND company_id='company'",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(row, ("retired".to_owned(), 3));

        let evidence: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM command_receipts WHERE record_id=$1),\
             (SELECT count(*)::bigint FROM audit_events WHERE record_id=$1 AND record_type='manufacturing_specification'),\
             (SELECT count(*)::bigint FROM outbox_events WHERE aggregate_id=$1 AND aggregate_type='manufacturing_specification')",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(evidence, (3, 3, 3));

        server.abort();
        runtime.close().await;
    })
    .await;
}
