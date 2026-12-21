use erpx_agent_server::public::menu_generation_http::{
    MenuGenerationContext, MenuGenerationHttpBackend, MenuGenerationHttpFuture,
    MenuGenerationHttpRequest, generate_http,
};
use erpx_agent_server::public::quota::FundingSource;
use erpx_agent_server::public::supplementary_menu::{
    FieldAccess, MenuDefinition, MenuDefinitionState, MenuDraftRecord, MenuGenerationFunding,
    MenuGenerationPorts, MenuGenerationRecord, MenuProviderSnapshot, MenuPublishGate,
    MenuResolvedEndpoint, SupplementaryMenuPorts, parse_menu_definition,
};
use erpx_agent_server::public::transport::{AiEndpoint, AiGatewayScope, AiMessage, GeneratedJson};
use erpx_platform_composition::agent_menu_generation::supplementary_menu_generation_router;
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, serve};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const MENU: &str = "menu-shift-record";
const COMPANY: &str = "company";
const HOLDING: &str = "holding-1";
const SLUG: &str = "acme";
const HOST: &str = "acme.example.test";
const ORIGIN: &str = "https://acme.example.test";
const PATH: &str = "/api/v1/holdings/acme/agent/supplementary-menus/generate";
const MANAGERS_MONEY: &str = "x-erpx-context-user: editor-1\r\nx-erpx-context-company: company\r\nx-erpx-context-permissions: agent.menu.publish,agent.menu.money.read\r\nx-erpx-context-roles: managers\r\n";
const MANAGERS_NO_MONEY: &str = "x-erpx-context-user: editor-1\r\nx-erpx-context-company: company\r\nx-erpx-context-permissions: agent.menu.publish\r\nx-erpx-context-roles: managers\r\n";
const PLAIN: &str = "x-erpx-context-user: editor-1\r\nx-erpx-context-company: company\r\nx-erpx-context-permissions: agent.menu.publish\r\n";

fn approved() -> BTreeSet<String> {
    [
        "shift.note".to_owned(),
        "shift.hours".to_owned(),
        "shift.amount".to_owned(),
        "shift.reviewed".to_owned(),
        "shift.starts_on".to_owned(),
    ]
    .into_iter()
    .collect()
}

fn field(name: &str) -> Value {
    match name {
        "amount" => json!({"name": "amount", "label": "Amount", "kind": "money", "required": false,
                           "readAudience": ["managers"], "extensionField": "shift.amount"}),
        "reviewed" => json!({"name": "reviewed", "label": "Reviewed", "kind": "boolean", "required": false,
                             "readAudience": ["managers"], "extensionField": "shift.reviewed"}),
        "hours" => json!({"name": "hours", "label": "Hours", "kind": "number", "required": false,
                          "extensionField": "shift.hours"}),
        "starts_on" => json!({"name": "starts_on", "label": "Starts on", "kind": "date", "required": false,
                              "extensionField": "shift.starts_on"}),
        _ => json!({"name": "note", "label": "Note", "kind": "text", "required": true,
                    "extensionField": "shift.note"}),
    }
}

fn fields(names: &[&str]) -> Value {
    Value::Array(names.iter().map(|name| field(name)).collect())
}

const ALL: [&str; 5] = ["note", "hours", "amount", "reviewed", "starts_on"];

fn source_value() -> Value {
    json!({
        "id": MENU,
        "companyId": COMPANY,
        "title": "Shift record",
        "version": 1,
        "state": "published",
        "storage": {"collection": "ext_shift_records"},
        "fields": fields(&ALL)
    })
}

fn draft_value(names: &[&str]) -> Value {
    json!({
        "id": MENU,
        "companyId": COMPANY,
        "title": "Shift record notes",
        "version": 2,
        "state": "draft",
        "storage": {"collection": "ext_shift_records"},
        "fields": fields(names)
    })
}

fn published() -> MenuDefinition {
    parse_menu_definition(&source_value(), &approved()).unwrap()
}

fn names(value: &Value) -> BTreeSet<String> {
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

struct Store {
    published: Option<MenuDefinition>,
    draft: Option<MenuDraftRecord>,
    published_saves: usize,
    pending_saves: usize,
}

impl SupplementaryMenuPorts for Store {
    type Error = BusinessError;

    async fn published(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> Result<Option<MenuDefinition>, BusinessError> {
        Ok(self.published.clone().filter(|value| {
            value.id == menu_id && value.company_id == company_id
        }))
    }

    async fn pending_review(
        &mut self,
        _menu_id: &str,
        _company_id: &str,
    ) -> Result<Option<(MenuDefinition, MenuPublishGate)>, BusinessError> {
        Ok(None)
    }

    async fn save_pending_review(
        &mut self,
        _draft: &MenuDefinition,
        _gate: &MenuPublishGate,
    ) -> Result<(), BusinessError> {
        self.pending_saves += 1;
        Ok(())
    }

    async fn save_published(
        &mut self,
        _definition: &MenuDefinition,
        _gate: &MenuPublishGate,
    ) -> Result<(), BusinessError> {
        self.published_saves += 1;
        Ok(())
    }

    async fn save_draft(&mut self, draft: &MenuDraftRecord) -> Result<(), BusinessError> {
        self.draft = Some(draft.clone());
        Ok(())
    }

    async fn load_draft(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> Result<Option<MenuDraftRecord>, BusinessError> {
        Ok(self.draft.clone().filter(|value| {
            value.definition.id == menu_id && value.definition.company_id == company_id
        }))
    }
}

#[derive(Default)]
struct Seen {
    resolves: usize,
    calls: usize,
    scopes: Vec<AiGatewayScope>,
    messages: Vec<Vec<AiMessage>>,
}

struct Gen {
    resolved: MenuResolvedEndpoint,
    result: Result<Value, BusinessError>,
    seen: Arc<Mutex<Seen>>,
}

impl MenuGenerationPorts for Gen {
    async fn resolve(&mut self) -> Result<MenuResolvedEndpoint, BusinessError> {
        self.seen.lock().unwrap().resolves += 1;
        Ok(self.resolved.clone())
    }

    async fn snapshot_holds(
        &mut self,
        _snapshot: &MenuProviderSnapshot,
    ) -> Result<bool, BusinessError> {
        Ok(true)
    }

    async fn generate(
        &mut self,
        endpoint: &AiEndpoint,
        messages: &[AiMessage],
    ) -> Result<GeneratedJson, BusinessError> {
        {
            let mut seen = self.seen.lock().unwrap();
            seen.calls += 1;
            if let Some(scope) = &endpoint.gateway {
                seen.scopes.push(scope.clone());
            }
            seen.messages.push(messages.to_vec());
        }
        match &self.result {
            Ok(result) => Ok(GeneratedJson {
                result: result.clone(),
                input_tokens: 11,
                output_tokens: 7,
            }),
            Err(error) => Err(error.clone()),
        }
    }
}

fn resolved_byok() -> MenuResolvedEndpoint {
    MenuResolvedEndpoint {
        snapshot: MenuProviderSnapshot {
            snapshot_id: "conn:conn-byok:r3:s2".to_owned(),
            company_id: COMPANY.to_owned(),
            funding: MenuGenerationFunding::Byok,
            provider: "api.example.com".to_owned(),
            model: "byok-model".to_owned(),
            connection_id: Some("conn-byok".to_owned()),
            revision: 3,
            settings_version: 2,
            deployment_digest: None,
        },
        endpoint: AiEndpoint::new("https://api.example.com/v1", "byok-model"),
    }
}

fn resolved_local() -> MenuResolvedEndpoint {
    MenuResolvedEndpoint {
        snapshot: MenuProviderSnapshot {
            snapshot_id: "conn:conn-local:r1:s1".to_owned(),
            company_id: COMPANY.to_owned(),
            funding: MenuGenerationFunding::Local,
            provider: "127.0.0.1".to_owned(),
            model: "local-model".to_owned(),
            connection_id: Some("conn-local".to_owned()),
            revision: 1,
            settings_version: 1,
            deployment_digest: None,
        },
        endpoint: AiEndpoint::new("http://127.0.0.1:11434/v1", "local-model"),
    }
}

fn resolved_erpx() -> MenuResolvedEndpoint {
    MenuResolvedEndpoint {
        snapshot: MenuProviderSnapshot {
            snapshot_id: "deployment:abc123".to_owned(),
            company_id: COMPANY.to_owned(),
            funding: MenuGenerationFunding::Erpx,
            provider: "api.example.com".to_owned(),
            model: "deployment-model".to_owned(),
            connection_id: None,
            revision: 0,
            settings_version: 2,
            deployment_digest: Some("abc123".to_owned()),
        },
        endpoint: AiEndpoint::new("https://api.example.com/v1", "deployment-model"),
    }
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "MENU_GENERATION_REQUEST_INVALID",
        "Use one bounded supplementary menu generation request.",
    )
}

fn single(headers: &HeaderMap, name: &'static str) -> Result<Option<String>, BusinessError> {
    let mut values = headers.get_all(HeaderName::from_static(name)).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    match first {
        Some(value) => Ok(Some(value.to_str().map_err(|_| invalid())?.to_owned())),
        None => Ok(None),
    }
}

fn permissions(headers: &HeaderMap) -> Result<BTreeSet<String>, BusinessError> {
    Ok(single(headers, "x-erpx-context-permissions")?
        .map(|value| {
            value
                .split(',')
                .map(str::trim)
                .filter(|permission| !permission.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default())
}

fn parse_roles(headers: &HeaderMap) -> Result<BTreeSet<String>, BusinessError> {
    let mut roles = BTreeSet::new();
    if let Some(value) = single(headers, "x-erpx-context-roles")? {
        for role in value.split(',') {
            let role = role.trim();
            if role.is_empty()
                || role.len() > 64
                || role.chars().any(|c| c.is_control() || c.is_whitespace())
                || !roles.insert(role.to_owned())
                || roles.len() > 64
            {
                return Err(invalid());
            }
        }
    }
    Ok(roles)
}

fn field_access(
    source: &Value,
    approved: &BTreeSet<String>,
    company_id: &str,
    roles: &BTreeSet<String>,
) -> BTreeMap<String, FieldAccess> {
    let Ok(definition) = parse_menu_definition(source, approved) else {
        return BTreeMap::new();
    };
    if definition.company_id != company_id {
        return BTreeMap::new();
    }
    definition
        .fields
        .iter()
        .filter(|field| field.read_permitted(roles))
        .map(|field| {
            (
                field.name.clone(),
                FieldAccess {
                    locked: false,
                    readable: true,
                },
            )
        })
        .collect()
}

#[derive(Clone)]
struct Ctx {
    fields: BTreeSet<String>,
    money_read: bool,
    publish: bool,
    approved: usize,
}

struct Backend {
    approved: BTreeMap<(String, String), BTreeSet<String>>,
    dbl: Arc<tokio::sync::Mutex<Gen>>,
    store: Arc<tokio::sync::Mutex<Store>>,
    contexts: Arc<Mutex<Vec<Ctx>>>,
}

impl MenuGenerationHttpBackend for Backend {
    fn generate<'a>(
        &'a self,
        request: MenuGenerationHttpRequest<'a>,
    ) -> MenuGenerationHttpFuture<'a, MenuGenerationRecord> {
        Box::pin(async move {
            let company_id =
                single(request.headers, "x-erpx-context-company")?.unwrap_or_default();
            let permissions = permissions(request.headers)?;
            let roles = parse_roles(request.headers)?;
            let approved = self
                .approved
                .get(&(request.holding_slug.to_owned(), company_id.clone()))
                .cloned()
                .unwrap_or_default();
            let access = field_access(&request.input.source, &approved, &company_id, &roles);
            let money_read = permissions.contains("agent.menu.money.read");
            let publish = permissions.contains("agent.menu.publish");
            self.contexts.lock().unwrap().push(Ctx {
                fields: access.keys().cloned().collect(),
                money_read,
                publish,
                approved: approved.len(),
            });
            let context = MenuGenerationContext {
                actor_id: single(request.headers, "x-erpx-context-user")?,
                company_id,
                holding_id: HOLDING.to_owned(),
                request_id: request.key.to_owned(),
                branch_id: None,
                has_publish_permission: publish,
                field_access: access,
                money_read,
                approved_extension_fields: approved,
            };
            let mut dbl = self.dbl.lock().await;
            let mut store = self.store.lock().await;
            generate_http(&mut *dbl, &mut *store, &context, &request.input).await
        })
    }
}

struct Mounted {
    addr: SocketAddr,
    dbl: Arc<tokio::sync::Mutex<Gen>>,
    store: Arc<tokio::sync::Mutex<Store>>,
    contexts: Arc<Mutex<Vec<Ctx>>>,
    server: tokio::task::JoinHandle<()>,
}

async fn mount() -> Mounted {
    let dbl = Arc::new(tokio::sync::Mutex::new(Gen {
        resolved: resolved_byok(),
        result: Ok(draft_value(&ALL)),
        seen: Arc::new(Mutex::new(Seen::default())),
    }));
    let store = Arc::new(tokio::sync::Mutex::new(Store {
        published: Some(published()),
        draft: None,
        published_saves: 0,
        pending_saves: 0,
    }));
    let contexts = Arc::new(Mutex::new(Vec::new()));
    let backend: Arc<dyn MenuGenerationHttpBackend> = Arc::new(Backend {
        approved: BTreeMap::from([((SLUG.to_owned(), COMPANY.to_owned()), approved())]),
        dbl: dbl.clone(),
        store: store.clone(),
        contexts: contexts.clone(),
    });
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
    Mounted {
        addr,
        dbl,
        store,
        contexts,
        server,
    }
}

async fn http(addr: SocketAddr, raw: String) -> (u16, Value) {
    let bytes = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        bytes
    })
    .await
    .expect("bounded HTTP test exchange");
    let text = String::from_utf8_lossy(&bytes);
    let status = text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
        .unwrap();
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
    (status, serde_json::from_str(body).unwrap_or(Value::Null))
}

fn post(path: &str, key: &str, body: &str, extra: &str) -> String {
    format!(
        "POST {path} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\nIdempotency-Key: {key}\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn body(source: Value) -> String {
    json!({
        "source": source,
        "instruction": "Draft a shift record menu",
        "syntheticRowCount": 2
    })
    .to_string()
}

async fn generate_leg(m: &Mounted, key: &str, extra: &str, source: Value) -> (u16, Value) {
    http(m.addr, post(PATH, key, &body(source), extra)).await
}

async fn set_gen(m: &Mounted, resolved: MenuResolvedEndpoint, result: Value) {
    let mut dbl = m.dbl.lock().await;
    dbl.resolved = resolved;
    dbl.result = Ok(result);
}

#[tokio::test]
async fn mounted_generation_three_funding_legs_and_role_derivation() {
    let m = mount().await;
    let seed = published();
    let cases: [(&str, &str, &str, &str, Option<&str>, FundingSource, fn() -> MenuResolvedEndpoint, &str); 3] = [
        ("byok", "api.example.com", "byok-model", "conn:conn-byok:r3:s2", Some("conn-byok"), FundingSource::Byok, resolved_byok, "menu-mounted-byok-1"),
        ("local", "127.0.0.1", "local-model", "conn:conn-local:r1:s1", Some("conn-local"), FundingSource::Local, resolved_local, "menu-mounted-local-1"),
        ("erpx", "api.example.com", "deployment-model", "deployment:abc123", None, FundingSource::Erpx, resolved_erpx, "menu-mounted-erpx-1"),
    ];
    for (index, (funding, provider, model, snapshot_id, connection_id, scope_funding, resolved, key)) in cases.iter().enumerate() {
        set_gen(&m, resolved(), draft_value(&ALL)).await;
        let (status, response) = generate_leg(&m, key, MANAGERS_MONEY, source_value()).await;
        assert_eq!(status, 200, "{funding}: {response}");
        assert_eq!(response["data"]["funding"], *funding);
        assert_eq!(response["data"]["provider"], *provider);
        assert_eq!(response["data"]["model"], *model);
        assert_eq!(response["data"]["inputTokens"], 11);
        assert_eq!(response["data"]["outputTokens"], 7);
        let draft = &response["data"]["draft"];
        assert_eq!(draft["definition"]["version"], 2);
        assert_eq!(draft["definition"]["state"], "draft");
        assert_eq!(draft["definition"]["title"], "Shift record notes");
        assert_eq!(names(&draft["definition"]), set(&ALL));
        assert_eq!(draft["provenance"]["snapshotId"], *snapshot_id);
        assert_eq!(draft["provenance"]["funding"], *funding);
        assert_eq!(draft["provenance"]["provider"], *provider);
        assert_eq!(draft["provenance"]["model"], *model);
        assert_eq!(draft["provenance"]["feature"], "menu-generation");
        assert_eq!(draft["provenance"]["sourceVersion"], 1);
        {
            let store = m.store.lock().await;
            assert_eq!(store.published.as_ref(), Some(&seed), "{funding}");
            assert_eq!(store.published_saves, 0);
            assert_eq!(store.pending_saves, 0);
            assert_eq!(serde_json::to_value(store.draft.as_ref().unwrap()).unwrap(), *draft);
        }
        {
            let dbl = m.dbl.lock().await;
            let seen = dbl.seen.lock().unwrap();
            assert_eq!(seen.resolves, index + 1);
            assert_eq!(seen.calls, index + 1);
            assert_eq!(seen.scopes.len(), index + 1);
            let scope = seen.scopes.last().unwrap();
            assert_eq!(scope.holding_id, HOLDING);
            assert_eq!(scope.company_id, COMPANY);
            assert_eq!(scope.branch_id, None);
            assert_eq!(scope.connection_id.as_deref(), *connection_id);
            assert_eq!(scope.funding_source, *scope_funding);
            assert_eq!(scope.feature, "menu-generation");
            assert_eq!(scope.request_id, *key);
            let payload = format!("{:?}", seen.messages.last().unwrap());
            assert!(payload.contains("shift.amount"), "{funding}: {payload}");
            assert!(payload.contains("shift.reviewed"), "{funding}: {payload}");
            assert!(payload.contains("shift.starts_on"), "{funding}: {payload}");
        }
        {
            let contexts = m.contexts.lock().unwrap();
            let ctx = contexts.last().unwrap();
            assert_eq!(ctx.fields, set(&ALL));
            assert!(ctx.money_read);
            assert!(ctx.publish);
            assert_eq!(ctx.approved, 5);
        }
    }

    set_gen(&m, resolved_byok(), draft_value(&["note", "hours", "reviewed", "starts_on"])).await;
    let (status, response) = generate_leg(&m, "menu-mounted-nomoney-1", MANAGERS_NO_MONEY, source_value()).await;
    assert_eq!(status, 200, "nomoney: {response}");
    assert_eq!(response["data"]["funding"], "byok");
    assert_eq!(names(&response["data"]["draft"]["definition"]), set(&["note", "hours", "reviewed", "starts_on"]));
    {
        let contexts = m.contexts.lock().unwrap();
        let ctx = contexts.last().unwrap();
        assert_eq!(ctx.fields, set(&ALL));
        assert!(!ctx.money_read);
        assert!(ctx.publish);
    }
    {
        let dbl = m.dbl.lock().await;
        let seen = dbl.seen.lock().unwrap();
        let payload = format!("{:?}", seen.messages.last().unwrap());
        assert!(payload.contains("shift.reviewed"), "nomoney: {payload}");
        assert!(!payload.contains("shift.amount"), "nomoney: {payload}");
    }

    set_gen(&m, resolved_byok(), draft_value(&["note", "hours", "starts_on"])).await;
    let (status, response) = generate_leg(&m, "menu-mounted-norole-1", PLAIN, source_value()).await;
    assert_eq!(status, 200, "norole: {response}");
    assert_eq!(response["data"]["funding"], "byok");
    assert_eq!(names(&response["data"]["draft"]["definition"]), set(&["note", "hours", "starts_on"]));
    {
        let contexts = m.contexts.lock().unwrap();
        let ctx = contexts.last().unwrap();
        assert_eq!(ctx.fields, set(&["note", "hours", "starts_on"]));
        assert!(!ctx.money_read);
        assert!(ctx.publish);
        assert_eq!(ctx.approved, 5);
    }
    {
        let dbl = m.dbl.lock().await;
        let seen = dbl.seen.lock().unwrap();
        assert_eq!(seen.calls, 5);
        assert_eq!(seen.scopes.len(), 5);
        let payload = format!("{:?}", seen.messages.last().unwrap());
        assert!(payload.contains("shift.note"), "norole: {payload}");
        assert!(!payload.contains("shift.amount"), "norole: {payload}");
        assert!(!payload.contains("shift.reviewed"), "norole: {payload}");
    }
    {
        let store = m.store.lock().await;
        assert_eq!(store.published.as_ref(), Some(&seed));
        assert_eq!(store.published_saves, 0);
        assert_eq!(store.pending_saves, 0);
        assert_eq!(store.draft.as_ref().unwrap().definition.state, MenuDefinitionState::Draft);
    }
    m.server.abort();
}

#[tokio::test]
async fn mounted_generation_negative_sources_rejected_before_generation() {
    let m = mount().await;
    let seed = published();

    let mut unapproved = source_value();
    unapproved["fields"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name": "extra", "label": "Extra", "kind": "text", "required": false,
                     "extensionField": "shift.extra"}));
    let (status, response) =
        generate_leg(&m, "menu-mounted-unapproved-1", MANAGERS_MONEY, unapproved).await;
    assert_eq!(status, 422, "unapproved: {response}");
    assert_eq!(response["error"]["code"], "MENU_DEFINITION_UNAPPROVED_FIELD");

    let mut core = source_value();
    core["fields"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name": "core_note", "label": "Core note", "kind": "text", "required": false,
                     "extensionField": "core.shift.note"}));
    let (status, response) = generate_leg(&m, "menu-mounted-core-1", MANAGERS_MONEY, core).await;
    assert_eq!(status, 422, "core: {response}");
    assert_eq!(response["error"]["code"], "MENU_DEFINITION_CORE_BINDING");

    let mut executable = source_value();
    executable["fields"][0]["script"] = json!("alert(1)");
    let (status, response) =
        generate_leg(&m, "menu-mounted-executable-1", MANAGERS_MONEY, executable).await;
    assert_eq!(status, 422, "executable: {response}");
    assert_eq!(response["error"]["code"], "MENU_DEFINITION_INVALID");

    {
        let dbl = m.dbl.lock().await;
        let seen = dbl.seen.lock().unwrap();
        assert_eq!(seen.resolves, 0);
        assert_eq!(seen.calls, 0);
        assert_eq!(seen.scopes.len(), 0);
    }
    {
        let store = m.store.lock().await;
        assert_eq!(store.published.as_ref(), Some(&seed));
        assert!(store.draft.is_none());
        assert_eq!(store.published_saves, 0);
        assert_eq!(store.pending_saves, 0);
    }
    m.server.abort();
}

async fn generate_text(
    m: &Mounted,
    key: &str,
    extra: &str,
    source: Value,
    instruction: &str,
) -> (u16, Value) {
    let payload = json!({
        "source": source,
        "instruction": instruction,
        "syntheticRowCount": 2
    })
    .to_string();
    http(m.addr, post(PATH, key, &payload, extra)).await
}

#[tokio::test]
async fn mounted_generation_outbound_reject_defaults_and_short_field_pin_without_provider() {
    let m = mount().await;
    let seed = published();

    let mut nested = source_value();
    nested["fields"][0]["default"] =
        json!({"nested": {"deep": "PRODUCTION-SECRET-918273"}});
    let (status, response) = generate_text(
        &m,
        "menu-mounted-nested-default-1",
        MANAGERS_MONEY,
        nested,
        "Draft a shift record menu",
    )
    .await;
    assert_eq!(status, 422, "nested: {response}");
    assert_eq!(response["error"]["code"], "MENU_DEFINITION_INVALID");
    {
        let dbl = m.dbl.lock().await;
        let seen = dbl.seen.lock().unwrap();
        assert_eq!(seen.resolves, 0);
        assert_eq!(seen.calls, 0);
    }

    let mut copied = source_value();
    copied["fields"][0]["default"] = json!("PRODUCTION-SECRET-918273");
    copied["fields"][1]["default"] = json!(918273);
    let (status, response) = generate_text(
        &m,
        "menu-mounted-copied-default-1",
        MANAGERS_MONEY,
        copied,
        "Use PRODUCTION-SECRET-918273 as the note text and pin 918273 as the hours value.",
    )
    .await;
    assert_eq!(status, 403, "copied: {response}");
    assert_eq!(response["error"]["code"], "MENU_GENERATION_OUTBOUND_REJECTED");
    {
        let dbl = m.dbl.lock().await;
        let seen = dbl.seen.lock().unwrap();
        assert_eq!(seen.resolves, 1);
        assert_eq!(seen.calls, 0);
        assert!(seen.messages.is_empty());
    }

    let (status, response) = generate_text(
        &m,
        "menu-mounted-short-pin-1",
        PLAIN,
        source_value(),
        "Pin the Amount field in the draft.",
    )
    .await;
    assert_eq!(status, 403, "short label pin: {response}");
    assert_eq!(response["error"]["code"], "MENU_GENERATION_OUTBOUND_REJECTED");

    let (status, response) = generate_text(
        &m,
        "menu-mounted-short-pin-2",
        PLAIN,
        source_value(),
        "Pin shift.amount in the draft.",
    )
    .await;
    assert_eq!(status, 403, "extension pin: {response}");
    assert_eq!(response["error"]["code"], "MENU_GENERATION_OUTBOUND_REJECTED");
    {
        let dbl = m.dbl.lock().await;
        let seen = dbl.seen.lock().unwrap();
        assert_eq!(seen.resolves, 3);
        assert_eq!(seen.calls, 0);
        assert_eq!(seen.scopes.len(), 0);
        assert!(seen.messages.is_empty());
    }
    {
        let store = m.store.lock().await;
        assert_eq!(store.published.as_ref(), Some(&seed));
        assert!(store.draft.is_none());
        assert_eq!(store.published_saves, 0);
        assert_eq!(store.pending_saves, 0);
    }
    m.server.abort();
}
