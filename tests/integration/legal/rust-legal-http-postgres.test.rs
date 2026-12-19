#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_legal_server::public::legal_records::{LegalHttpTarget, legal_router};
use erpx_platform_composition::finance_journal_detail_http::FinanceJournalReadScopeHeaders;
use erpx_platform_composition::legal::{LegalBackend, LegalConfiguration, LegalService};
use erpx_platform_runtime_server::public::http_support::{Router, serve};
use erpx_platform_shared_server::public::{Clock, CompanyId, HoldingId};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn router(p: &review::Prepared) -> Router {
    let service = Arc::new(LegalService::new(
        p.authorizer.clone(),
        LegalConfiguration::new(
            HoldingId::new("h001").unwrap(),
            "acme".into(),
            CompanyId::new("company").unwrap(),
        ),
        p.system.scenario.clock.clone(),
    ));
    let backend = Arc::new(LegalBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FinanceJournalReadScopeHeaders),
        service,
    ));
    legal_router(vec![LegalHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend,
    }])
    .unwrap()
}

async fn seed(p: &review::Prepared) {
    let pool = p.system.holdings[0].raw();
    let now = p.system.scenario.clock.now().get();
    sqlx::raw_sql(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
         VALUES('*','custom_finance_review',2,'[\"finance.read\",\"finance.write\",\"legal.read\",\"legal.edit\",\"module.legal.read\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0) \
         ON CONFLICT DO NOTHING;\
         UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_finance_review';\
         UPDATE assignments SET modules_json='[\"finance\",\"legal\"]' WHERE id='finance-fixture-a';\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) \
         VALUES('*','custom_no_legal','Synthetic denied role',false,1,'active') ON CONFLICT DO NOTHING;\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
         VALUES('*','custom_no_legal',1,'[\"finance.read\"]','[]','[\"holding\"]','fixture',0) ON CONFLICT DO NOTHING;\
         INSERT INTO legal_settings(company_id,enabled)VALUES('company',true);\
         INSERT INTO legal_items(id,company_id,branch_id,department_id,kind,title,description,classification,country,jurisdiction,language,currency,timezone,priority,due_date,owner_id,created_by,state,version,created_at,updated_at)VALUES\
           ('contract-1','company',NULL,NULL,'contract','Service agreement','Current service agreement','internal','TH','Thailand','th','THB','Asia/Bangkok','normal',NULL,'fixture-a','fixture-a','draft',1,0,300);\
         INSERT INTO legal_contracts(item_id,data)VALUES('contract-1','{\"contractType\":\"service\"}');\
         INSERT INTO legal_members(item_id,user_id,access)VALUES('contract-1','fixture-a','edit');\
         INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,body,locked,created_by,created_at)VALUES\
           ('contract-1-v1','contract-1',1,'Agreement','text/plain',repeat('a',64),11,'First text',false,'fixture-a',0);",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)\
         VALUES('denied-fixture-b','fixture-b','custom_no_legal','[\"finance\"]','company',$1,$2,3,'holding')",
    )
    .bind(now - 1000)
    .bind(now + 3_600_000)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE active_work_contexts SET assignment_id='denied-fixture-b',assignment_version=3 WHERE user_id='fixture-b'",
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn call(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream.write_all(raw.as_bytes()).await.unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();
    let text = String::from_utf8_lossy(&bytes).to_string();
    let status: u16 = text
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

const MAKER_STAMPS: &str = "x-erpx-context-company: company\r\nx-erpx-context-assignment: finance-fixture-a\r\nx-erpx-context-revision: 7\r\nx-erpx-context-assignment-version: 3\r\n";
const REVIEWER_STAMPS: &str = "x-erpx-context-company: company\r\nx-erpx-context-assignment: denied-fixture-b\r\nx-erpx-context-revision: 7\r\nx-erpx-context-assignment-version: 3\r\n";

fn get(path: &str, token: &str, stamps: &str) -> String {
    format!(
        "GET {path} HTTP/1.1\r\nhost: acme.example.test\r\ncookie: __Host-erpx-product={token}\r\n{stamps}connection: close\r\n\r\n"
    )
}

fn post(path: &str, token: &str, stamps: &str, key: &str, body: &str) -> String {
    format!(
        "POST {path} HTTP/1.1\r\nhost: acme.example.test\r\ncookie: __Host-erpx-product={token}\r\n{stamps}origin: https://acme.example.test\r\nidempotency-key: {key}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[tokio::test]
async fn legal_http_round_trip_persists_document_and_rejects_denied_role() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        seed(&p).await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = router(&p);
        let server = tokio::spawn(async move {
            let _ = serve(listener, app).await;
        });
        let maker = p.maker_token.expose().to_owned();
        let reviewer = p.reviewer_token.expose().to_owned();
        let pool = p.system.holdings[0].raw();

        let (status, value) = call(
            addr,
            get("/api/v1/holdings/acme/legal/records", &maker, MAKER_STAMPS),
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["enabled"], true);
        assert_eq!(value["data"]["total"], 1);
        assert_eq!(value["data"]["records"][0]["id"], "contract-1");
        assert_eq!(value["data"]["records"][0]["title"], "Service agreement");
        assert_eq!(value["context"]["userId"], "fixture-a");

        let (status, value) = call(
            addr,
            get("/api/v1/holdings/acme/legal/records/contract-1", &maker, MAKER_STAMPS),
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["item"]["id"], "contract-1");
        assert_eq!(value["data"]["item"]["version"], 1);
        assert_eq!(value["data"]["documents"].as_array().unwrap().len(), 1);
        assert_eq!(value["data"]["documents"][0]["body"], "First text");

        let command = r#"{"action":"document","id":"contract-1","expectedVersion":1,"name":"HTTP agreement","body":"Persisted over HTTP"}"#;
        let (status, saved) = call(
            addr,
            post(
                "/api/v1/holdings/acme/legal/commands",
                &maker,
                MAKER_STAMPS,
                "legal-http-doc-1",
                command,
            ),
        )
        .await;
        assert_eq!(status, 200, "{saved}");
        assert_eq!(saved["data"]["id"], "contract-1");
        assert_eq!(saved["data"]["version"], 2);
        assert_eq!(saved["data"]["state"], "draft");
        assert!(saved["data"]["documentId"].as_str().is_some_and(|id| !id.is_empty()));

        let bodies: Vec<String> =
            sqlx::query_scalar("SELECT body FROM legal_documents WHERE item_id='contract-1' ORDER BY version")
                .fetch_all(pool)
                .await
                .unwrap();
        assert_eq!(bodies, vec!["First text".to_owned(), "Persisted over HTTP".to_owned()]);
        let version: i64 =
            sqlx::query_scalar("SELECT version::bigint FROM legal_items WHERE id='contract-1'")
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(version, 2);

        let (status, value) = call(
            addr,
            get("/api/v1/holdings/acme/legal/records/contract-1", &maker, MAKER_STAMPS),
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["item"]["version"], 2);
        assert_eq!(value["data"]["documents"].as_array().unwrap().len(), 2);
        assert_eq!(value["data"]["documents"][0]["body"], "Persisted over HTTP");
        assert_eq!(value["data"]["documents"][0]["name"], "HTTP agreement");
        assert_eq!(value["data"]["documents"][0]["version"], 2);
        assert_eq!(value["data"]["documents"][1]["body"], "First text");
        assert_eq!(value["data"]["documents"][1]["version"], 1);

        let (status, replay) = call(
            addr,
            post(
                "/api/v1/holdings/acme/legal/commands",
                &maker,
                MAKER_STAMPS,
                "legal-http-doc-1",
                command,
            ),
        )
        .await;
        assert_eq!(status, 200, "{replay}");
        assert_eq!(replay["data"], saved["data"]);
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM legal_documents WHERE item_id='contract-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(count, 2);

        let (status, value) = call(
            addr,
            get("/api/v1/holdings/acme/legal/records", &reviewer, REVIEWER_STAMPS),
        )
        .await;
        assert_eq!(status, 403, "{value}");
        assert_eq!(value["error"]["code"], "MODULE_UNAVAILABLE");

        let denied = r#"{"action":"document","id":"contract-1","expectedVersion":2,"name":"Denied agreement","body":"Must not persist"}"#;
        let (status, value) = call(
            addr,
            post(
                "/api/v1/holdings/acme/legal/commands",
                &reviewer,
                REVIEWER_STAMPS,
                "legal-http-denied-1",
                denied,
            ),
        )
        .await;
        assert_eq!(status, 403, "{value}");
        assert_eq!(value["error"]["code"], "MODULE_UNAVAILABLE");
        let after: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM legal_documents WHERE item_id='contract-1'),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id='legal-http-denied-1')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after, (2, 0));

        server.abort();
    })
    .await;
}
