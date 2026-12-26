#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_agent_server::public::guided_intake_ports::AiProviderEnv;
use erpx_agent_server::public::menu_generation::{
    MenuGenerationTransport, MenuGenerationTransportFuture,
};
use erpx_agent_server::public::transport::{
    AiContentPart, AiEndpoint, AiMessage, AiMessageContent, AiRole, GeneratedJson,
};
use erpx_platform_composition::agent_menu_generation::{
    MenuGenerationHttpBackendImpl, supplementary_menu_generation_router,
};
use erpx_platform_runtime_server::public::http_support::serve;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const SLUG: &str = "acme";
const HOST: &str = "acme.example.test";
const ORIGIN: &str = "https://acme.example.test";
const PATH: &str = "/api/v1/holdings/acme/agent/supplementary-menus/generate";
const COMPANY: &str = "company";
const HOLDING: &str = "holding-1";
const MENU: &str = "menu-shift-record";
const CONN: &str = "conn-local-1";
const MODEL: &str = "synthetic-local-model";
const CONN_BYOK: &str = "conn-byok-1";
const BYOK_MODEL: &str = "synthetic-byok-model";
const BYOK_BASE: &str = "https://provider.example.test/v1";
const BYOK_HOST: &str = "provider.example.test";

const CONTEXT: &str = "x-erpx-context-user: editor-1\r\nx-erpx-context-company: company\r\nx-erpx-context-assignment: assignment-1\r\nx-erpx-context-revision: 7\r\nx-erpx-context-assignment-version: 3\r\n";
const MANAGERS_MONEY: &str = "x-erpx-context-permissions: agent.menu.publish,agent.menu.money.read\r\nx-erpx-context-roles: managers\r\n";
const MANAGERS_NO_MONEY: &str =
    "x-erpx-context-permissions: agent.menu.publish\r\nx-erpx-context-roles: managers\r\n";
const VIEWERS_PUBLISH: &str =
    "x-erpx-context-permissions: agent.menu.publish\r\nx-erpx-context-roles: viewers\r\n";
const MANAGERS_NO_PUBLISH: &str =
    "x-erpx-context-permissions: agent.menu.money.read\r\nx-erpx-context-roles: managers\r\n";

fn approved() -> BTreeSet<String> {
    [
        "shift.note".to_owned(),
        "shift.amount".to_owned(),
        "shift.audit".to_owned(),
    ]
    .into_iter()
    .collect()
}

fn source() -> Value {
    json!({
        "id": MENU,
        "companyId": COMPANY,
        "title": "Shift record",
        "version": 1,
        "state": "draft",
        "storage": {"collection": "ext_shift_records"},
        "fields": [
            {"name": "note", "label": "Note", "kind": "text", "required": true, "readAudience": ["managers"], "extensionField": "shift.note"},
            {"name": "amount", "label": "Amount", "kind": "money", "required": false, "readAudience": ["managers"], "extensionField": "shift.amount"},
            {"name": "audit", "label": "Audit Review", "kind": "text", "required": false, "readAudience": ["auditors"], "extensionField": "shift.audit"}
        ]
    })
}

fn field_names(value: &Value) -> BTreeSet<String> {
    value["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|field| field["name"].as_str().unwrap().to_owned())
        .collect()
}

fn set(values: &[&str]) -> BTreeSet<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

fn migration_root() -> std::path::PathBuf {
    let mut dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    loop {
        let candidate = dir.join("migrations/postgres");
        if dir.join("migrations").exists() && candidate.is_dir() {
            return candidate;
        }
        if !dir.pop() {
            panic!("workspace migrations/postgres not found");
        }
    }
}

async fn migrate(pool: &DatabasePool) {
    let files = load_migrations(migration_root(), MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
}

async fn seed(pool: &DatabasePool, base_url: &str) {
    sqlx::query(
        "INSERT INTO beta_bootstrap(singleton,holding_id,owner_user_id,created_at) \
         VALUES(1,$1,'menu-owner',0) ON CONFLICT(singleton) DO NOTHING",
    )
    .bind(HOLDING)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) \
         VALUES($1,'company','company','Synthetic Company',NULL,$1,NULL,'active') \
         ON CONFLICT(id) DO NOTHING",
    )
    .bind(COMPANY)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO ai_connections(id,company_id,name,version,draft_revision,active_revision,disabled,deleted_at,created_by,created_at,updated_at) \
         VALUES($1,$2,'Synthetic Local',1,1,1,0,NULL,'menu-owner',0,0)",
    )
    .bind(CONN)
    .bind(COMPANY)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO ai_connection_revisions(connection_id,revision,base_url,auth_mode,credential_json,text_model,image_model,tested_at,text_verified,image_verified,test_error,created_by,created_at,provider_preset,text_protocol,image_protocol) \
         VALUES($1,1,$2,'none',NULL,$3,NULL,0,1,0,NULL,'menu-owner',0,'local','chat-completions','chat-completions')",
    )
    .bind(CONN)
    .bind(base_url)
    .bind(MODEL)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO ai_company_settings(company_id,version,mode,text_connection_id,image_connection_id,image_mode,updated_by,updated_at) \
         VALUES($1,2,'custom',$2,NULL,'default','menu-owner',0)",
    )
    .bind(COMPANY)
    .bind(CONN)
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_byok(pool: &DatabasePool) {
    sqlx::query(
        "INSERT INTO ai_connections(id,company_id,name,version,draft_revision,active_revision,disabled,deleted_at,created_by,created_at,updated_at) \
         VALUES($1,$2,'Synthetic BYOK',1,1,1,0,NULL,'menu-owner',0,0)",
    )
    .bind(CONN_BYOK)
    .bind(COMPANY)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO ai_connection_revisions(connection_id,revision,base_url,auth_mode,credential_json,text_model,image_model,tested_at,text_verified,image_verified,test_error,created_by,created_at,provider_preset,text_protocol,image_protocol) \
         VALUES($1,1,$2,'none',NULL,$3,NULL,0,1,0,NULL,'menu-owner',0,'custom','chat-completions','chat-completions')",
    )
    .bind(CONN_BYOK)
    .bind(BYOK_BASE)
    .bind(BYOK_MODEL)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "UPDATE ai_company_settings SET version=3,text_connection_id=$2 WHERE company_id=$1",
    )
    .bind(COMPANY)
    .bind(CONN_BYOK)
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn usage_count(pool: &DatabasePool, funding: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM ai_provider_usage WHERE company_id=$1 AND funding_source=$2",
    )
    .bind(COMPANY)
    .bind(funding)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

fn message_text(message: &AiMessage) -> String {
    match &message.content {
        AiMessageContent::Text(text) => text.clone(),
        AiMessageContent::Parts(parts) => parts
            .iter()
            .map(|part| match part {
                AiContentPart::Text(text) | AiContentPart::ImageUrl(text) => text.clone(),
            })
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

struct ByokTransport {
    calls: Arc<Mutex<Vec<String>>>,
}

impl MenuGenerationTransport for ByokTransport {
    fn generate<'a>(
        &'a self,
        endpoint: &'a AiEndpoint,
        messages: &'a [AiMessage],
        _max_tokens: i64,
    ) -> MenuGenerationTransportFuture<'a> {
        Box::pin(async move {
            let joined = messages
                .iter()
                .map(message_text)
                .collect::<Vec<_>>()
                .join("\n");
            let version = {
                let mut calls = self.calls.lock().unwrap();
                calls.push(format!("{}|{joined}", endpoint.base_url));
                calls.len() as i64 + 10
            };
            let user = messages
                .iter()
                .find(|message| message.role == AiRole::User)
                .map(message_text)
                .unwrap();
            let request: Value = serde_json::from_str(&user).unwrap();
            let fields = request["projectedSchema"]["fields"].clone();
            let title = fields[0]["label"]
                .as_str()
                .unwrap_or("Shift record")
                .to_owned();
            Ok(GeneratedJson {
                result: json!({
                    "id": request["menuId"],
                    "companyId": request["companyId"],
                    "title": title,
                    "version": version,
                    "state": "draft",
                    "storage": {"collection": "ext_shift_records"},
                    "fields": fields
                }),
                input_tokens: 11,
                output_tokens: 7,
            })
        })
    }
}

fn synth_draft(body: &str, version: i64) -> Value {
    let wire: Value = serde_json::from_str(body).unwrap();
    let user = wire["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["role"] == "user")
        .unwrap()["content"]
        .as_str()
        .unwrap();
    let request: Value = serde_json::from_str(user).unwrap();
    let fields = request["projectedSchema"]["fields"].clone();
    let title = fields[0]["label"]
        .as_str()
        .unwrap_or("Shift record")
        .to_owned();
    json!({
        "id": request["menuId"],
        "companyId": request["companyId"],
        "title": title,
        "version": version,
        "state": "draft",
        "storage": {"collection": "ext_shift_records"},
        "fields": fields
    })
}

async fn read_request(stream: &mut tokio::net::TcpStream) -> String {
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let read = tokio::time::timeout(std::time::Duration::from_secs(5), stream.read(&mut chunk))
            .await
            .expect("synthetic provider read")
            .unwrap();
        if read == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..read]);
        let text = String::from_utf8_lossy(&buf);
        if let Some(split) = text.find("\r\n\r\n") {
            let head = &text[..split];
            let length: usize = head
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.trim()
                        .eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse().ok())
                        .flatten()
                })
                .unwrap_or(0);
            if buf.len() >= split + 4 + length {
                break;
            }
        }
    }
    let text = String::from_utf8_lossy(&buf).into_owned();
    text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned()
}

async fn spawn_synth() -> (
    SocketAddr,
    Arc<Mutex<Vec<String>>>,
    tokio::task::JoinHandle<()>,
) {
    let calls = Arc::new(Mutex::new(Vec::<String>::new()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = calls.clone();
    let server = tokio::spawn(async move {
        loop {
            let (mut stream, _) = match listener.accept().await {
                Ok(pair) => pair,
                Err(_) => break,
            };
            let seen = seen.clone();
            tokio::spawn(async move {
                let body = read_request(&mut stream).await;
                let version = {
                    let mut calls = seen.lock().unwrap();
                    calls.push(body.clone());
                    calls.len() as i64 + 1
                };
                let draft = synth_draft(&body, version);
                let envelope = json!({
                    "choices": [{"finish_reason": "stop", "message": {"content": draft.to_string()}}],
                    "usage": {"prompt_tokens": 11, "completion_tokens": 7}
                });
                let payload = envelope.to_string();
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    payload.len(),
                    payload
                );
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    (addr, calls, server)
}

async fn http(addr: SocketAddr, raw: String) -> (u16, Value, String) {
    let bytes = tokio::time::timeout(std::time::Duration::from_secs(15), async {
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        bytes
    })
    .await
    .expect("bounded HTTP test exchange");
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let status = text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
        .unwrap();
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
    let value = serde_json::from_str(&body).unwrap_or(Value::Null);
    (status, value, text)
}

fn post(path: &str, key: &str, body: &str, extra: &str) -> String {
    format!(
        "POST {path} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\nIdempotency-Key: {key}\r\nContent-Type: application/json\r\n{CONTEXT}{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn request_body() -> String {
    json!({
        "source": source(),
        "instruction": "Draft a shift record menu",
        "syntheticRowCount": 2
    })
    .to_string()
}

async fn draft_count(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM supplementary_menu_generation_drafts WHERE company_id=$1 AND menu_id=$2",
    )
    .bind(COMPANY)
    .bind(MENU)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn published_count(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM supplementary_menu_published WHERE company_id=$1 AND menu_id=$2",
    )
    .bind(COMPANY)
    .bind(MENU)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn latest_fields(pool: &DatabasePool) -> BTreeSet<String> {
    let text: String = sqlx::query_scalar(
        "SELECT definition_json::text FROM supplementary_menu_generation_drafts \
         WHERE company_id=$1 AND menu_id=$2 ORDER BY id DESC LIMIT 1",
    )
    .bind(COMPANY)
    .bind(MENU)
    .fetch_one(pool.raw())
    .await
    .unwrap();
    let value: Value = serde_json::from_str(&text).unwrap();
    field_names(&value)
}

#[tokio::test]
async fn production_backend_first_draft_role_and_money_gates() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        assert_eq!(published_count(&pool).await, 0);
        assert_eq!(draft_count(&pool).await, 0);

        let (synth_addr, calls, synth_server) = spawn_synth().await;
        seed(&pool, &format!("http://{synth_addr}/v1")).await;
        assert_eq!(published_count(&pool).await, 0);
        assert_eq!(draft_count(&pool).await, 0);

        let backend = Arc::new(MenuGenerationHttpBackendImpl::new(
            vec![(SLUG.to_owned(), pool.clone())],
            AiProviderEnv {
                production: false,
                deployment_base_url: None,
                deployment_model: None,
                deployment_api_key: None,
                simulation_enabled: false,
            },
            None,
            BTreeMap::from([((SLUG.to_owned(), COMPANY.to_owned()), approved())]),
        ));
        let router = supplementary_menu_generation_router(
            backend,
            vec![(HOST.to_owned(), SLUG.to_owned(), ORIGIN.to_owned())],
        )
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });

        let body = request_body();
        let (status, response, raw) =
            http(addr, post(PATH, "menu152-money-1", &body, MANAGERS_MONEY)).await;
        assert_eq!(status, 200, "{response}");
        assert_eq!(response["data"]["funding"], "local");
        assert_eq!(response["data"]["provider"], format!("127.0.0.1:{}", synth_addr.port()));
        assert_eq!(response["data"]["model"], MODEL);
        assert_eq!(response["data"]["inputTokens"], 11);
        assert_eq!(response["data"]["outputTokens"], 7);
        assert_eq!(
            field_names(&response["data"]["draft"]["definition"]),
            set(&["note", "amount"])
        );
        for forbidden in ["shift.audit", "auditors", "Audit Review", "\"audit\""] {
            assert!(!raw.contains(forbidden), "{forbidden} in {raw}");
        }
        {
            let calls = calls.lock().unwrap();
            assert_eq!(calls.len(), 1);
            assert!(calls[0].contains("shift.note"), "{}", calls[0]);
            assert!(calls[0].contains("shift.amount"), "{}", calls[0]);
            for forbidden in ["shift.audit", "auditors", "Audit Review"] {
                assert!(!calls[0].contains(forbidden), "{forbidden} in {}", calls[0]);
            }
        }
        assert_eq!(draft_count(&pool).await, 1);
        assert_eq!(latest_fields(&pool).await, set(&["note", "amount"]));
        assert_eq!(published_count(&pool).await, 0);

        let (status, response, raw) = http(
            addr,
            post(PATH, "menu152-nomoney-1", &body, MANAGERS_NO_MONEY),
        )
        .await;
        assert_eq!(status, 200, "{response}");
        assert_eq!(
            field_names(&response["data"]["draft"]["definition"]),
            set(&["note"])
        );
        for forbidden in [
            "shift.amount",
            "shift.audit",
            "auditors",
            "Audit Review",
            "\"amount\"",
        ] {
            assert!(!raw.contains(forbidden), "{forbidden} in {raw}");
        }
        {
            let calls = calls.lock().unwrap();
            assert_eq!(calls.len(), 2);
            assert!(calls[1].contains("shift.note"), "{}", calls[1]);
            for forbidden in ["shift.amount", "shift.audit", "auditors", "Audit Review"] {
                assert!(!calls[1].contains(forbidden), "{forbidden} in {}", calls[1]);
            }
        }
        assert_eq!(draft_count(&pool).await, 2);
        assert_eq!(latest_fields(&pool).await, set(&["note"]));
        assert_eq!(published_count(&pool).await, 0);

        let (status, response, _) = http(
            addr,
            post(PATH, "menu152-restricted-1", &body, VIEWERS_PUBLISH),
        )
        .await;
        assert_eq!(status, 403, "{response}");
        assert_eq!(
            response["error"]["code"],
            "MENU_GENERATION_NO_PERMITTED_FIELDS"
        );
        assert_eq!(calls.lock().unwrap().len(), 2);
        assert_eq!(draft_count(&pool).await, 2);
        assert_eq!(latest_fields(&pool).await, set(&["note"]));

        let (status, response, _) = http(
            addr,
            post(PATH, "menu152-nopublish-1", &body, MANAGERS_NO_PUBLISH),
        )
        .await;
        assert_eq!(status, 403, "{response}");
        assert_eq!(
            response["error"]["code"],
            "MENU_GENERATION_PUBLISH_PERMISSION_REQUIRED"
        );
        assert_eq!(calls.lock().unwrap().len(), 2);
        assert_eq!(draft_count(&pool).await, 2);
        assert_eq!(published_count(&pool).await, 0);
        assert_eq!(usage_count(&pool, "erpx").await, 0);

        seed_byok(&pool).await;
        let byok_calls = Arc::new(Mutex::new(Vec::<String>::new()));
        let byok_backend = Arc::new(
            MenuGenerationHttpBackendImpl::new(
                vec![(SLUG.to_owned(), pool.clone())],
                AiProviderEnv {
                    production: false,
                    deployment_base_url: None,
                    deployment_model: None,
                    deployment_api_key: None,
                    simulation_enabled: false,
                },
                None,
                BTreeMap::from([((SLUG.to_owned(), COMPANY.to_owned()), approved())]),
            )
            .with_transport(Arc::new(ByokTransport {
                calls: byok_calls.clone(),
            })),
        );
        let byok_router = supplementary_menu_generation_router(
            byok_backend,
            vec![(HOST.to_owned(), SLUG.to_owned(), ORIGIN.to_owned())],
        )
        .unwrap();
        let byok_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let byok_addr = byok_listener.local_addr().unwrap();
        let byok_server = tokio::spawn(async move {
            let _ = serve(byok_listener, byok_router).await;
        });
        assert_eq!(usage_count(&pool, "byok").await, 0);

        let (status, response, raw) = http(
            byok_addr,
            post(PATH, "menu241-byok-money-1", &body, MANAGERS_MONEY),
        )
        .await;
        assert_eq!(status, 200, "{response}");
        assert_eq!(response["data"]["funding"], "byok");
        assert_eq!(response["data"]["provider"], BYOK_HOST);
        assert_eq!(response["data"]["model"], BYOK_MODEL);
        assert_eq!(response["data"]["inputTokens"], 11);
        assert_eq!(response["data"]["outputTokens"], 7);
        assert_eq!(
            field_names(&response["data"]["draft"]["definition"]),
            set(&["note", "amount"])
        );
        for forbidden in ["shift.audit", "auditors", "Audit Review", "\"audit\""] {
            assert!(!raw.contains(forbidden), "{forbidden} in {raw}");
        }
        {
            let seen = byok_calls.lock().unwrap();
            assert_eq!(seen.len(), 1);
            assert!(seen[0].contains(BYOK_BASE), "{}", seen[0]);
            assert!(seen[0].contains("shift.note"), "{}", seen[0]);
            assert!(seen[0].contains("shift.amount"), "{}", seen[0]);
            for forbidden in ["shift.audit", "auditors", "Audit Review"] {
                assert!(!seen[0].contains(forbidden), "{forbidden} in {}", seen[0]);
            }
        }
        assert_eq!(draft_count(&pool).await, 3);
        assert_eq!(latest_fields(&pool).await, set(&["note", "amount"]));
        assert_eq!(published_count(&pool).await, 0);
        assert_eq!(usage_count(&pool, "byok").await, 1);
        assert_eq!(usage_count(&pool, "erpx").await, 0);

        let (status, response, raw) = http(
            byok_addr,
            post(PATH, "menu241-byok-nomoney-1", &body, MANAGERS_NO_MONEY),
        )
        .await;
        assert_eq!(status, 200, "{response}");
        assert_eq!(response["data"]["funding"], "byok");
        assert_eq!(
            field_names(&response["data"]["draft"]["definition"]),
            set(&["note"])
        );
        for forbidden in [
            "shift.amount",
            "shift.audit",
            "auditors",
            "Audit Review",
            "\"amount\"",
        ] {
            assert!(!raw.contains(forbidden), "{forbidden} in {raw}");
        }
        {
            let seen = byok_calls.lock().unwrap();
            assert_eq!(seen.len(), 2);
            assert!(seen[1].contains("shift.note"), "{}", seen[1]);
            for forbidden in ["shift.amount", "shift.audit", "auditors", "Audit Review"] {
                assert!(!seen[1].contains(forbidden), "{forbidden} in {}", seen[1]);
            }
        }
        assert_eq!(draft_count(&pool).await, 4);
        assert_eq!(latest_fields(&pool).await, set(&["note"]));
        assert_eq!(usage_count(&pool, "byok").await, 2);
        assert_eq!(usage_count(&pool, "erpx").await, 0);

        let (status, response, _) = http(
            byok_addr,
            post(PATH, "menu241-byok-restricted-1", &body, VIEWERS_PUBLISH),
        )
        .await;
        assert_eq!(status, 403, "{response}");
        assert_eq!(
            response["error"]["code"],
            "MENU_GENERATION_NO_PERMITTED_FIELDS"
        );
        assert_eq!(byok_calls.lock().unwrap().len(), 2);
        assert_eq!(draft_count(&pool).await, 4);
        assert_eq!(usage_count(&pool, "byok").await, 2);

        let (status, response, _) = http(
            byok_addr,
            post(PATH, "menu241-byok-nopublish-1", &body, MANAGERS_NO_PUBLISH),
        )
        .await;
        assert_eq!(status, 403, "{response}");
        assert_eq!(
            response["error"]["code"],
            "MENU_GENERATION_PUBLISH_PERMISSION_REQUIRED"
        );
        assert_eq!(byok_calls.lock().unwrap().len(), 2);
        assert_eq!(draft_count(&pool).await, 4);
        assert_eq!(usage_count(&pool, "byok").await, 2);
        assert_eq!(usage_count(&pool, "erpx").await, 0);

        let mut copied = source();
        copied["fields"][0]["default"] = json!("PRODUCTION-RECORD-918273");
        copied["fields"][1]["default"] = json!(918273);
        let copied_body = json!({
            "source": copied,
            "instruction": "Use PRODUCTION-RECORD-918273 as the note text and pin 918273 as the hours value.",
            "syntheticRowCount": 2
        })
        .to_string();
        let (status, response, _) = http(
            byok_addr,
            post(PATH, "menu241-byok-copied-1", &copied_body, MANAGERS_MONEY),
        )
        .await;
        assert_eq!(status, 422, "{response}");
        assert_eq!(response["error"]["code"], "MENU_GENERATION_REQUEST_INVALID");
        assert_eq!(byok_calls.lock().unwrap().len(), 2);
        assert_eq!(draft_count(&pool).await, 4);
        assert_eq!(usage_count(&pool, "byok").await, 2);

        let pin_body = json!({
            "source": source(),
            "instruction": "Pin the Amount field in the draft.",
            "syntheticRowCount": 2
        })
        .to_string();
        let (status, response, _) = http(
            byok_addr,
            post(PATH, "menu241-byok-unprojected-pin-1", &pin_body, MANAGERS_NO_MONEY),
        )
        .await;
        assert_eq!(status, 422, "{response}");
        assert_eq!(response["error"]["code"], "MENU_GENERATION_REQUEST_INVALID");
        assert_eq!(byok_calls.lock().unwrap().len(), 2);
        assert_eq!(draft_count(&pool).await, 4);
        assert_eq!(usage_count(&pool, "byok").await, 2);

        let outbound_body = json!({
            "source": source(),
            "instruction": "Pin shift.audit in the draft.",
            "syntheticRowCount": 2
        })
        .to_string();
        let (status, response, _) = http(
            byok_addr,
            post(PATH, "menu241-byok-audit-pin-1", &outbound_body, MANAGERS_MONEY),
        )
        .await;
        assert_eq!(status, 422, "{response}");
        assert_eq!(response["error"]["code"], "MENU_GENERATION_REQUEST_INVALID");
        assert_eq!(byok_calls.lock().unwrap().len(), 2);
        assert_eq!(draft_count(&pool).await, 4);
        assert_eq!(latest_fields(&pool).await, set(&["note"]));
        assert_eq!(usage_count(&pool, "byok").await, 2);
        assert_eq!(usage_count(&pool, "erpx").await, 0);
        assert_eq!(published_count(&pool).await, 0);

        sqlx::query(
            "UPDATE ai_connection_revisions SET base_url='http://127.0.0.1:9/v1' \
             WHERE connection_id=$1",
        )
        .bind(CONN_BYOK)
        .execute(pool.raw())
        .await
        .unwrap();
        let (status, response, _) = http(
            byok_addr,
            post(PATH, "menu241-byok-loopback-1", &body, MANAGERS_MONEY),
        )
        .await;
        assert_eq!(status, 403, "{response}");
        assert_eq!(response["error"]["code"], "MENU_GENERATION_ENDPOINT_MISMATCH");
        assert_eq!(byok_calls.lock().unwrap().len(), 2);
        assert_eq!(draft_count(&pool).await, 4);
        assert_eq!(usage_count(&pool, "byok").await, 2);
        assert_eq!(usage_count(&pool, "erpx").await, 0);

        byok_server.abort();
        server.abort();
        synth_server.abort();
    })
    .await;
}
