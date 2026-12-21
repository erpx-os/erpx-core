//! Crate-pinned HTTP parity for the native Manufacturing production order
//! command route: `POST /production` with the retained order actions.
//! Pins the retained guards (registered host, exact origin, Idempotency-Key),
//! the discriminated-union schema validation, the `{data}` envelope at 200,
//! business-error mapping and the owner SQL constants.

use erpx_manufacturing_server::public::production_order_command::{
    ATTACHMENT_SETS_SQL, OPERATION_SQL, OrderCommand, ProductionOrderHttpBackend,
    ProductionOrderHttpFuture, ProductionOrderHttpRequest, ProductionOrderHttpTarget,
    REPORT_ACTOR_SQL, SCOPED_ORDER_SQL, SPECIFICATION_LINES_SQL, production_order_command_router,
};
use erpx_platform_runtime_server::public::http_support::{Router, serve};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::sync::Arc;

struct Probe {
    conflict_on_rework: bool,
}

impl ProductionOrderHttpBackend for Probe {
    fn change_order<'a>(
        &'a self,
        _: ProductionOrderHttpRequest<'a>,
        command: &'a OrderCommand,
        input: Value,
        key: &'a str,
    ) -> ProductionOrderHttpFuture<'a, Value> {
        let conflict = self.conflict_on_rework && command.action.as_str() == "rework";
        Box::pin(async move {
            if conflict {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "CONFLICT",
                    "Order changed. Reload and retry.",
                ));
            }
            Ok(json!({
                "action": command.action.as_str(),
                "operation": command.operation(),
                "key": key,
                "echoId": input.get("id").cloned().unwrap_or(Value::Null),
            }))
        })
    }
}

fn router() -> Router {
    production_order_command_router(vec![ProductionOrderHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(Probe {
            conflict_on_rework: true,
        }),
    }])
    .unwrap()
}

#[test]
fn owner_sql_is_pinned() {
    assert!(
        SCOPED_ORDER_SQL
            .contains("FROM manufacturing_orders o JOIN manufacturing_specifications s")
    );
    assert!(SCOPED_ORDER_SQL.contains("JOIN commerce_products p ON p.id=s.output_product_id"));
    assert!(SCOPED_ORDER_SQL.contains("p.tracking_mode output_tracking_mode"));
    assert!(SCOPED_ORDER_SQL.contains("WHERE o.id=$1 AND o.company_id=$2"));
    assert!(SCOPED_ORDER_SQL.contains("($3::text IS NULL OR o.branch_id=$3)"));
    assert!(SPECIFICATION_LINES_SQL.contains("FROM manufacturing_specification_lines l"));
    assert!(SPECIFICATION_LINES_SQL.contains("ORDER BY l.ordinal"));
    assert!(REPORT_ACTOR_SQL.contains("action='report' AND version=$2"));
    assert!(OPERATION_SQL.contains(
        "FROM manufacturing_specification_operations WHERE id=$1 AND specification_id=$2"
    ));
    assert!(ATTACHMENT_SETS_SQL.contains("FROM attachment_sets WHERE company_id=$1"));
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
const ORIGIN: &str = "Origin: https://acme.example.test\r\n";
const KEY: &str = "Idempotency-Key: order-key-1\r\n";

fn post(body: &str) -> String {
    format!(
        "POST /api/v1/holdings/acme/production HTTP/1.1\r\n{HOST}{ORIGIN}{KEY}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

const RESERVE_BODY: &str = "{\"id\":\"order-1\",\"action\":\"reserve\",\"expectedVersion\":2,\"expiresAt\":1900000000000,\"reason\":\"reserve materials for the run\"}";

#[tokio::test]
async fn valid_reserve_returns_200_data_envelope_with_key() {
    let (status, body, head) = call(router(), post(RESERVE_BODY)).await;
    assert_eq!(status, 200);
    assert_eq!(
        body,
        json!({"data": {"action": "reserve", "operation": "manufacturing.order.reserve", "key": "order-key-1", "echoId": "order-1"}})
    );
    assert!(
        head.to_lowercase()
            .contains("cache-control: private, no-store")
    );
}

#[tokio::test]
async fn post_without_idempotency_key_is_422() {
    let raw = format!(
        "POST /api/v1/holdings/acme/production HTTP/1.1\r\n{HOST}{ORIGIN}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{RESERVE_BODY}",
        RESERVE_BODY.len()
    );
    let (status, body, _) = call(router(), raw).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
}

#[tokio::test]
async fn post_with_foreign_origin_is_403() {
    let raw = post(RESERVE_BODY).replace(
        "Origin: https://acme.example.test",
        "Origin: https://evil.example.test",
    );
    let (status, body, _) = call(router(), raw).await;
    assert_eq!(status, 403);
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
}

#[tokio::test]
async fn absent_origin_is_allowed_like_the_retained_route() {
    let body = "{\"id\":\"order-1\",\"action\":\"rework\",\"expectedVersion\":2,\"reason\":\"send failed output back to work\"}";
    let raw = post(body).replace("Origin: https://acme.example.test\r\n", "");
    // Probe conflicts on rework, proving the request reached the backend.
    let (status, body, _) = call(router(), raw).await;
    assert_eq!(status, 409);
    assert_eq!(body["error"]["code"], "CONFLICT");
    assert_eq!(body["error"]["message"], "Order changed. Reload and retry.");
}

#[tokio::test]
async fn unregistered_host_is_404() {
    let raw = post(RESERVE_BODY).replace("Host: acme.example.test", "Host: attacker.example.test");
    let (status, body, _) = call(router(), raw).await;
    assert_eq!(status, 404);
    assert_eq!(body["error"]["code"], "NOT_FOUND");
}

#[tokio::test]
async fn schema_violations_are_422_with_the_slice_code() {
    for body in [
        "{\"id\":\"order-1\",\"action\":\"explode\",\"expectedVersion\":1,\"reason\":\"long enough reason\"}",
        "{\"id\":\"order-1\",\"action\":\"reserve\",\"expectedVersion\":0,\"expiresAt\":5,\"reason\":\"long enough reason\"}",
        "{\"id\":\"order-1\",\"action\":\"report\",\"expectedVersion\":1,\"reason\":\"long enough reason\",\"outputQuantity\":\"1.0001\",\"scrapQuantity\":\"0\",\"laborCost\":\"0\",\"overheadCost\":\"0\"}",
        "not-json",
    ] {
        let (status, parsed, _) = call(router(), post(body)).await;
        assert_eq!(status, 422, "{body}");
        assert_eq!(
            parsed["error"]["code"], "MANUFACTURING_ORDER_REQUEST_INVALID",
            "{body}"
        );
    }
}

#[tokio::test]
async fn get_on_the_command_route_is_405() {
    let raw =
        format!("GET /api/v1/holdings/acme/production HTTP/1.1\r\n{HOST}Connection: close\r\n\r\n");
    let (status, _, _) = call(router(), raw).await;
    assert_eq!(status, 405);
}

#[test]
fn duplicate_registered_targets_are_rejected() {
    let target = || ProductionOrderHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(Probe {
            conflict_on_rework: false,
        }),
    };
    assert!(production_order_command_router(vec![target(), target()]).is_err());
    assert!(
        production_order_command_router(vec![ProductionOrderHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "http://acme.example.test".into(),
            backend: Arc::new(Probe {
                conflict_on_rework: false
            }),
        }])
        .is_err()
    );
}
