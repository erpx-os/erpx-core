//! Crate-pinned HTTP parity for the native R3 posting-setup routes:
//! `GET|POST /production/posting-setup` and
//! `GET /production/posting-setup/prerequisites` (the previously orphaned
//! slices). Pins the retained guards (registered host, exact origin,
//! Idempotency-Key, 201 create) and the owner SQL constants.

use erpx_manufacturing_server::public::native_r3_posting_prereq::{
    PERIODS_SQL, PrereqHttpBackend, PrereqHttpFuture, PrereqHttpRequest, PrereqHttpTarget,
    RATES_SQL, prerequisites_router,
};
use erpx_manufacturing_server::public::native_r3_posting_setup::{
    POSTING_SETUP_SQL, PostingSetupHttpBackend, PostingSetupHttpFuture, PostingSetupHttpRequest,
    PostingSetupHttpTarget, posting_setup_router,
};
use erpx_platform_runtime_server::public::http_support::{Router, serve};
use serde_json::{Value, json};
use std::sync::Arc;

struct Probe;

impl PostingSetupHttpBackend for Probe {
    fn read<'a>(&'a self, _: PostingSetupHttpRequest<'a>) -> PostingSetupHttpFuture<'a, Value> {
        Box::pin(async { Ok(json!({"configuration": null, "charts": [], "accounts": []})) })
    }
    fn initialize<'a>(
        &'a self,
        _: PostingSetupHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> PostingSetupHttpFuture<'a, Value> {
        Box::pin(async move { Ok(json!({"echo": input, "key": key})) })
    }
}

impl PrereqHttpBackend for Probe {
    fn prerequisites<'a>(&'a self, _: PrereqHttpRequest<'a>) -> PrereqHttpFuture<'a, Value> {
        Box::pin(async { Ok(json!({"charts": [], "accounts": [], "periods": [], "rates": []})) })
    }
}

fn setup_router() -> Router {
    posting_setup_router(vec![PostingSetupHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(Probe),
    }])
    .unwrap()
}

fn prereq_router() -> Router {
    prerequisites_router(vec![PrereqHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        backend: Arc::new(Probe),
    }])
    .unwrap()
}

#[test]
fn owner_sql_is_pinned() {
    assert!(POSTING_SETUP_SQL.contains("FROM commerce_settings"));
    assert!(POSTING_SETUP_SQL.contains("status='active' AND base_currency='THB'"));
    assert!(PERIODS_SQL.contains("FROM finance_periods p WHERE p.company_id=$1"));
    assert!(PERIODS_SQL.contains("p.close_version,to_jsonb(p)::text source"));
    assert!(RATES_SQL.contains("FROM company_fx_rates r WHERE r.company_id=$1"));
    assert!(RATES_SQL.contains("r.currency_per_usd::text currency_per_usd"));
}

async fn call(router: Router, raw: String) -> (u16, Value, String) {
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
    (
        status,
        serde_json::from_str(body).unwrap_or(Value::Null),
        text,
    )
}

const HOST: &str = "Host: acme.example.test\r\n";

#[tokio::test]
async fn get_posting_setup_returns_exact_data_envelope() {
    let raw = format!(
        "GET /api/v1/holdings/acme/production/posting-setup HTTP/1.1\r\n{HOST}Connection: close\r\n\r\n"
    );
    let (status, body, head) = call(setup_router(), raw).await;
    assert_eq!(status, 200);
    assert_eq!(
        body,
        json!({"data": {"configuration": null, "charts": [], "accounts": []}})
    );
    assert!(
        head.to_lowercase()
            .contains("cache-control: private, no-store")
    );
}

#[tokio::test]
async fn get_prerequisites_returns_exact_data_envelope() {
    let raw = format!(
        "GET /api/v1/holdings/acme/production/posting-setup/prerequisites HTTP/1.1\r\n{HOST}Connection: close\r\n\r\n"
    );
    let (status, body, _) = call(prereq_router(), raw).await;
    assert_eq!(status, 200);
    assert_eq!(
        body,
        json!({"data": {"charts": [], "accounts": [], "periods": [], "rates": []}})
    );
}

#[tokio::test]
async fn post_without_idempotency_key_is_422() {
    let body = "{\"chartId\":\"c1\"}";
    let raw = format!(
        "POST /api/v1/holdings/acme/production/posting-setup HTTP/1.1\r\n{HOST}Origin: https://acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let (status, body, _) = call(setup_router(), raw).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
}

#[tokio::test]
async fn post_with_foreign_origin_is_403() {
    let body = "{\"chartId\":\"c1\"}";
    let raw = format!(
        "POST /api/v1/holdings/acme/production/posting-setup HTTP/1.1\r\n{HOST}Origin: https://evil.example.test\r\nIdempotency-Key: k1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let (status, body, _) = call(setup_router(), raw).await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
}

#[tokio::test]
async fn post_initialize_returns_201_with_key() {
    let body = "{\"chartId\":\"c1\"}";
    let raw = format!(
        "POST /api/v1/holdings/acme/production/posting-setup HTTP/1.1\r\n{HOST}Origin: https://acme.example.test\r\nIdempotency-Key: setup-key-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let (status, body, _) = call(setup_router(), raw).await;
    assert_eq!(status, 201);
    assert_eq!(body["data"]["key"], "setup-key-1");
    assert_eq!(body["data"]["echo"]["chartId"], "c1");
}

#[tokio::test]
async fn unregistered_host_is_404_and_query_is_422() {
    let raw = "GET /api/v1/holdings/acme/production/posting-setup HTTP/1.1\r\nHost: attacker.example.test\r\nConnection: close\r\n\r\n".to_owned();
    let (status, body, _) = call(setup_router(), raw).await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "NOT_FOUND");

    let raw = format!(
        "GET /api/v1/holdings/acme/production/posting-setup?x=1 HTTP/1.1\r\n{HOST}Connection: close\r\n\r\n"
    );
    let (status, body, _) = call(setup_router(), raw).await;
    assert_eq!(status, 422);
    assert_eq!(
        body["error"]["code"],
        "MANUFACTURING_POSTING_REQUEST_INVALID"
    );
}

#[test]
fn duplicate_registered_targets_are_rejected() {
    let dup = || PostingSetupHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(Probe),
    };
    assert!(posting_setup_router(vec![dup(), dup()]).is_err());
    assert!(prerequisites_router(vec![]).is_err());
}
