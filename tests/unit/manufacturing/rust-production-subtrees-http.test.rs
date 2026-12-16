//! Owner parity for the Manufacturing production subtrees:
//! `production/posting-setup/{...path}` and
//! `production/initial-physical-stock/[[...path]]` (lane r16w13).
//!
//! Drives only the public composition surface: the two subtree routers
//! with recording backends, plus the posting-setup family application
//! ports (`FamilyCommandRepository` / `ExistingConfirmRepository`) a
//! composition backend must supply. Session, scope and SQL stay behind
//! those ports, exactly as the retained TS handlers delegate them.
use erpx_manufacturing_server::public::posting_setup_family::{
    confirm_existing, create_prerequisite, ExistingConfirmFacts, ExistingConfirmRepository,
    FamilyCommandRepository, FamilyFuture, FamilyReferences, FamilyRequest, FamilySnapshot,
    FamilyState, PostingKind,
};
use erpx_manufacturing_server::public::production_subtrees::{
    initial_stock_router, posting_setup_subtree_router, CountAction, InitialStockBackend,
    InitialStockFuture, InitialStockHttpRequest, InitialStockTarget, MasterKind,
    PostingSubtreeBackend, PostingSubtreeFuture, PostingSubtreeHttpRequest, PostingSubtreeTarget,
    Selection,
};
use erpx_platform_runtime_server::public::http_support::{serve, Router};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Forward,
    Unavailable,
}

#[derive(Default)]
struct InitialProbe {
    mode: Mode,
    calls: Mutex<Vec<String>>,
}

impl Default for Mode {
    fn default() -> Self {
        Self::Forward
    }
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
        }
    }

    fn seen(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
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
        let data = json!({
            "warehouseId": selection.warehouse_id.clone(),
            "productId": selection.product_id.clone(),
            "countDate": selection.count_date.clone(),
        });
        Box::pin(async move { Ok(data) })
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

#[derive(Default)]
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

    fn write<'a>(
        &self,
        name: &'static str,
        input: Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Value> {
        self.note(format!("{name}:{key}"));
        Box::pin(async move { Ok(json!({"name": name, "echo": input, "key": key})) })
    }

    fn seen(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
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
        let mode = self.mode;
        Box::pin(async move {
            Ok(match mode {
                Mode::Forward => Some(json!({"review": review_id, "input": input, "key": key})),
                Mode::Unavailable => None,
            })
        })
    }
}

const HOST: &str = "Host: acme.example.test\r\n";
const ORIGIN: &str = "Origin: https://acme.example.test\r\n";
const EVIL: &str = "Origin: https://evil.example.test\r\n";
const INITIAL: &str = "/api/v1/holdings/acme/production/initial-physical-stock";
const POSTING: &str = "/api/v1/holdings/acme/production/posting-setup";

fn initial_router(probe: Arc<InitialProbe>) -> Router {
    initial_stock_router(vec![InitialStockTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: probe,
    }])
    .unwrap()
}

fn posting_router(probe: Arc<PostingProbe>) -> Router {
    posting_setup_subtree_router(vec![PostingSubtreeTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: probe,
    }])
    .unwrap()
}

async fn call(router: Router, raw: String) -> (u16, Value) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream.write_all(raw.as_bytes()).await.unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();
    server.abort();
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let status: u16 = text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
        .unwrap();
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
    (status, serde_json::from_str(body).unwrap_or(Value::Null))
}

fn get(path: &str) -> String {
    format!("GET {path} HTTP/1.1\r\n{HOST}Connection: close\r\n\r\n")
}

fn post(path: &str, key: Option<&str>, origin: &str, body: &str) -> String {
    let key_line = key
        .map(|value| format!("Idempotency-Key: {value}\r\n"))
        .unwrap_or_default();
    format!(
        "POST {path} HTTP/1.1\r\n{HOST}{origin}{key_line}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[tokio::test]
async fn initial_reads_dispatch_selection_record_and_flow() {
    let probe = Arc::new(InitialProbe::new(Mode::Forward));
    let router = initial_router(probe.clone());
    let (status, body) = call(
        router.clone(),
        get(&format!(
            "{INITIAL}?warehouseId=wh-1&productId=prod-1&countDate=2026-09-02"
        )),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        body,
        json!({"data": {"warehouseId": "wh-1", "productId": "prod-1", "countDate": "2026-09-02"}})
    );
    let (status, body) = call(router.clone(), get(&format!("{INITIAL}/count-1"))).await;
    assert_eq!(
        (status, body["data"]["id"].clone()),
        (200, json!("count-1"))
    );
    let (status, body) = call(router, get(&format!("{INITIAL}/count-1/flow"))).await;
    assert_eq!(
        (status, body["data"]["recordId"].clone()),
        (200, json!("count-1"))
    );
    assert_eq!(
        probe.seen(),
        vec![
            "workspace:wh-1/prod-1/2026-09-02".to_owned(),
            "record:count-1".to_owned(),
            "flow:count-1".to_owned(),
        ]
    );
}

#[tokio::test]
async fn initial_read_guards_match_the_retained_route() {
    let probe = Arc::new(InitialProbe::new(Mode::Forward));
    let router = initial_router(probe.clone());
    let cases = [
        (get(&format!("{INITIAL}/masters")), 404u16, "NOT_FOUND"),
        (
            get(&format!("{INITIAL}/count-1?warehouseId=wh-1")),
            422,
            "VALIDATION_FAILED",
        ),
        (
            get(&format!("{INITIAL}/count-1/flow?x=1")),
            422,
            "VALIDATION_FAILED",
        ),
        (
            get(&format!("{INITIAL}?warehouseId=wh-1&warehouseId=wh-2")),
            422,
            "VALIDATION_FAILED",
        ),
        (
            get(&format!("{INITIAL}?countId=count-1")),
            422,
            "VALIDATION_FAILED",
        ),
        (
            get(&format!("{INITIAL}?countDate=2026-02-30")),
            422,
            "VALIDATION_FAILED",
        ),
    ];
    for (raw, status, code) in cases {
        let (got, body) = call(router.clone(), raw).await;
        assert_eq!((got, body["error"]["code"].clone()), (status, json!(code)));
    }
    assert!(probe.seen().is_empty());
}

#[tokio::test]
async fn initial_writes_dispatch_with_retained_statuses() {
    let probe = Arc::new(InitialProbe::new(Mode::Forward));
    let router = initial_router(probe.clone());
    let (status, _) = call(
        router.clone(),
        post(
            INITIAL,
            Some("k-create"),
            ORIGIN,
            r#"{"expectedVersion":0}"#,
        ),
    )
    .await;
    assert_eq!(status, 201);
    let (status, _) = call(
        router.clone(),
        post(
            &format!("{INITIAL}/masters/products"),
            Some("k-product"),
            ORIGIN,
            r#"{"sku":"S1"}"#,
        ),
    )
    .await;
    assert_eq!(status, 201);
    let (status, _) = call(
        router.clone(),
        post(
            &format!("{INITIAL}/masters/warehouses"),
            Some("k-warehouse"),
            ORIGIN,
            r#"{"name":"Main"}"#,
        ),
    )
    .await;
    assert_eq!(status, 201);
    let (status, _) = call(
        router.clone(),
        post(
            &format!("{INITIAL}/count-1/flow"),
            Some("k-assign"),
            ORIGIN,
            r#"{"stepKey":"draft"}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    let (status, body) = call(
        router,
        post(
            &format!("{INITIAL}/count-1/post"),
            Some("k-action"),
            ORIGIN,
            r#"{"expectedVersion":3}"#,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["action"], "post");
    assert_eq!(
        probe.seen(),
        vec![
            "create:k-create".to_owned(),
            "master:products:k-product".to_owned(),
            "master:warehouses:k-warehouse".to_owned(),
            "assign:count-1:k-assign".to_owned(),
            "action:count-1:post".to_owned(),
        ]
    );
}

#[tokio::test]
async fn initial_write_guards_and_unavailable_match_the_route() {
    let probe = Arc::new(InitialProbe::new(Mode::Unavailable));
    let router = initial_router(probe.clone());
    let (status, body) = call(router.clone(), post(INITIAL, None, ORIGIN, "{}")).await;
    assert_eq!(
        (status, body["error"]["code"].clone()),
        (422, json!("COMMAND_KEY_REQUIRED"))
    );
    let (status, body) = call(
        router.clone(),
        post(&format!("{INITIAL}/count-1/submit"), None, ORIGIN, "{}"),
    )
    .await;
    assert_eq!(
        (status, body["error"]["code"].clone()),
        (422, json!("COMMAND_KEY_REQUIRED"))
    );
    let (status, _) = call(router.clone(), post(INITIAL, Some("k1"), EVIL, "{}")).await;
    assert_eq!(status, 403);
    let (status, body) = call(
        router.clone(),
        post(
            &format!("{INITIAL}/count-1/update"),
            Some("k1"),
            ORIGIN,
            "{}",
        ),
    )
    .await;
    assert_eq!(
        (status, body["error"]["code"].clone()),
        (404, json!("NOT_FOUND"))
    );
    let (status, _) = call(
        router.clone(),
        post(&format!("{INITIAL}/masters/flow"), Some("k1"), ORIGIN, "{}"),
    )
    .await;
    assert_eq!(status, 404);
    let (status, body) = call(
        router.clone(),
        post(INITIAL, Some("k1"), ORIGIN, "not-json"),
    )
    .await;
    assert_eq!(
        (status, body["error"]["code"].clone()),
        (422, json!("INVALID_JSON"))
    );
    let (status, body) = call(router.clone(), post(INITIAL, Some("k1"), ORIGIN, "{}")).await;
    assert_eq!(
        (status, body["error"]["code"].clone()),
        (503, json!("NATIVE_INVENTORY_COUNT_UNAVAILABLE"))
    );
    let (status, body) = call(
        router,
        post(
            &format!("{INITIAL}/count-1/submit"),
            Some("k1"),
            ORIGIN,
            "{}",
        ),
    )
    .await;
    assert_eq!(
        (status, body["error"]["code"].clone()),
        (503, json!("NATIVE_INVENTORY_COUNT_UNAVAILABLE"))
    );
    assert_eq!(
        probe.seen(),
        vec!["create:k1".to_owned(), "action:count-1:submit".to_owned()]
    );
}

#[tokio::test]
async fn posting_reads_and_writes_dispatch_with_retained_statuses() {
    let probe = Arc::new(PostingProbe::new(Mode::Forward, true));
    let router = posting_router(probe.clone());
    let (status, body) = call(router.clone(), get(&format!("{POSTING}/profiles"))).await;
    assert_eq!((status, body), (200, json!({"data": {"profiles": []}})));
    let (status, body) = call(router.clone(), get(&format!("{POSTING}/existing"))).await;
    assert_eq!(
        (status, body),
        (200, json!({"data": {"configured": false}}))
    );
    for (suffix, key) in [
        ("charts", "k-chart"),
        ("accounts", "k-account"),
        ("periods", "k-period"),
        ("rates", "k-rate"),
    ] {
        let (status, _) = call(
            router.clone(),
            post(&format!("{POSTING}/{suffix}"), Some(key), ORIGIN, "{}"),
        )
        .await;
        assert_eq!(status, 201, "{suffix}");
    }
    let (status, _) = call(
        router.clone(),
        post(
            &format!("{POSTING}/existing/confirm"),
            Some("k-confirm"),
            ORIGIN,
            r#"{"reason":"existing mapping"}"#,
        ),
    )
    .await;
    assert_eq!(status, 201);
    let key64 = "a".repeat(64);
    let create_body = format!(
        r#"{{"contextKey":"{key64}","input":{{"chartId":"c1","inventoryAccountId":"inv","wipAccountId":"wip","laborAccountId":"labor","overheadAccountId":"overhead","scrapAccountId":"scrap"}}}}"#
    );
    let (status, _) = call(
        router.clone(),
        post(
            &format!("{POSTING}/profiles"),
            Some("k-profile"),
            ORIGIN,
            &create_body,
        ),
    )
    .await;
    assert_eq!(status, 201);
    let review_body = format!(
        r#"{{"contextKey":"{key64}","input":{{"expectedVersion":2,"action":"approve","reason":"Independent review"}}}}"#
    );
    let (status, body) = call(
        router.clone(),
        post(
            &format!("{POSTING}/profiles/profile-1/decide"),
            Some("k-review"),
            ORIGIN,
            &review_body,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["review"], "profile-1");
    assert_eq!(body["data"]["input"]["action"], "approve");
    // Retained fallback: create-shaped body on decide forwards as review.
    let (status, body) = call(
        router,
        post(
            &format!("{POSTING}/profiles/profile-2/decide"),
            Some("k-fallback"),
            ORIGIN,
            &create_body,
        ),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["review"], "profile-2");
    assert_eq!(body["data"]["input"]["chartId"], "c1");
    assert_eq!(
        probe.seen(),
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
async fn posting_guards_precede_extraction_in_retained_order() {
    let probe = Arc::new(PostingProbe::new(Mode::Unavailable, true));
    let router = posting_router(probe.clone());
    let (status, body) = call(
        router.clone(),
        post(&format!("{POSTING}/charts"), None, ORIGIN, "{}"),
    )
    .await;
    assert_eq!(
        (status, body["error"]["code"].clone()),
        (422, json!("COMMAND_KEY_REQUIRED"))
    );
    let (status, _) = call(
        router.clone(),
        post(&format!("{POSTING}/charts"), Some("k1"), EVIL, "{}"),
    )
    .await;
    assert_eq!(status, 403);
    let (status, body) = call(
        router.clone(),
        post(
            &format!("{POSTING}/profiles"),
            Some("k1"),
            ORIGIN,
            r#"{"contextKey":"x","input":{}}"#,
        ),
    )
    .await;
    assert_eq!(
        (status, body["error"]["code"].clone()),
        (422, json!("MANUFACTURING_ACCOUNTING_REQUEST_INVALID"))
    );
    let key64 = "b".repeat(64);
    let good_profile = format!(
        r#"{{"contextKey":"{key64}","input":{{"chartId":"c1","inventoryAccountId":"inv","wipAccountId":"wip","laborAccountId":"labor","overheadAccountId":"overhead","scrapAccountId":"scrap"}}}}"#
    );
    let (status, body) = call(
        router.clone(),
        post(
            &format!("{POSTING}/profiles"),
            Some("k1"),
            ORIGIN,
            &good_profile,
        ),
    )
    .await;
    assert_eq!(
        (status, body["error"]["code"].clone()),
        (503, json!("NATIVE_MANUFACTURING_UNAVAILABLE"))
    );
    // prerequisites belongs to the exact native_r3 router, never here.
    let (status, _) = call(router, get(&format!("{POSTING}/prerequisites"))).await;
    assert_eq!(status, 404);
    assert_eq!(probe.seen(), vec!["profile:-:k1".to_owned()]);
}

#[tokio::test]
async fn posting_availability_gate_precedes_profile_extraction() {
    let probe = Arc::new(PostingProbe::new(Mode::Forward, false));
    let router = posting_router(probe);
    let (status, body) = call(
        router,
        post(
            &format!("{POSTING}/profiles"),
            Some("k1"),
            ORIGIN,
            r#"{"contextKey":"x","input":{}}"#,
        ),
    )
    .await;
    assert_eq!(
        (status, body["error"]["code"].clone()),
        (503, json!("NATIVE_MANUFACTURING_UNAVAILABLE"))
    );
}

#[test]
fn duplicate_targets_are_configuration_errors() {
    let initial = || InitialStockTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(InitialProbe::new(Mode::Forward)),
    };
    assert!(initial_stock_router(vec![initial()]).is_ok());
    assert!(initial_stock_router(vec![initial(), initial()]).is_err());
    let posting = || PostingSubtreeTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "http://acme.example.test".into(),
        backend: Arc::new(PostingProbe::new(Mode::Forward, true)),
    };
    assert!(posting_setup_subtree_router(vec![posting()]).is_err());
}

/// Minimal composition-shaped fake for the prerequisite writer port: the
/// exact trait a lead backend must implement per Holding transaction.
#[derive(Default)]
struct FamilyRepo {
    created: bool,
    creates: usize,
}

impl FamilyCommandRepository for FamilyRepo {
    type Error = BusinessError;

    fn receipt<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a str,
    ) -> FamilyFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move { Ok(None) })
    }

    fn snapshot<'a>(&'a mut self) -> FamilyFuture<'a, FamilySnapshot, Self::Error> {
        let mut references = FamilyReferences::default();
        if self.created {
            let mut row = json!({"id": "c9"});
            row["source"] = json!(json!({
                "company_id": "co1", "created_by": "u1", "name": "Main",
                "base_currency": "THB", "accounting_basis": "IFRS",
                "status": "active", "version": 1,
            })
            .to_string());
            references.chart.push(row);
        }
        let state = FamilyState {
            configured: false,
            history: false,
            chart_id: None,
            context_key: "a".repeat(64),
        };
        Box::pin(async move { Ok(FamilySnapshot { references, state }) })
    }

    fn create<'a>(
        &'a mut self,
        _: PostingKind,
        _: &'a Value,
        _: &'a str,
    ) -> FamilyFuture<'a, String, Self::Error> {
        self.creates += 1;
        self.created = true;
        Box::pin(async move { Ok("c9".to_owned()) })
    }

    fn replay<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a str,
        _: &'a str,
        _: &'a Value,
    ) -> FamilyFuture<'a, Option<Value>, Self::Error> {
        Box::pin(async move { Ok(None) })
    }
}

#[tokio::test]
async fn family_prerequisite_port_writes_once_and_verifies() {
    let body = json!({
        "expectedVersion": 0,
        "contextKey": "a".repeat(64),
        "input": {"name": "Main", "baseCurrency": "THB", "accountingBasis": "IFRS"},
    });
    let mut repo = FamilyRepo::default();
    let result = create_prerequisite(PostingKind::Chart, &body, "cmd-1", "co1", "u1", &mut repo)
        .await
        .unwrap();
    assert_eq!(result, json!({"id": "c9"}));
    assert_eq!(repo.creates, 1);

    let mut bad = body.clone();
    bad["input"]["baseCurrency"] = json!("USD");
    let mut repo = FamilyRepo::default();
    let error = create_prerequisite(PostingKind::Chart, &bad, "cmd-1", "co1", "u1", &mut repo)
        .await
        .unwrap_err();
    assert_eq!(error.code, "VALIDATION_FAILED");
    assert_eq!(repo.creates, 0);
}

/// Minimal composition-shaped fake for existing-mapping confirmation.
#[derive(Default)]
struct ExistingRepo {
    commits: usize,
}

impl ExistingConfirmRepository for ExistingRepo {
    type Error = BusinessError;

    fn facts<'a>(&'a mut self) -> FamilyFuture<'a, ExistingConfirmFacts, Self::Error> {
        Box::pin(async move {
            Ok(ExistingConfirmFacts {
                schema_available: true,
                configuration_present: true,
                mapping_present: true,
                confirmation_present: false,
                initialized: false,
                prior_receipt: false,
                context_key: "b".repeat(64),
            })
        })
    }

    fn replay<'a>(
        &'a mut self,
        _: &'a str,
        _: &'a erpx_manufacturing_server::public::posting_setup_family::ExistingConfirmRequest,
    ) -> FamilyFuture<'a, Option<Value>, Self::Error> {
        Box::pin(async move { Ok(None) })
    }

    fn commit<'a>(
        &'a mut self,
        _: &'a erpx_manufacturing_server::public::posting_setup_family::ExistingConfirmRequest,
        _: &'a str,
    ) -> FamilyFuture<'a, Value, Self::Error> {
        self.commits += 1;
        Box::pin(
            async move { Ok(json!({"id": "co1", "status": "confirmed-existing", "version": 1})) },
        )
    }
}

#[tokio::test]
async fn existing_confirm_port_commits_and_verifies_shape() {
    let body = json!({
        "expectedVersion": 0,
        "contextKey": "b".repeat(64),
        "reason": "Reviewed mapping",
    });
    let mut repo = ExistingRepo::default();
    let result = confirm_existing(&body, "cmd-1", "co1", &mut repo)
        .await
        .unwrap();
    assert_eq!(
        result,
        json!({"id": "co1", "status": "confirmed-existing", "version": 1})
    );
    assert_eq!(repo.commits, 1);
    let _: FamilyRequest = FamilyRequest {
        kind: PostingKind::Rate,
        context_key: "a".repeat(64),
        input: json!({}),
    };
}
