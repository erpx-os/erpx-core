#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_legal_server::public::auxiliary::{LegalAuxiliaryHttpTarget, legal_auxiliary_router};
use erpx_legal_server::public::legal_records::{LegalHttpTarget, legal_router};
use erpx_legal_server::public::legal_records_write_http::{
    LegalRecordsWriteHttpTarget, legal_records_write_router,
};
use erpx_legal_server::public::operations::{LegalOperationsHttpTarget, legal_operations_router};
use erpx_platform_composition::finance_journal_detail_http::FinanceJournalReadScopeHeaders;
use erpx_platform_composition::legal::{
    LegalBackend, LegalConfiguration, LegalFamilyBackend, LegalService,
};
use erpx_platform_runtime_server::public::http_support::{Router, serve};
use erpx_platform_shared_server::public::{Clock, CompanyId, HoldingId};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn router(p: &review::Prepared) -> Router {
    let configuration = LegalConfiguration::new(
        HoldingId::new("h001").unwrap(),
        "acme".into(),
        CompanyId::new("company").unwrap(),
    );
    let service = Arc::new(LegalService::new(
        p.authorizer.clone(),
        configuration.clone(),
        p.system.scenario.clock.clone(),
    ));
    let backend = Arc::new(LegalBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FinanceJournalReadScopeHeaders),
        service,
    ));
    let family = Arc::new(LegalFamilyBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FinanceJournalReadScopeHeaders),
        p.authorizer.clone(),
        configuration,
        p.system.scenario.clock.clone(),
    ));
    legal_router(vec![LegalHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend,
    }])
    .unwrap()
    .merge(
        legal_records_write_router(vec![LegalRecordsWriteHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            pool: p.pool.clone(),
            clock: p.system.scenario.clock.clone(),
            backend: family,
        }])
        .unwrap(),
    )
}

fn lease_router(p: &review::Prepared) -> Router {
    let configuration = LegalConfiguration::new(
        HoldingId::new("h001").unwrap(),
        "acme".into(),
        CompanyId::new("company").unwrap(),
    );
    let service = Arc::new(LegalService::new(
        p.authorizer.clone(),
        configuration.clone(),
        p.system.scenario.clock.clone(),
    ));
    let backend = Arc::new(LegalBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FinanceJournalReadScopeHeaders),
        service,
    ));
    let family = Arc::new(LegalFamilyBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FinanceJournalReadScopeHeaders),
        p.authorizer.clone(),
        configuration,
        p.system.scenario.clock.clone(),
    ));
    router(p)
        .merge(
            legal_auxiliary_router(vec![LegalAuxiliaryHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend,
            }])
            .unwrap(),
        )
        .merge(
            legal_operations_router(vec![LegalOperationsHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                pool: p.pool.clone(),
                clock: p.system.scenario.clock.clone(),
                backend: family,
            }])
            .unwrap(),
        )
}

async fn seed_lease_permissions(p: &review::Prepared) {
    let pool = p.system.holdings[0].raw();
    sqlx::raw_sql(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_finance_review',3,'[\"finance.read\",\"finance.write\",\"legal.read\",\"legal.edit\",\"legal.create\",\"legal.manage\",\"module.legal.read\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0) ON CONFLICT DO NOTHING; UPDATE iam_roles SET published_revision=3 WHERE company_id='*' AND id='custom_finance_review'; UPDATE assignments SET valid_from=0,valid_until=9007199254740991 WHERE id='finance-fixture-a';",
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn seed_lease_release(pool: &sqlx::PgPool, software_version: &str) {
    sqlx::raw_sql(
        "INSERT INTO company_business_acceptance(company_id,status,version,requested_by,requested_at,reason,updated_at)VALUES('company','accepted',2,'fixture-b',0,'Seeded setup acceptance',0);\
         INSERT INTO company_legal_release_revisions(company_id,revision)VALUES('company',3)ON CONFLICT(company_id)DO UPDATE SET revision=3;",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO company_release_acceptances(id,company_id,scope_version,software_version,configuration_revision,setup_version,evidence_sha256,evidence_json,requested_by,reason,version,revoked_at,created_at,updated_at)VALUES('legal-lease-rel-1','company','legal-th-operations-v1',$1,3,2,repeat('d',64),'[{\"criterionId\":\"legal_workflows\",\"summary\":\"Seeded lease proof\"}]','fixture-b','Seeded lease acceptance',1,NULL,1700000000000,1700000000000)",
    )
    .bind(software_version)
    .execute(pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO company_release_gate_reviews(company_id,release_id,criterion_id,state,reviewer_id,assignment_id,permission,reason,reviewed_at)VALUES('company','legal-lease-rel-1','legal_workflows','passed','fixture-a','matter-owner-fixture-a','legal.manage','Reviewed',1700000001000);",
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn seed(p: &review::Prepared) {
    let pool = p.system.holdings[0].raw();
    let now = p.system.scenario.clock.now().get();
    sqlx::raw_sql(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
         VALUES('*','custom_finance_review',2,'[\"finance.read\",\"finance.write\",\"legal.read\",\"legal.edit\",\"legal.create\",\"module.legal.read\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0) \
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
           ('contract-1-v1','contract-1',1,'Agreement','text/plain',repeat('a',64),11,'First text',false,'fixture-a',0);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES('matter-owner-fixture-a','fixture-a','custom_finance_review','[\"finance\",\"legal\"]','company',0,9007199254740991,3,'holding') ON CONFLICT DO NOTHING;",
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
const FOREIGN_STAMPS: &str = "x-erpx-context-company: foreign-company\r\nx-erpx-context-assignment: finance-fixture-a\r\nx-erpx-context-revision: 7\r\nx-erpx-context-assignment-version: 3\r\n";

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

        let matter = r#"{"action":"create","item":{"kind":"matter","title":"Labour dispute","description":"","classification":"confidential","country":"TH","jurisdiction":"Thailand","language":"th","currency":"THB","timezone":"Asia/Bangkok","priority":"high","dueDate":"2027-01-31","ownerId":"fixture-a","data":{"parties":"Acme v Supplier","exposure":125000}}}"#;
        let (status, created) = call(
            addr,
            post(
                "/api/v1/holdings/acme/legal/records-write/commands",
                &maker,
                MAKER_STAMPS,
                "legal-http-matter-1",
                matter,
            ),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        assert_eq!(created["data"]["id"], "legal-http-matter-1");
        assert_eq!(created["data"]["version"], 1);

        let (status, value) = call(
            addr,
            get(
                "/api/v1/holdings/acme/legal/records/legal-http-matter-1",
                &maker,
                MAKER_STAMPS,
            ),
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["item"]["id"], "legal-http-matter-1");
        assert_eq!(value["data"]["item"]["kind"], "matter");
        assert_eq!(value["data"]["item"]["title"], "Labour dispute");
        assert_eq!(value["data"]["item"]["owner_id"], "fixture-a");
        assert_eq!(value["data"]["item"]["state"], "draft");
        assert_eq!(value["data"]["item"]["version"], 1);
        assert_eq!(value["data"]["item"]["data"]["parties"], "Acme v Supplier");
        assert_eq!(value["data"]["item"]["data"]["exposure"], 125000);
        assert_eq!(value["data"]["documents"].as_array().unwrap().len(), 0);

        let (status, value) = call(
            addr,
            get(
                "/api/v1/holdings/acme/legal/records?kind=matter&page=1",
                &maker,
                MAKER_STAMPS,
            ),
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["total"], 1);
        assert_eq!(value["data"]["records"][0]["id"], "legal-http-matter-1");
        assert_eq!(value["data"]["records"][0]["kind"], "matter");
        assert_eq!(value["data"]["records"][0]["version"], 1);

        let row: (String, String, String, String, i64) = sqlx::query_as(
            "SELECT kind,title,owner_id,state,version::bigint FROM legal_items WHERE id='legal-http-matter-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            row,
            (
                "matter".to_owned(),
                "Labour dispute".to_owned(),
                "fixture-a".to_owned(),
                "draft".to_owned(),
                1,
            )
        );
        let subtype: serde_json::Value = sqlx::query_scalar(
            "SELECT data FROM legal_matters WHERE item_id='legal-http-matter-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(subtype["parties"], "Acme v Supplier");
        assert_eq!(subtype["exposure"], 125000);

        let (status, value) = call(
            addr,
            post(
                "/api/v1/holdings/acme/legal/records-write/commands",
                &reviewer,
                REVIEWER_STAMPS,
                "legal-http-matter-denied-1",
                matter,
            ),
        )
        .await;
        assert_eq!(status, 403, "{value}");
        assert_eq!(value["error"]["code"], "MODULE_UNAVAILABLE");
        let denied_row: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM legal_items WHERE id='legal-http-matter-denied-1'),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id='legal-http-matter-denied-1')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(denied_row, (0, 0));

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

        let before: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT version::bigint FROM legal_items WHERE id='contract-1'),\
             (SELECT count(*)::bigint FROM legal_documents WHERE item_id='contract-1')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(before, (2, 2));

        let (status, value) = call(
            addr,
            get("/api/v1/holdings/acme/legal/records/contract-1", &maker, FOREIGN_STAMPS),
        )
        .await;
        assert_eq!(status, 403, "{value}");
        assert_eq!(value["error"]["code"], "LEGAL_SCOPE_REQUIRED");
        assert!(value.get("data").is_none());
        let leaked = value.to_string();
        assert!(!leaked.contains("Service agreement") && !leaked.contains("Persisted over HTTP"));

        let (status, value) = call(
            addr,
            get("/api/v1/holdings/acme/legal/records", &maker, FOREIGN_STAMPS),
        )
        .await;
        assert_eq!(status, 403, "{value}");
        assert_eq!(value["error"]["code"], "LEGAL_SCOPE_REQUIRED");
        assert!(value.get("data").is_none());

        let foreign = r#"{"action":"document","id":"contract-1","expectedVersion":2,"name":"Foreign agreement","body":"Must not persist cross-company"}"#;
        let (status, value) = call(
            addr,
            post(
                "/api/v1/holdings/acme/legal/commands",
                &maker,
                FOREIGN_STAMPS,
                "legal-http-foreign-1",
                foreign,
            ),
        )
        .await;
        assert_eq!(status, 403, "{value}");
        assert_eq!(value["error"]["code"], "LEGAL_SCOPE_REQUIRED");

        let after: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT version::bigint FROM legal_items WHERE id='contract-1'),\
             (SELECT count(*)::bigint FROM legal_documents WHERE item_id='contract-1'),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id='legal-http-foreign-1'),\
             (SELECT count(*)::bigint FROM legal_documents WHERE body='Must not persist cross-company')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after, (before.0, before.1, 0, 0));
        let bodies: Vec<String> =
            sqlx::query_scalar("SELECT body FROM legal_documents WHERE item_id='contract-1' ORDER BY version")
                .fetch_all(pool)
                .await
                .unwrap();
        assert_eq!(bodies, vec!["First text".to_owned(), "Persisted over HTTP".to_owned()]);

        server.abort();
    })
    .await;
}

#[tokio::test]
#[ignore = "requires ERPX_TEST_ADMIN_URL leased databases and ERPX_LEGAL_LEASE_FILE"]
async fn legal_http_postgres_live_lease_serves_seeded_thailand_matter_and_releases() {
    let admin_url = std::env::var("ERPX_TEST_ADMIN_URL")
        .expect("ERPX_TEST_ADMIN_URL required for the Legal lease harness");
    assert!(
        !admin_url.trim().is_empty(),
        "ERPX_TEST_ADMIN_URL required for the Legal lease harness"
    );
    let lease_file = std::env::var("ERPX_LEGAL_LEASE_FILE")
        .expect("ERPX_LEGAL_LEASE_FILE required for the Legal lease harness");
    assert!(
        !lease_file.trim().is_empty(),
        "ERPX_LEGAL_LEASE_FILE required for the Legal lease harness"
    );
    let lease_path = std::path::PathBuf::from(&lease_file);
    let lease_dir = lease_path
        .parent()
        .expect("lease file parent directory required");
    assert!(
        lease_dir.is_dir(),
        "lease file parent directory must already exist"
    );
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        seed(&p).await;
        seed_lease_permissions(&p).await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let port = addr.port();
        let app = lease_router(&p);
        let server = tokio::spawn(async move {
            let _ = serve(listener, app).await;
        });
        let maker = p.maker_token.expose().to_owned();
        let pool = p.system.holdings[0].raw();

        let preview = r#"{"action":"import.preview","rows":[{"kind":"rule","title":"Lease rule","ownerId":"fixture-a","description":"lease preview","data":{"source":"https://example.test/law","applicability":"Lease applicability","procedure":"Lease procedure","effectiveDate":"","reviewNote":""}},{"kind":"template","title":"Lease template","ownerId":"fixture-a","description":"lease preview","data":{"templateType":"template","variables":"buyer","body":"Lease body {{buyer}}"}}]}"#;
        let (status, value) = call(
            addr,
            post(
                "/api/v1/holdings/acme/legal",
                &maker,
                MAKER_STAMPS,
                "legal-http-lease-thailand-preview-1",
                preview,
            ),
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["count"], 2, "{value}");
        assert_eq!(value["data"]["errors"].as_array().unwrap().len(), 0, "{value}");
        assert_eq!(value["data"]["rows"].as_array().unwrap().len(), 2, "{value}");
        let digest = value["data"]["digest"].as_str().unwrap();
        assert_eq!(digest.len(), 64, "{value}");
        assert!(digest.bytes().all(|byte| byte.is_ascii_hexdigit()), "{value}");

        let (status, value) = call(
            addr,
            get(
                "/api/v1/holdings/acme/legal/release-acceptance",
                &maker,
                MAKER_STAMPS,
            ),
        )
        .await;
        assert_eq!(status, 200, "{value}");
        let data = value.get("data").cloned().unwrap_or_else(|| value.clone());
        assert_eq!(data["inputs"]["scopeVersion"], "legal-th-operations-v1", "{data}");
        assert!(data["release"].is_null(), "{data}");
        let software = data["inputs"]["softwareVersion"]
            .as_str()
            .expect("software version")
            .to_owned();
        seed_lease_release(pool, &software).await;

        let (status, value) = call(
            addr,
            get(
                "/api/v1/holdings/acme/legal/release-acceptance",
                &maker,
                MAKER_STAMPS,
            ),
        )
        .await;
        assert_eq!(status, 200, "{value}");
        let data = value.get("data").cloned().unwrap_or_else(|| value.clone());
        assert_eq!(data["release"]["id"], "legal-lease-rel-1", "{data}");
        assert_eq!(data["inputs"]["setupAccepted"], true, "{data}");
        assert_eq!(data["inputs"]["setupVersion"], 2, "{data}");
        assert_eq!(data["inputs"]["configurationRevision"], 3, "{data}");
        assert_eq!(data["gates"][0]["id"], "legal_workflows", "{data}");
        assert_eq!(data["gates"][0]["state"], "passed", "{data}");
        assert_eq!(data["gates"][0]["reviewerId"], "fixture-a", "{data}");

        let matter = r#"{"action":"create","item":{"kind":"matter","title":"Lease matter","description":"","classification":"confidential","country":"TH","jurisdiction":"Thailand","language":"th","currency":"THB","timezone":"Asia/Bangkok","priority":"high","dueDate":"2027-01-31","ownerId":"fixture-a","data":{"parties":"Acme v Supplier","exposure":125000}}}"#;
        let (status, created) = call(
            addr,
            post(
                "/api/v1/holdings/acme/legal/records-write/commands",
                &maker,
                MAKER_STAMPS,
                "legal-http-lease-matter-1",
                matter,
            ),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        assert_eq!(created["data"]["id"], "legal-http-lease-matter-1");
        assert_eq!(created["data"]["version"], 1);

        let (status, value) = call(
            addr,
            get(
                "/api/v1/holdings/acme/legal/records?kind=matter&page=1",
                &maker,
                MAKER_STAMPS,
            ),
        )
        .await;
        assert_eq!(status, 200, "{value}");
        let ids: Vec<&str> = value["data"]["records"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|record| record["id"].as_str())
            .collect();
        assert!(ids.contains(&"legal-http-lease-matter-1"), "{value}");

        let release_path = format!("{lease_file}.release");
        let _ = std::fs::remove_file(&release_path);
        let base = format!("http://127.0.0.1:{port}");
        let text = serde_json::json!({
            "base_url": base.clone(),
            "host": "acme.example.test",
            "cookie": format!("__Host-erpx-product={maker}"),
            "headers": {
                "x-erpx-context-company": "company",
                "x-erpx-context-assignment": "finance-fixture-a",
                "x-erpx-context-revision": "7",
                "x-erpx-context-assignment-version": "3",
                "origin": "https://acme.example.test"
            },
            "slug": "acme"
        })
        .to_string();
        let write_result = {
            use std::io::Write as _;
            use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
            match std::fs::symlink_metadata(&lease_path) {
                Ok(meta) if meta.file_type().is_symlink() => Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "lease file path is a symlink",
                )),
                _ => {
                    if lease_path.exists() {
                        let _ = std::fs::set_permissions(
                            &lease_path,
                            std::fs::Permissions::from_mode(0o600),
                        );
                    }
                    let mut opened = std::fs::OpenOptions::new()
                        .write(true)
                        .create(true)
                        .truncate(true)
                        .mode(0o600)
                        .open(&lease_path);
                    match &mut opened {
                        Ok(file) => file.write_all(text.as_bytes()),
                        Err(error) => {
                            Err(std::io::Error::new(error.kind(), "lease file open failed"))
                        }
                    }
                }
            }
        };
        if let Err(error) = write_result {
            server.abort();
            panic!("lease file write failed: {error}");
        }
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&lease_path)
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "lease file mode must be 0600");
        }
        eprintln!("legal http lease ready base={base} holding=acme lease_file={lease_file}");
        let mut released = false;
        for _ in 0..2400 {
            if std::path::Path::new(&release_path).exists() {
                released = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        server.abort();
        let _ = std::fs::remove_file(&lease_path);
        let _ = std::fs::remove_file(&release_path);
        assert!(released, "lease release not signalled at {release_path}");
    })
    .await;
}
