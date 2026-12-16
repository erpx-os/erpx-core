use erpx_manufacturing_server::public::production_subtrees::{
    CountAction, InitialStockBackend, InitialStockFuture, InitialStockHttpRequest,
    InitialStockHttpResponse, InitialStockTarget, MasterKind, PostingSubtreeBackend,
    PostingSubtreeFuture, PostingSubtreeHttpRequest, PostingSubtreeHttpResponse,
    PostingSubtreeTarget, Selection, flow_query_invalid, initial_missing, initial_stock_router,
    parse_selection, posting_missing, posting_setup_subtree_router, profile_input, profile_invalid,
    selection_invalid,
};
use erpx_platform_runtime_server::public::http_support::serve;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Forward,
    Unavailable,
    Conflict,
}

impl Default for Mode {
    fn default() -> Self {
        Self::Forward
    }
}

struct InitialProbe {
    mode: Mode,
    calls: Mutex<Vec<String>>,
}

impl InitialProbe {
    fn new(mode: Mode) -> Self {
        Self {
            mode,
            calls: Mutex::new(Vec::new()),
        }
    }

    fn note(&self, call: String) {
        self.calls.lock().unwrap().push(call);
    }

    fn optional(&self, data: Value) -> Result<Option<Value>, BusinessError> {
        match self.mode {
            Mode::Forward => Ok(Some(data)),
            Mode::Unavailable => Ok(None),
            Mode::Conflict => Err(BusinessError::new(
                FailureKind::Conflict,
                "CONFLICT",
                "Changed. Reload and retry.",
            )),
        }
    }
}

impl InitialStockBackend for InitialProbe {
    fn workspace<'a>(
        &'a self,
        _: InitialStockHttpRequest<'a>,
        selection: &'a Selection,
    ) -> InitialStockFuture<'a, Value> {
        self.note(format!(
            "workspace:{}/{}/{}",
            selection.warehouse_id.as_deref().unwrap_or("-"),
            selection.product_id.as_deref().unwrap_or("-"),
            selection.count_date.as_deref().unwrap_or("-")
        ));
        let warehouse = selection.warehouse_id.clone();
        let product = selection.product_id.clone();
        let date = selection.count_date.clone();
        Box::pin(async move {
            Ok(json!({"warehouseId": warehouse, "productId": product, "countDate": date}))
        })
    }

    fn record<'a>(
        &'a self,
        _: InitialStockHttpRequest<'a>,
        count_id: &'a str,
    ) -> InitialStockFuture<'a, Value> {
        self.note(format!("record:{count_id}"));
        let count_id = count_id.to_owned();
        Box::pin(async move { Ok(json!({"id": count_id, "status": "draft"})) })
    }

    fn flow<'a>(
        &'a self,
        _: InitialStockHttpRequest<'a>,
        count_id: &'a str,
    ) -> InitialStockFuture<'a, Value> {
        self.note(format!("flow:{count_id}"));
        let count_id = count_id.to_owned();
        Box::pin(async move { Ok(json!({"recordId": count_id, "version": 0})) })
    }

    fn create_master<'a>(
        &'a self,
        _: InitialStockHttpRequest<'a>,
        kind: MasterKind,
        input: Value,
        key: &'a str,
    ) -> InitialStockFuture<'a, Value> {
        self.note(format!("master:{}:{key}", kind.as_str()));
        Box::pin(async move { Ok(json!({"kind": kind.as_str(), "echo": input, "key": key})) })
    }

    fn create_count<'a>(
        &'a self,
        _: InitialStockHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> InitialStockFuture<'a, Option<Value>> {
        self.note(format!("create:{key}"));
        let data = json!({"id": "count-1", "status": "draft", "echo": input, "key": key});
        Box::pin(async move { self.optional(data) })
    }

    fn assign_flow<'a>(
        &'a self,
        _: InitialStockHttpRequest<'a>,
        count_id: &'a str,
        input: Value,
        key: &'a str,
    ) -> InitialStockFuture<'a, Value> {
        self.note(format!("assign:{count_id}:{key}"));
        Box::pin(async move { Ok(json!({"id": count_id, "echo": input, "key": key})) })
    }

    fn count_action<'a>(
        &'a self,
        _: InitialStockHttpRequest<'a>,
        count_id: &'a str,
        action: CountAction,
        input: Value,
    ) -> InitialStockFuture<'a, Option<Value>> {
        self.note(format!("action:{}:{}", count_id, action.as_str()));
        let data = json!({"id": count_id, "action": action.as_str(), "echo": input});
        Box::pin(async move { self.optional(data) })
    }
}

struct PostingProbe {
    mode: Mode,
    available: bool,
    calls: Mutex<Vec<String>>,
}

impl PostingProbe {
    fn new(mode: Mode, available: bool) -> Self {
        Self {
            mode,
            available,
            calls: Mutex::new(Vec::new()),
        }
    }

    fn note(&self, call: String) {
        self.calls.lock().unwrap().push(call);
    }

    fn optional(&self, data: Value) -> Result<Option<Value>, BusinessError> {
        match self.mode {
            Mode::Forward => Ok(Some(data)),
            Mode::Unavailable => Ok(None),
            Mode::Conflict => Err(BusinessError::new(
                FailureKind::Conflict,
                "CONFLICT",
                "Changed. Reload and retry.",
            )),
        }
    }

    fn write<'a>(
        &self,
        name: &'static str,
        input: Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Value> {
        self.note(format!("{name}:{key}"));
        let mode = self.mode;
        Box::pin(async move {
            if mode == Mode::Conflict {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "CONFLICT",
                    "Changed. Reload and retry.",
                ));
            }
            Ok(json!({"name": name, "echo": input, "key": key}))
        })
    }
}

impl PostingSubtreeBackend for PostingProbe {
    fn profiles<'a>(&'a self, _: PostingSubtreeHttpRequest<'a>) -> PostingSubtreeFuture<'a, Value> {
        self.note("profiles".into());
        Box::pin(async { Ok(json!({"profiles": []})) })
    }

    fn existing<'a>(&'a self, _: PostingSubtreeHttpRequest<'a>) -> PostingSubtreeFuture<'a, Value> {
        self.note("existing".into());
        Box::pin(async { Ok(json!({"configured": false})) })
    }

    fn create_chart<'a>(
        &'a self,
        _: PostingSubtreeHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Value> {
        self.write("chart", input, key)
    }

    fn create_account<'a>(
        &'a self,
        _: PostingSubtreeHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Value> {
        self.write("account", input, key)
    }

    fn create_period<'a>(
        &'a self,
        _: PostingSubtreeHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Value> {
        self.write("period", input, key)
    }

    fn confirm_rate<'a>(
        &'a self,
        _: PostingSubtreeHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Value> {
        self.write("rate", input, key)
    }

    fn confirm_existing<'a>(
        &'a self,
        _: PostingSubtreeHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Value> {
        self.write("existing-confirm", input, key)
    }

    fn accounting_available(&self) -> bool {
        self.available
    }

    fn accounting_profile<'a>(
        &'a self,
        _: PostingSubtreeHttpRequest<'a>,
        review_id: Option<&'a str>,
        input: &'a Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Option<Value>> {
        self.note(format!("profile:{}:{key}", review_id.unwrap_or("-")));
        let review_id = review_id.map(ToOwned::to_owned);
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(
            async move { self.optional(json!({"review": review_id, "input": input, "key": key})) },
        )
    }
}

const HOST: &str = "acme.example.test";
const ORIGIN: &str = "https://acme.example.test";
const EVIL: &str = "https://evil.example.test";
const INITIAL: &str = "/api/v1/holdings/acme/production/initial-physical-stock";
const POSTING: &str = "/api/v1/holdings/acme/production/posting-setup";

fn initial_target() -> InitialStockTarget {
    InitialStockTarget {
        host: HOST.into(),
        holding_slug: "acme".into(),
        origin: ORIGIN.into(),
        backend: Arc::new(InitialProbe::new(Mode::Forward)),
    }
}

fn posting_target() -> PostingSubtreeTarget {
    PostingSubtreeTarget {
        host: HOST.into(),
        holding_slug: "acme".into(),
        origin: ORIGIN.into(),
        backend: Arc::new(PostingProbe::new(Mode::Forward, true)),
    }
}

async fn serve_initial(
    mode: Mode,
) -> (
    Arc<InitialProbe>,
    std::net::SocketAddr,
    tokio::task::JoinHandle<()>,
) {
    let probe = Arc::new(InitialProbe::new(mode));
    let router = initial_stock_router(vec![InitialStockTarget {
        host: HOST.into(),
        holding_slug: "acme".into(),
        origin: ORIGIN.into(),
        backend: probe.clone(),
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    (
        probe,
        addr,
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        }),
    )
}

async fn serve_posting(
    mode: Mode,
    available: bool,
) -> (
    Arc<PostingProbe>,
    std::net::SocketAddr,
    tokio::task::JoinHandle<()>,
) {
    let probe = Arc::new(PostingProbe::new(mode, available));
    let router = posting_setup_subtree_router(vec![PostingSubtreeTarget {
        host: HOST.into(),
        holding_slug: "acme".into(),
        origin: ORIGIN.into(),
        backend: probe.clone(),
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    (
        probe,
        addr,
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        }),
    )
}

async fn call(addr: std::net::SocketAddr, raw: String) -> (u16, Value, String) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream.write_all(raw.as_bytes()).await.unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let status: u16 = text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
        .unwrap();
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
    (
        status,
        serde_json::from_str(body).unwrap_or(Value::Null),
        text,
    )
}

fn get(path: &str) -> String {
    get_host(path, HOST)
}

fn get_host(path: &str, host: &str) -> String {
    format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n")
}

fn post(path: &str, key: Option<&str>, origin: Option<&str>, body: &str) -> String {
    let mut raw = format!("POST {path} HTTP/1.1\r\nHost: {HOST}\r\n");
    if let Some(origin) = origin {
        raw.push_str(&format!("Origin: {origin}\r\n"));
    }
    if let Some(key) = key {
        raw.push_str(&format!("Idempotency-Key: {key}\r\n"));
    }
    raw.push_str(&format!(
        "Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    ));
    raw
}

fn create_profile_body() -> String {
    serde_json::to_string(&json!({
        "contextKey": "a".repeat(64),
        "input": {
            "chartId": "c1",
            "inventoryAccountId": "inv",
            "wipAccountId": "wip",
            "laborAccountId": "labor",
            "overheadAccountId": "overhead",
            "scrapAccountId": "scrap"
        }
    }))
    .unwrap()
}

fn review_profile_body() -> String {
    serde_json::to_string(&json!({
        "contextKey": "b".repeat(64),
        "input": {"expectedVersion": 2, "action": "approve", "reason": "Independent review"}
    }))
    .unwrap()
}

#[test]
fn router_configuration_rejects_duplicates_and_bad_origins() {
    assert!(initial_stock_router(vec![initial_target()]).is_ok());
    assert!(initial_stock_router(vec![]).is_ok());
    assert!(initial_stock_router(vec![initial_target(), initial_target()]).is_err());
    assert!(posting_setup_subtree_router(vec![posting_target()]).is_ok());
    assert!(posting_setup_subtree_router(vec![]).is_ok());
    assert!(posting_setup_subtree_router(vec![posting_target(), posting_target()]).is_err());
    for bad in [
        "http://acme.example.test",
        "https://",
        "https://acme.example.test/path",
        "https://acme.example.test?x=1",
        "https://acme.example.test:0",
        "https://acme.example.test:99999",
    ] {
        assert!(
            initial_stock_router(vec![InitialStockTarget {
                origin: bad.into(),
                ..initial_target()
            }])
            .is_err(),
            "{bad}"
        );
        assert!(
            posting_setup_subtree_router(vec![PostingSubtreeTarget {
                origin: bad.into(),
                ..posting_target()
            }])
            .is_err(),
            "{bad}"
        );
    }
    assert!(
        initial_stock_router(vec![InitialStockTarget {
            origin: "https://acme.example.test:8443".into(),
            ..initial_target()
        }])
        .is_ok()
    );
    assert!(
        initial_stock_router(vec![InitialStockTarget {
            host: String::new(),
            ..initial_target()
        }])
        .is_err()
    );
    assert!(
        posting_setup_subtree_router(vec![PostingSubtreeTarget {
            holding_slug: String::new(),
            ..posting_target()
        }])
        .is_err()
    );
    let other_slug = InitialStockTarget {
        holding_slug: "northstar".into(),
        ..initial_target()
    };
    assert!(initial_stock_router(vec![initial_target(), other_slug]).is_ok());
}

#[test]
fn envelopes_wrap_data_only() {
    assert_eq!(
        InitialStockHttpResponse {
            data: json!({"id": "c1"})
        }
        .value(),
        json!({"data": {"id": "c1"}})
    );
    assert_eq!(
        PostingSubtreeHttpResponse { data: Value::Null }.value(),
        json!({"data": null})
    );
    let value = InitialStockHttpResponse { data: json!([]) }.value();
    assert_eq!(value.as_object().unwrap().len(), 1);
    assert!(value.get("error").is_none());
}

#[test]
fn retained_errors_keep_exact_codes() {
    let error = initial_missing();
    assert_eq!(error.code, "NOT_FOUND");
    assert_eq!(
        error.message,
        "Manufacturing initial physical stock route not found."
    );
    let error = posting_missing();
    assert_eq!(error.code, "NOT_FOUND");
    assert_eq!(error.message, "Manufacturing setup action not found.");
    let error = selection_invalid();
    assert_eq!(error.code, "VALIDATION_FAILED");
    assert_eq!(
        error.message,
        "Use one exact warehouse, product and count date selection."
    );
    let error = flow_query_invalid();
    assert_eq!(error.code, "VALIDATION_FAILED");
    assert_eq!(
        error.message,
        "The record Flow does not accept a selection query."
    );
    let error = profile_invalid();
    assert_eq!(error.code, "MANUFACTURING_ACCOUNTING_REQUEST_INVALID");
    assert_eq!(error.message, "Review the accounting profile details.");
}

fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

#[test]
fn selection_parsing_accepts_exact_fields_and_real_dates() {
    assert_eq!(parse_selection(&[]).unwrap(), Selection::default());
    let selection = parse_selection(&pairs(&[
        ("warehouseId", "wh-1"),
        ("productId", "prod-1"),
        ("countDate", "2024-02-29"),
    ]))
    .unwrap();
    assert_eq!(selection.warehouse_id.as_deref(), Some("wh-1"));
    assert_eq!(selection.product_id.as_deref(), Some("prod-1"));
    assert_eq!(selection.count_date.as_deref(), Some("2024-02-29"));
    assert!(parse_selection(&pairs(&[("countDate", "2000-02-29")])).is_ok());
    assert!(parse_selection(&pairs(&[("warehouseId", "wh-1")])).is_ok());
}

#[test]
fn selection_parsing_rejects_unknown_repeated_empty_and_impossible_dates() {
    for bad in [
        pairs(&[("countId", "c-1")]),
        pairs(&[("WarehouseId", "wh-1")]),
        pairs(&[("warehouseId", "wh-1"), ("warehouseId", "wh-2")]),
        pairs(&[("warehouseId", "")]),
        pairs(&[("countDate", "")]),
        pairs(&[("countDate", "2025-02-29")]),
        pairs(&[("countDate", "1900-02-29")]),
        pairs(&[("countDate", "2026-04-31")]),
        pairs(&[("countDate", "2026-13-01")]),
        pairs(&[("countDate", "2026-00-10")]),
        pairs(&[("countDate", "2026-01-00")]),
        pairs(&[("countDate", "2026-1-01")]),
        pairs(&[("countDate", "2026-01-01T00:00:00Z")]),
        pairs(&[("countDate", " 2026-01-01")]),
    ] {
        let error = parse_selection(&bad).unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED", "{bad:?}");
        assert_eq!(error.code, selection_invalid().code, "{bad:?}");
        assert_eq!(error.message, selection_invalid().message, "{bad:?}");
    }
}

#[test]
fn actions_and_master_kinds_parse_exactly() {
    for (segment, action) in [
        ("submit", CountAction::Submit),
        ("approve", CountAction::Approve),
        ("post", CountAction::Post),
        ("reject", CountAction::Reject),
        ("cancel", CountAction::Cancel),
    ] {
        assert_eq!(CountAction::parse(segment), Some(action));
        assert_eq!(action.as_str(), segment);
    }
    for bad in [
        "",
        "update",
        "flow",
        "Submit",
        "submit ",
        " submit",
        "approve\n",
    ] {
        assert_eq!(CountAction::parse(bad), None, "{bad:?}");
    }
    assert_eq!(MasterKind::parse("products"), Some(MasterKind::Products));
    assert_eq!(
        MasterKind::parse("warehouses"),
        Some(MasterKind::Warehouses)
    );
    assert_eq!(MasterKind::Products.as_str(), "products");
    assert_eq!(MasterKind::Warehouses.as_str(), "warehouses");
    for bad in ["", "product", "Products", "flow", "masters"] {
        assert_eq!(MasterKind::parse(bad), None, "{bad:?}");
    }
}

fn create_profile_body_value() -> Value {
    json!({
        "contextKey": "a".repeat(64),
        "input": {
            "chartId": "c1",
            "inventoryAccountId": "inv",
            "wipAccountId": "wip",
            "laborAccountId": "labor",
            "overheadAccountId": "overhead",
            "scrapAccountId": "scrap"
        }
    })
}

fn review_profile_body_value() -> Value {
    json!({
        "contextKey": "b".repeat(64),
        "input": {"expectedVersion": 2, "action": "approve", "reason": "Independent review"}
    })
}

#[test]
fn profile_input_accepts_create_and_review_shapes() {
    let create = create_profile_body_value();
    assert_eq!(profile_input(&create, false), Some(create["input"].clone()));
    assert_eq!(profile_input(&create, true), Some(create["input"].clone()));
    let review = review_profile_body_value();
    assert_eq!(profile_input(&review, true), Some(review["input"].clone()));
    assert_eq!(profile_input(&review, false), None);
    for action in ["approve", "reject", "retire"] {
        let mut body = review_profile_body_value();
        body["input"]["action"] = json!(action);
        assert!(profile_input(&body, true).is_some(), "{action}");
    }
    let mut padded = review_profile_body_value();
    padded["input"]["reason"] = json!("  abc  ");
    assert!(profile_input(&padded, true).is_some());
}

#[test]
fn profile_input_rejects_bad_context_and_fields() {
    let create = create_profile_body_value();
    for mutate in [
        "short-key",
        "long-key",
        "upper-key",
        "non-hex-key",
        "missing-field",
        "extra-field",
        "empty-field",
        "numeric-field",
        "extra-outer",
        "missing-input",
    ] {
        let mut body = create.clone();
        match mutate {
            "short-key" => body["contextKey"] = json!("a".repeat(63)),
            "long-key" => body["contextKey"] = json!("a".repeat(65)),
            "upper-key" => body["contextKey"] = json!("A".repeat(64)),
            "non-hex-key" => body["contextKey"] = json!("g".repeat(64)),
            "missing-field" => {
                body["input"]
                    .as_object_mut()
                    .unwrap()
                    .remove("scrapAccountId");
            }
            "extra-field" => body["input"]["extra"] = json!("x"),
            "empty-field" => body["input"]["chartId"] = json!(""),
            "numeric-field" => body["input"]["chartId"] = json!(7),
            "extra-outer" => body["extra"] = json!(1),
            _ => {
                body.as_object_mut().unwrap().remove("input");
            }
        }
        assert_eq!(profile_input(&body, false), None, "{mutate}");
        assert_eq!(profile_input(&body, true), None, "{mutate}");
    }
    let review = review_profile_body_value();
    for (label, mutate) in [
        ("zero-version", "version0"),
        ("negative-version", "version-neg"),
        ("float-version", "version-float"),
        ("string-version", "version-str"),
        ("bad-action", "action-bad"),
        ("short-reason", "reason-short"),
        ("blank-reason", "reason-blank"),
        ("long-reason", "reason-long"),
    ] {
        let mut body = review.clone();
        match mutate {
            "version0" => body["input"]["expectedVersion"] = json!(0),
            "version-neg" => body["input"]["expectedVersion"] = json!(-1),
            "version-float" => body["input"]["expectedVersion"] = json!(1.5),
            "version-str" => body["input"]["expectedVersion"] = json!("2"),
            "action-bad" => body["input"]["action"] = json!("delete"),
            "reason-short" => body["input"]["reason"] = json!("no"),
            "reason-blank" => body["input"]["reason"] = json!("   "),
            _ => body["input"]["reason"] = json!("x".repeat(3001)),
        }
        assert_eq!(profile_input(&body, true), None, "{label}");
    }
    for body in [json!([]), json!("x"), Value::Null, json!(7)] {
        assert_eq!(profile_input(&body, false), None);
        assert_eq!(profile_input(&body, true), None);
    }
}

#[tokio::test]
async fn initial_reads_dispatch_with_selection() {
    let (probe, addr, server) = serve_initial(Mode::Forward).await;
    let (status, body, head) = call(
        addr,
        get(&format!(
            "{INITIAL}?warehouseId=wh-1&productId=prod-1&countDate=2026-09-02"
        )),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["warehouseId"], "wh-1");
    assert_eq!(body["data"]["productId"], "prod-1");
    assert_eq!(body["data"]["countDate"], "2026-09-02");
    let head = head.to_ascii_lowercase();
    assert!(head.contains("cache-control: private, no-store"));
    assert!(head.contains("referrer-policy: no-referrer"));
    assert!(head.contains("x-content-type-options: nosniff"));
    let (status, body, _) = call(addr, get(INITIAL)).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["warehouseId"], Value::Null);
    assert_eq!(body["data"]["productId"], Value::Null);
    assert_eq!(body["data"]["countDate"], Value::Null);
    let (status, body, _) = call(
        addr,
        get(&format!(
            "{INITIAL}?countDate=2026%2D09%2D02&warehouseId=wh%2D1"
        )),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["countDate"], "2026-09-02");
    assert_eq!(body["data"]["warehouseId"], "wh-1");
    let (status, body, _) = call(addr, get(&format!("{INITIAL}/count-1"))).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["id"], "count-1");
    assert_eq!(body["data"]["status"], "draft");
    let (status, body, _) = call(addr, get(&format!("{INITIAL}/count-1/flow"))).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["recordId"], "count-1");
    assert_eq!(body["data"]["version"], 0);
    server.abort();
    assert_eq!(
        *probe.calls.lock().unwrap(),
        vec![
            "workspace:wh-1/prod-1/2026-09-02".to_owned(),
            "workspace:-/-/-".to_owned(),
            "workspace:wh-1/-/2026-09-02".to_owned(),
            "record:count-1".to_owned(),
            "flow:count-1".to_owned(),
        ]
    );
}

#[tokio::test]
async fn initial_read_guards_never_reach_backend() {
    let (probe, addr, server) = serve_initial(Mode::Forward).await;
    let (status, body, _) = call(addr, get(&format!("{INITIAL}/masters"))).await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "NOT_FOUND");
    assert_eq!(body["error"]["message"], initial_missing().message);
    let (status, body, _) = call(addr, get(&format!("{INITIAL}/count-1?warehouseId=wh-1"))).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "VALIDATION_FAILED");
    assert_eq!(body["error"]["message"], selection_invalid().message);
    let (status, body, _) = call(addr, get(&format!("{INITIAL}/count-1/flow?x=1"))).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "VALIDATION_FAILED");
    assert_eq!(body["error"]["message"], flow_query_invalid().message);
    for path in [
        format!("{INITIAL}?warehouseId=wh-1&warehouseId=wh-2"),
        format!("{INITIAL}?countId=count-1"),
        format!("{INITIAL}?countDate=2025-02-29"),
        format!("{INITIAL}?warehouseId="),
        format!("{INITIAL}?warehouseId=wh-1&unknown=x"),
    ] {
        let (status, body, _) = call(addr, get(&path)).await;
        assert_eq!(status, 422, "{path}");
        assert_eq!(body["error"]["code"], "VALIDATION_FAILED", "{path}");
    }
    let (status, body, head) = call(addr, get_host(INITIAL, "attacker.example.test")).await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "NOT_FOUND");
    assert_eq!(body["error"]["message"], "Not found.");
    let head = head.to_ascii_lowercase();
    assert!(head.contains("cache-control: private, no-store"));
    assert!(!head.contains("referrer-policy"));
    let (status, _, _) = call(
        addr,
        get("/api/v1/holdings/other/production/initial-physical-stock"),
    )
    .await;
    assert_eq!(status, 404);
    let (status, _, _) = call(addr, get(&format!("{INITIAL}/count-1/flow/extra"))).await;
    assert_eq!(status, 404);
    let (status, _, _) = call(addr, get(&format!("{INITIAL}/count-1/submit"))).await;
    assert_eq!(status, 405);
    server.abort();
    assert!(probe.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn initial_writes_dispatch_with_statuses() {
    let (probe, addr, server) = serve_initial(Mode::Forward).await;
    let (status, body, _) = call(
        addr,
        post(
            INITIAL,
            Some("k-create"),
            Some(ORIGIN),
            r#"{"expectedVersion":0}"#,
        ),
    )
    .await;
    assert_eq!(status, 201);
    assert_eq!(body["data"]["id"], "count-1");
    assert_eq!(body["data"]["key"], "k-create");
    assert_eq!(body["data"]["echo"]["expectedVersion"], 0);
    let (status, body, _) = call(
        addr,
        post(
            &format!("{INITIAL}/masters/products"),
            Some("k-product"),
            Some(ORIGIN),
            r#"{"sku":"S1"}"#,
        ),
    )
    .await;
    assert_eq!(status, 201);
    assert_eq!(body["data"]["kind"], "products");
    assert_eq!(body["data"]["echo"]["sku"], "S1");
    let (status, body, _) = call(
        addr,
        post(
            &format!("{INITIAL}/masters/warehouses"),
            Some("k-warehouse"),
            Some(ORIGIN),
            r#"{"name":"Main"}"#,
        ),
    )
    .await;
    assert_eq!(status, 201);
    assert_eq!(body["data"]["kind"], "warehouses");
    let (status, body, _) = call(
        addr,
        post(
            &format!("{INITIAL}/count-1/flow"),
            Some("k-assign"),
            Some(ORIGIN),
            r#"{"stepKey":"draft"}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["id"], "count-1");
    assert_eq!(body["data"]["key"], "k-assign");
    for action in ["submit", "approve", "post", "reject", "cancel"] {
        let (status, body, _) = call(
            addr,
            post(
                &format!("{INITIAL}/count-1/{action}"),
                Some("k-action"),
                Some(ORIGIN),
                r#"{"expectedVersion":3}"#,
            ),
        )
        .await;
        assert_eq!(status, 200, "{action}");
        assert_eq!(body["data"]["action"], action);
        assert_eq!(body["data"]["id"], "count-1");
    }
    let (status, _, _) = call(addr, post(INITIAL, Some("k-no-origin"), None, "{}")).await;
    assert_eq!(status, 201);
    let (status, _, _) = call(
        addr,
        post(
            &format!("{INITIAL}/masters/products"),
            Some("k-empty-origin"),
            Some(""),
            "{}",
        ),
    )
    .await;
    assert_eq!(status, 201);
    server.abort();
    assert_eq!(
        *probe.calls.lock().unwrap(),
        vec![
            "create:k-create".to_owned(),
            "master:products:k-product".to_owned(),
            "master:warehouses:k-warehouse".to_owned(),
            "assign:count-1:k-assign".to_owned(),
            "action:count-1:submit".to_owned(),
            "action:count-1:approve".to_owned(),
            "action:count-1:post".to_owned(),
            "action:count-1:reject".to_owned(),
            "action:count-1:cancel".to_owned(),
            "create:k-no-origin".to_owned(),
            "master:products:k-empty-origin".to_owned(),
        ]
    );
}

#[tokio::test]
async fn initial_write_guards_and_unavailable_match_route() {
    let (probe, addr, server) = serve_initial(Mode::Unavailable).await;
    let (status, body, head) = call(addr, post(INITIAL, None, Some(ORIGIN), "{}")).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
    let head = head.to_ascii_lowercase();
    assert!(head.contains("cache-control: private, no-store"));
    assert!(!head.contains("referrer-policy"));
    let (status, body, _) = call(addr, post(INITIAL, Some("k1"), Some(EVIL), "{}")).await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
    let (status, body, _) = call(addr, post(INITIAL, None, Some(EVIL), "{}")).await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
    for path in [
        format!("{INITIAL}/count-1/update"),
        format!("{INITIAL}/count-1/delete"),
        format!("{INITIAL}/masters/flow"),
        format!("{INITIAL}/masters/submit"),
    ] {
        let (status, body, _) = call(addr, post(&path, Some("k1"), Some(ORIGIN), "{}")).await;
        assert_eq!(status, 404, "{path}");
        assert_eq!(body["error"]["code"], "NOT_FOUND", "{path}");
        assert_eq!(
            body["error"]["message"],
            initial_missing().message,
            "{path}"
        );
    }
    let (status, body, _) = call(
        addr,
        post(
            &format!("{INITIAL}/count-1/update"),
            None,
            Some(ORIGIN),
            "{}",
        ),
    )
    .await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "NOT_FOUND");
    let (status, body, _) = call(
        addr,
        post(
            &format!("{INITIAL}/count-1/submit"),
            None,
            Some(ORIGIN),
            "{}",
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
    let (status, body, _) = call(
        addr,
        post(&format!("{INITIAL}/count-1/flow"), None, Some(ORIGIN), "{}"),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
    let (status, body, _) = call(addr, post(INITIAL, Some("k1"), Some(ORIGIN), "not-json")).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "INVALID_JSON");
    let (status, body, _) = call(addr, post(INITIAL, Some("k1"), Some(ORIGIN), "[1,2]")).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "VALIDATION_FAILED");
    let dup = format!(
        "POST {INITIAL} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\nIdempotency-Key: k1\r\nIdempotency-Key: k2\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
    );
    let (status, body, _) = call(addr, dup).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "INVALID_JSON");
    let long_key = "k".repeat(201);
    let (status, body, _) = call(addr, post(INITIAL, Some(&long_key), Some(ORIGIN), "{}")).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "INVALID_JSON");
    let big_body = format!(r#"{{"note":"{}"}}"#, "x".repeat(70_000));
    let (status, body, _) = call(addr, post(INITIAL, Some("k1"), Some(ORIGIN), &big_body)).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "INVALID_JSON");
    let (status, body, _) = call(addr, post(INITIAL, Some("k1"), Some(ORIGIN), "{}")).await;
    assert_eq!(status, 503);
    assert_eq!(body["error"]["code"], "NATIVE_INVENTORY_COUNT_UNAVAILABLE");
    let (status, body, _) = call(
        addr,
        post(
            &format!("{INITIAL}/count-1/submit"),
            Some("k1"),
            Some(ORIGIN),
            "{}",
        ),
    )
    .await;
    assert_eq!(status, 503);
    assert_eq!(body["error"]["code"], "NATIVE_INVENTORY_COUNT_UNAVAILABLE");
    server.abort();
    assert_eq!(
        *probe.calls.lock().unwrap(),
        vec!["create:k1".to_owned(), "action:count-1:submit".to_owned()]
    );
    let (_probe, addr, server) = serve_initial(Mode::Conflict).await;
    let (status, body, _) = call(addr, post(INITIAL, Some("k1"), Some(ORIGIN), "{}")).await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "CONFLICT");
    assert_eq!(body["error"]["message"], "Changed. Reload and retry.");
    let (status, body, _) = call(
        addr,
        post(
            &format!("{INITIAL}/count-1/post"),
            Some("k1"),
            Some(ORIGIN),
            "{}",
        ),
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "CONFLICT");
    server.abort();
}

#[tokio::test]
async fn posting_reads_and_writes_dispatch_with_statuses() {
    let (probe, addr, server) = serve_posting(Mode::Forward, true).await;
    let (status, body, _) = call(addr, get(&format!("{POSTING}/profiles"))).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["profiles"], json!([]));
    let (status, body, _) = call(addr, get(&format!("{POSTING}/existing"))).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["configured"], false);
    for (path, name, key) in [
        (format!("{POSTING}/charts"), "chart", "k-chart"),
        (format!("{POSTING}/accounts"), "account", "k-account"),
        (format!("{POSTING}/periods"), "period", "k-period"),
        (format!("{POSTING}/rates"), "rate", "k-rate"),
        (
            format!("{POSTING}/existing/confirm"),
            "existing-confirm",
            "k-confirm",
        ),
    ] {
        let (status, body, _) = call(
            addr,
            post(&path, Some(key), Some(ORIGIN), r#"{"name":"THB"}"#),
        )
        .await;
        assert_eq!(status, 201, "{path}");
        assert_eq!(body["data"]["name"], name, "{path}");
        assert_eq!(body["data"]["key"], key, "{path}");
        assert_eq!(body["data"]["echo"]["name"], "THB", "{path}");
    }
    let create = create_profile_body();
    let (status, body, _) = call(
        addr,
        post(
            &format!("{POSTING}/profiles"),
            Some("k-profile"),
            Some(ORIGIN),
            &create,
        ),
    )
    .await;
    assert_eq!(status, 201);
    assert_eq!(body["data"]["review"], Value::Null);
    assert_eq!(body["data"]["input"]["chartId"], "c1");
    assert_eq!(body["data"]["input"]["scrapAccountId"], "scrap");
    assert_eq!(body["data"]["key"], "k-profile");
    let review = review_profile_body();
    let (status, body, _) = call(
        addr,
        post(
            &format!("{POSTING}/profiles/profile-1/decide"),
            Some("k-review"),
            Some(ORIGIN),
            &review,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["review"], "profile-1");
    assert_eq!(body["data"]["input"]["action"], "approve");
    assert_eq!(body["data"]["input"]["expectedVersion"], 2);
    let (status, body, _) = call(
        addr,
        post(
            &format!("{POSTING}/profiles/profile-2/decide"),
            Some("k-fallback"),
            Some(ORIGIN),
            &create,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["review"], "profile-2");
    assert_eq!(body["data"]["input"]["chartId"], "c1");
    server.abort();
    assert_eq!(
        *probe.calls.lock().unwrap(),
        vec![
            "profiles".to_owned(),
            "existing".to_owned(),
            "chart:k-chart".to_owned(),
            "account:k-account".to_owned(),
            "period:k-period".to_owned(),
            "rate:k-rate".to_owned(),
            "existing-confirm:k-confirm".to_owned(),
            "profile:-:k-profile".to_owned(),
            "profile:profile-1:k-review".to_owned(),
            "profile:profile-2:k-fallback".to_owned(),
        ]
    );
}

#[tokio::test]
async fn posting_guards_and_profile_extraction_match_route() {
    let (probe, addr, server) = serve_posting(Mode::Unavailable, true).await;
    let (status, body, _) = call(
        addr,
        post(&format!("{POSTING}/charts"), None, Some(ORIGIN), "{}"),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
    let (status, body, _) = call(
        addr,
        post(&format!("{POSTING}/charts"), Some("k1"), Some(EVIL), "{}"),
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
    let (status, body, _) = call(
        addr,
        post(
            &format!("{POSTING}/profiles"),
            Some("k1"),
            Some(ORIGIN),
            r#"{"contextKey":"x","input":{}}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(
        body["error"]["code"],
        "MANUFACTURING_ACCOUNTING_REQUEST_INVALID"
    );
    assert_eq!(body["error"]["message"], profile_invalid().message);
    let review_shaped = review_profile_body();
    let (status, body, _) = call(
        addr,
        post(
            &format!("{POSTING}/profiles"),
            Some("k1"),
            Some(ORIGIN),
            &review_shaped,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(
        body["error"]["code"],
        "MANUFACTURING_ACCOUNTING_REQUEST_INVALID"
    );
    let (status, body, _) = call(
        addr,
        post(
            &format!("{POSTING}/profiles/profile-1/decide"),
            Some("k1"),
            Some(ORIGIN),
            r#"{"contextKey":"short","input":{}}"#,
        ),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(
        body["error"]["code"],
        "MANUFACTURING_ACCOUNTING_REQUEST_INVALID"
    );
    let create = create_profile_body();
    let (status, body, _) = call(
        addr,
        post(
            &format!("{POSTING}/profiles"),
            Some("k1"),
            Some(ORIGIN),
            &create,
        ),
    )
    .await;
    assert_eq!(status, 503);
    assert_eq!(body["error"]["code"], "NATIVE_MANUFACTURING_UNAVAILABLE");
    let (status, body, _) = call(
        addr,
        post(&format!("{POSTING}/charts"), Some("k1"), Some(ORIGIN), "{}"),
    )
    .await;
    assert_eq!(status, 201);
    assert_eq!(body["data"]["name"], "chart");
    let (status, _, _) = call(addr, get(&format!("{POSTING}/prerequisites"))).await;
    assert_eq!(status, 404);
    let (status, body, _) = call(
        addr,
        get_host(&format!("{POSTING}/profiles"), "attacker.example.test"),
    )
    .await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "NOT_FOUND");
    let (status, _) = {
        let raw = format!(
            "DELETE {POSTING}/profiles HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n"
        );
        let (status, _, _) = call(addr, raw).await;
        (status, ())
    };
    assert_eq!(status, 405);
    server.abort();
    assert_eq!(
        *probe.calls.lock().unwrap(),
        vec!["profile:-:k1".to_owned(), "chart:k1".to_owned()]
    );
}

#[tokio::test]
async fn posting_availability_gate_precedes_profile_extraction() {
    let (probe, addr, server) = serve_posting(Mode::Forward, false).await;
    let create = create_profile_body();
    let (status, body, _) = call(
        addr,
        post(
            &format!("{POSTING}/profiles"),
            Some("k1"),
            Some(ORIGIN),
            &create,
        ),
    )
    .await;
    assert_eq!(status, 503);
    assert_eq!(body["error"]["code"], "NATIVE_MANUFACTURING_UNAVAILABLE");
    let (status, body, _) = call(
        addr,
        post(
            &format!("{POSTING}/profiles"),
            Some("k1"),
            Some(ORIGIN),
            r#"{"contextKey":"x","input":{}}"#,
        ),
    )
    .await;
    assert_eq!(status, 503);
    assert_eq!(body["error"]["code"], "NATIVE_MANUFACTURING_UNAVAILABLE");
    let review = review_profile_body();
    let (status, body, _) = call(
        addr,
        post(
            &format!("{POSTING}/profiles/profile-1/decide"),
            Some("k1"),
            Some(ORIGIN),
            &review,
        ),
    )
    .await;
    assert_eq!(status, 503);
    assert_eq!(body["error"]["code"], "NATIVE_MANUFACTURING_UNAVAILABLE");
    let (status, body, _) = call(
        addr,
        post(&format!("{POSTING}/charts"), Some("k1"), Some(ORIGIN), "{}"),
    )
    .await;
    assert_eq!(status, 201);
    assert_eq!(body["data"]["name"], "chart");
    server.abort();
    assert_eq!(*probe.calls.lock().unwrap(), vec!["chart:k1".to_owned()]);
    let (_probe, addr, server) = serve_posting(Mode::Conflict, true).await;
    let (status, body, _) = call(
        addr,
        post(&format!("{POSTING}/charts"), Some("k1"), Some(ORIGIN), "{}"),
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "CONFLICT");
    assert_eq!(body["error"]["message"], "Changed. Reload and retry.");
    let (status, body, _) = call(
        addr,
        post(
            &format!("{POSTING}/profiles"),
            Some("k1"),
            Some(ORIGIN),
            &create,
        ),
    )
    .await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "CONFLICT");
    server.abort();
}
