use erpx_operations_server::public::field_policy::{field_create_is_native, field_only_policy};
use erpx_operations_server::public::native_r3_operations::{
    FieldOperationsPort, FieldRoutingPort, NativeR3OperationsTarget, UnboundFieldOperationsPort,
    browser_envelope, classify_routing, expected_receipt, get_field_fallback, merge_field_detail,
    native_r3_operations_http_router, receipt_matches,
};
use erpx_operations_server::public::operations_http::{
    OperationsHttpBackend, OperationsHttpCommand, OperationsHttpCommandRequest,
    OperationsHttpFuture, OperationsHttpReadKind, OperationsHttpReadRequest,
    OperationsHttpResponse,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, serve};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn route_of(input: &Value) -> String {
    format!("{:?}", classify_routing(input))
}

#[test]
fn string_id_lookups_win_over_create_shapes() {
    assert_eq!(
        route_of(&json!({"entity":"policy","id":"p1","sourceKinds":["field_service_order"]})),
        "LookupPolicy(\"p1\")"
    );
    assert_eq!(
        route_of(&json!({"entity":"exception","id":"e1","source":{"kind":"field_service_order"}})),
        "LookupException(\"e1\")"
    );
    assert_eq!(
        route_of(&json!({"entity":"policy","id":""})),
        "LookupPolicy(\"\")"
    );
    assert_eq!(
        route_of(&json!({"entity":"exception","id":7,"source":{"kind":"field_service_order"}})),
        "FieldCreate"
    );
    assert_eq!(
        route_of(&json!({"entity":"policy","id":null,"sourceKinds":["field_service_order"]})),
        "FieldCreate"
    );
}

#[test]
fn unknown_entities_and_misshaped_inputs_stay_with_operations() {
    for input in [
        json!({"entity":"routine","id":"r1"}),
        json!({"id":"p1"}),
        json!({"entity":7,"id":"p1"}),
        json!({"entity":"routine","sourceKinds":["field_service_order"]}),
        json!([]),
        json!("policy"),
        json!(7),
        Value::Null,
    ] {
        assert_eq!(route_of(&input), "Operations", "{input}");
    }
}

#[test]
fn policy_create_routes_field_when_kinds_contain_the_field_kind() {
    for input in [
        json!({"entity":"policy","sourceKinds":["field_service_order"]}),
        json!({"entity":"policy","sourceKinds":["field_service_order","field_service_order"]}),
        json!({"entity":"policy","sourceKinds":["staff_task","field_service_order"]}),
        json!({"entity":"policy","sourceKinds":[1,"field_service_order"]}),
    ] {
        assert_eq!(route_of(&input), "FieldCreate", "{input}");
    }
    for input in [
        json!({"entity":"policy","sourceKinds":[]}),
        json!({"entity":"policy","sourceKinds":["staff_task"]}),
        json!({"entity":"policy","sourceKinds":"field_service_order"}),
        json!({"entity":"policy","sourceKinds":[1,null]}),
        json!({"entity":"policy"}),
    ] {
        assert_eq!(route_of(&input), "Operations", "{input}");
    }
}

#[test]
fn exception_create_routes_field_only_on_exact_source_kind() {
    assert_eq!(
        route_of(&json!({"entity":"exception","source":{"kind":"field_service_order","id":"o1"}})),
        "FieldCreate"
    );
    for input in [
        json!({"entity":"exception","source":{"kind":"staff_task"}}),
        json!({"entity":"exception","source":{"kind":"Field_Service_Order"}}),
        json!({"entity":"exception","source":{"kind":7}}),
        json!({"entity":"exception","source":"field_service_order"}),
        json!({"entity":"exception","source":null}),
        json!({"entity":"exception"}),
    ] {
        assert_eq!(route_of(&input), "Operations", "{input}");
    }
}

#[test]
fn create_contains_field_but_update_requires_field_only() {
    let mixed = json!(["staff_task", "field_service_order"]);
    assert!(!field_only_policy(&mixed));
    assert!(field_create_is_native("policy", Some(&mixed), None));
    let duplicates = json!(["field_service_order", "field_service_order"]);
    assert!(field_only_policy(&duplicates));
    assert!(field_create_is_native("policy", Some(&duplicates), None));
    let staff_only = json!(["staff_task"]);
    assert!(!field_only_policy(&staff_only));
    assert!(!field_create_is_native("policy", Some(&staff_only), None));
    let mixed_null = json!(["field_service_order", null]);
    assert!(!field_only_policy(&mixed_null));
    assert!(field_create_is_native("policy", Some(&mixed_null), None));
    for kinds in [
        json!([]),
        Value::Null,
        json!("field_service_order"),
        json!([1]),
        json!([null]),
    ] {
        assert!(!field_only_policy(&kinds), "{kinds}");
        assert!(
            !field_create_is_native("policy", Some(&kinds), None),
            "{kinds}"
        );
    }
    assert!(!field_create_is_native(
        "policy",
        None,
        Some("field_service_order")
    ));
    assert!(!field_create_is_native(
        "policy",
        Some(&staff_only),
        Some("field_service_order")
    ));
}

#[test]
fn exception_create_routing_ignores_the_policy_kinds_input() {
    assert!(field_create_is_native(
        "exception",
        None,
        Some("field_service_order")
    ));
    assert!(!field_create_is_native(
        "exception",
        None,
        Some("staff_task")
    ));
    assert!(!field_create_is_native("exception", None, None));
    let field_only = json!(["field_service_order"]);
    assert!(!field_create_is_native(
        "exception",
        Some(&field_only),
        Some("staff_task")
    ));
    assert!(!field_create_is_native(
        "routine",
        Some(&field_only),
        Some("field_service_order")
    ));
}

#[test]
fn fallback_gate_requires_id_miss_and_field_module() {
    let modules = vec!["operations".to_owned(), "field_service".to_owned()];
    assert!(get_field_fallback(true, true, &modules));
    assert!(get_field_fallback(
        true,
        true,
        &["field_service".to_owned(), "field_service".to_owned()]
    ));
    assert!(!get_field_fallback(false, true, &modules));
    assert!(!get_field_fallback(true, false, &modules));
    assert!(!get_field_fallback(false, false, &modules));
    assert!(!get_field_fallback(true, true, &[]));
    assert!(!get_field_fallback(
        true,
        true,
        &["operations".to_owned(), "Field_Service".to_owned()]
    ));
}

#[test]
fn field_receipt_expectations_cover_creates_and_changes() {
    let draft = expected_receipt(
        &json!({"entity":"policy","area":"ops","name":"Queue","targetMinutes":30,"sourceKinds":["staff_task","field_service_order"]}),
        "k1",
    )
    .unwrap();
    assert_eq!(draft.id, "queue-policy-k1");
    assert_eq!(draft.statuses, ["draft"]);
    assert_eq!(draft.version, 1);
    let open = expected_receipt(
        &json!({"entity":"exception","source":{"kind":"field_service_order","id":"o1","version":2},"policyId":"p1","policyVersion":1,"ownerId":"u1","title":"Late visit","issue":"It is late"}),
        "k1",
    )
    .unwrap();
    assert_eq!(open.id, "operations-exception-k1");
    assert_eq!(open.statuses, ["open"]);
    assert_eq!(open.version, 1);
    let review = expected_receipt(
        &json!({"entity":"policy","id":"p1","action":"retire","expectedVersion":3,"reason":"because ready"}),
        "k1",
    )
    .unwrap();
    assert_eq!(review.id, "p1");
    assert_eq!(review.statuses, ["retired"]);
    assert_eq!(review.version, 4);
}

#[test]
fn malformed_commands_have_no_receipt_expectation() {
    for input in [
        json!({"entity":"policy","area":"ops","name":"Queue","targetMinutes":30,"sourceKinds":[]}),
        json!({"entity":"policy","area":"ops","name":"Queue","targetMinutes":30,"sourceKinds":["a","b","c","d","e","f","g","h"]}),
        json!({"entity":"policy","area":"ops","name":"Queue","targetMinutes":30,"sourceKinds":[1]}),
        json!({"entity":"policy","area":"ops","name":"Queue","targetMinutes":0,"sourceKinds":["staff_task"]}),
        json!({"entity":"policy","name":"Queue","targetMinutes":30,"sourceKinds":["staff_task"]}),
        json!({"entity":"exception","source":{"kind":"routine","id":"t1","version":1},"policyId":"p1","policyVersion":1,"ownerId":"u1","title":"Late task","issue":"It is late"}),
        json!({"entity":"exception","source":{"kind":"staff_task","id":"t1","version":1},"policyId":"p1","policyVersion":1,"ownerId":"u1","title":"ab","issue":"It is late"}),
        json!({"entity":"policy","id":"p1","action":"publish","expectedVersion":0,"reason":"because ready"}),
        json!({"entity":"policy","id":"p1","action":"publish","expectedVersion":1,"reason":"ab"}),
        json!({"entity":"exception","id":"e1","action":"bogus","expectedVersion":1,"reason":"valid reason"}),
        json!({"entity":"other"}),
        json!([]),
        Value::Null,
    ] {
        assert_eq!(expected_receipt(&input, "k1"), None, "{input}");
    }
}

#[test]
fn receipt_match_requires_the_exact_id_status_and_version() {
    let expectation = expected_receipt(
        &json!({"entity":"exception","id":"e1","action":"close","expectedVersion":1,"reason":"Done now"}),
        "k1",
    )
    .unwrap();
    assert!(receipt_matches(
        &expectation,
        &json!({"id":"e1","status":"closed","version":2})
    ));
    for reply in [
        json!({"id":"e1","status":"closed","version":2,"extra":1}),
        json!({"id":"e1","status":"closed","version":"2"}),
        json!({"id":"e1","status":"closed","version":3}),
        json!({"id":"e1","status":"Closed","version":2}),
        json!({"id":"e2","status":"closed","version":2}),
        json!({"id":"e1","version":2}),
        json!([]),
        json!("closed"),
        Value::Null,
    ] {
        assert!(!receipt_matches(&expectation, &reply), "{reply}");
    }
}

#[test]
fn merge_grafts_field_source_and_rejects_incomplete_details() {
    let merged = merge_field_detail(
        json!({"exceptions":[],"actorId":"u1","row":{"id":"stale"},"extra":1}),
        &json!({"row":{"id":"e1","title":"Visit"},"source":{"kind":"field_service_order"},"history":[{"id":"h1"}],"canWrite":true,"canReview":false}),
    )
    .unwrap();
    assert_eq!(
        merged,
        json!({"exceptions":[],"actorId":"u1","extra":1,"row":{"id":"e1","title":"Visit","source":{"kind":"field_service_order"}},"history":[{"id":"h1"}],"canWrite":true,"canReview":false})
    );
    let workspace = json!({"exceptions":[],"actorId":"u1"});
    for detail in [
        json!([]),
        json!({"source":{},"history":[],"canWrite":true,"canReview":false}),
        json!({"row":1,"source":{},"history":[],"canWrite":true,"canReview":false}),
        json!({"row":{"id":"e1"},"history":[],"canWrite":true,"canReview":false}),
        json!({"row":{"id":"e1"},"source":{},"canWrite":true,"canReview":false}),
        json!({"row":{"id":"e1"},"source":{},"history":[],"canReview":false}),
        json!({"row":{"id":"e1"},"source":{},"history":[],"canWrite":true}),
    ] {
        assert_eq!(
            merge_field_detail(workspace.clone(), &detail),
            None,
            "{detail}"
        );
    }
    assert_eq!(
        merge_field_detail(
            json!([]),
            &json!({"row":{"id":"e1"},"source":{},"history":[],"canWrite":true,"canReview":false})
        ),
        None
    );
}

#[test]
fn browser_envelope_carries_only_data_at_the_top_level() {
    let enveloped = browser_envelope(json!({"row":{"id":"e1"},"context":{"userId":"u1"}}));
    let object = enveloped.as_object().unwrap();
    assert_eq!(object.len(), 1);
    assert_eq!(
        enveloped,
        json!({"data":{"row":{"id":"e1"},"context":{"userId":"u1"}}})
    );
}

type Probe = Arc<Mutex<Vec<String>>>;

fn probe_new() -> Probe {
    Arc::new(Mutex::new(Vec::new()))
}

fn record(probe: &Probe, label: String) {
    probe.lock().unwrap().push(label);
}

fn seen(probe: &Probe) -> Vec<String> {
    probe.lock().unwrap().clone()
}

fn has(seen: &[String], label: &str) -> bool {
    seen.iter().any(|value| value == label)
}

fn has_prefix(seen: &[String], prefix: &str) -> bool {
    seen.iter().any(|value| value.starts_with(prefix))
}

struct FakeOps {
    probe: Probe,
}

impl OperationsHttpBackend for FakeOps {
    fn read<'a>(
        &'a self,
        request: OperationsHttpReadRequest<'a>,
    ) -> OperationsHttpFuture<'a, OperationsHttpResponse> {
        Box::pin(async move {
            match request.kind {
                OperationsHttpReadKind::Workspace => {
                    record(&self.probe, "workspace".to_owned());
                    Ok(OperationsHttpResponse {
                        data: json!({"exceptions": [], "actorId": "user-1"}),
                        context: json!({"userId": "user-1"}),
                    })
                }
                OperationsHttpReadKind::Detail(id) => {
                    record(&self.probe, format!("detail:{id}"));
                    if id == "field-1" || id == "missing-1" {
                        return Err(BusinessError::new(
                            FailureKind::NotFound,
                            "OPERATIONS_NOT_FOUND",
                            "gone",
                        ));
                    }
                    Ok(OperationsHttpResponse {
                        data: json!({"row": {"id": id}}),
                        context: json!({"userId": "user-1"}),
                    })
                }
            }
        })
    }

    fn command<'a>(
        &'a self,
        request: OperationsHttpCommandRequest<'a>,
    ) -> OperationsHttpFuture<'a, OperationsHttpResponse> {
        Box::pin(async move {
            let label = match &request.command {
                OperationsHttpCommand::OpenException(_) => "open-exception",
                OperationsHttpCommand::ChangeException(cmd) => {
                    record(&self.probe, format!("change-exception:{}", cmd.id));
                    return Ok(OperationsHttpResponse {
                        data: json!({"id": cmd.id, "status": "closed", "version": 2}),
                        context: json!({"userId": "user-1"}),
                    });
                }
                OperationsHttpCommand::DraftPolicy(_) => "draft-policy",
                OperationsHttpCommand::ReviewPolicy(_) => "review-policy",
            };
            record(&self.probe, label.to_owned());
            Ok(OperationsHttpResponse {
                data: json!({"id": "x-1", "status": "open", "version": 1}),
                context: json!({"userId": "user-1"}),
            })
        })
    }
}

struct FakeRouting;

impl FieldRoutingPort for FakeRouting {
    fn exception_is_field<'a>(
        &'a self,
        id: &'a str,
        _company_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<bool, BusinessError>> + Send + 'a>> {
        Box::pin(async move { Ok(id == "field-1") })
    }

    fn policy_is_field<'a>(
        &'a self,
        id: &'a str,
        _company_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<bool, BusinessError>> + Send + 'a>> {
        Box::pin(async move { Ok(id == "field-pol-1") })
    }
}

struct FakeField {
    probe: Probe,
    bad_receipt: bool,
}

impl FieldOperationsPort for FakeField {
    fn fallback_detail<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _holding_slug: &'a str,
        _company_id: &'a str,
        id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Option<Value>, BusinessError>> + Send + 'a>> {
        Box::pin(async move {
            record(&self.probe, format!("field-fallback:{id}"));
            if id != "field-1" {
                return Ok(None);
            }
            Ok(merge_field_detail(
                json!({"exceptions": [], "actorId": "user-1"}),
                &json!({
                    "row": {"id": "field-1"},
                    "source": {"kind": "field_service_order"},
                    "history": [],
                    "canWrite": true,
                    "canReview": false,
                }),
            ))
        })
    }

    fn command<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _holding_slug: &'a str,
        _company_id: &'a str,
        body: &'a str,
        key: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Value, BusinessError>> + Send + 'a>> {
        Box::pin(async move {
            record(&self.probe, format!("field-command:{body}"));
            let input: Value = serde_json::from_str(body).expect("json");
            let expectation = expected_receipt(&input, key).expect("expectation");
            let version = if self.bad_receipt {
                expectation.version + 1
            } else {
                expectation.version
            };
            Ok(json!({
                "id": expectation.id,
                "status": expectation.statuses[0],
                "version": version,
            }))
        })
    }
}

fn target(probe: Probe, field: Arc<dyn FieldOperationsPort>) -> NativeR3OperationsTarget {
    NativeR3OperationsTarget {
        host: "acme.example.test".to_owned(),
        holding_slug: "acme".to_owned(),
        origin: "https://acme.example.test".to_owned(),
        company_id: "company-1".to_owned(),
        operations: Arc::new(FakeOps { probe }),
        routing: Arc::new(FakeRouting),
        field,
    }
}

async fn roundtrip(addr: std::net::SocketAddr, raw: String) -> (u16, String) {
    let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
    stream.write_all(raw.as_bytes()).await.expect("write");
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.expect("read");
    let text = String::from_utf8_lossy(&bytes).to_string();
    let status = text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse().ok())
        .expect("status line");
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
    (status, body)
}

fn post(path: &str, body: &str, origin: bool, key: bool) -> String {
    let mut head = format!(
        "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-context-company: company-1\r\n"
    );
    if origin {
        head.push_str("Origin: https://acme.example.test\r\n");
    }
    if key {
        head.push_str("Idempotency-Key: key-one-1\r\n");
    }
    head.push_str(&format!(
        "Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    ));
    head
}

fn get(path: &str) -> String {
    format!(
        "GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-context-company: company-1\r\nConnection: close\r\n\r\n"
    )
}

#[tokio::test]
async fn router_dispatches_each_routing_class_to_its_owner() {
    let probe = probe_new();
    let field_probe = probe_new();
    let router = native_r3_operations_http_router(vec![target(
        probe.clone(),
        Arc::new(FakeField {
            probe: field_probe.clone(),
            bad_receipt: false,
        }),
    )])
    .expect("router");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let path = "/api/v1/holdings/acme/operations";

    let (status, body) = roundtrip(
        addr,
        post(
            path,
            r#"{"entity":"policy","area":"ops","name":"Queue","targetMinutes":30,"sourceKinds":["staff_task"]}"#,
            true,
            true,
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(has(&seen(&probe), "draft-policy"), "{:?}", seen(&probe));
    assert!(
        !has_prefix(&seen(&field_probe), "field-command:"),
        "{:?}",
        seen(&field_probe)
    );

    let (status, body) = roundtrip(
        addr,
        post(
            path,
            r#"{"entity":"policy","area":"ops","name":"Queue","targetMinutes":30,"sourceKinds":["staff_task","field_service_order"]}"#,
            true,
            true,
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("queue-policy-key-one-1"), "{body}");
    assert!(
        has_prefix(&seen(&field_probe), "field-command:"),
        "{:?}",
        seen(&field_probe)
    );

    let (status, body) = roundtrip(
        addr,
        post(
            path,
            r#"{"entity":"exception","source":{"kind":"staff_task","id":"task-1","version":1},"policyId":"pol-1","policyVersion":1,"ownerId":"user-1","title":"Late task","issue":"It is late"}"#,
            true,
            true,
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(has(&seen(&probe), "open-exception"), "{:?}", seen(&probe));

    let (status, body) = roundtrip(
        addr,
        post(
            path,
            r#"{"entity":"exception","source":{"kind":"field_service_order","id":"order-1","version":1},"policyId":"pol-1","policyVersion":1,"ownerId":"user-1","title":"Late visit","issue":"It is late"}"#,
            true,
            true,
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("operations-exception-key-one-1"), "{body}");

    let (status, body) = roundtrip(
        addr,
        post(
            path,
            r#"{"entity":"exception","id":"ops-1","action":"close","expectedVersion":1,"reason":"Done now"}"#,
            true,
            true,
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"status\":\"closed\""), "{body}");
    assert!(
        has(&seen(&probe), "change-exception:ops-1"),
        "{:?}",
        seen(&probe)
    );

    let (status, body) = roundtrip(
        addr,
        post(
            path,
            r#"{"entity":"exception","id":"field-1","action":"close","expectedVersion":1,"reason":"Done now"}"#,
            true,
            true,
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"id\":\"field-1\""), "{body}");

    let (status, body) = roundtrip(
        addr,
        post(
            path,
            r#"{"entity":"policy","id":"field-pol-1","action":"publish","expectedVersion":2,"reason":"because ready"}"#,
            true,
            true,
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"status\":\"published\""), "{body}");
    assert!(body.contains("field-pol-1"), "{body}");

    let (status, body) = roundtrip(
        addr,
        post(
            path,
            r#"{"entity":"policy","id":"ops-pol-1","action":"publish","expectedVersion":2,"reason":"because ready"}"#,
            true,
            true,
        ),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(has(&seen(&probe), "review-policy"), "{:?}", seen(&probe));

    let field_commands_before = seen(&field_probe)
        .iter()
        .filter(|label| label.starts_with("field-command:"))
        .count();
    let (status, body) = roundtrip(
        addr,
        post(
            path,
            r#"{"entity":"exception","id":"field-1","action":"close","expectedVersion":1,"reason":"Done now"}"#,
            false,
            true,
        ),
    )
    .await;
    assert_eq!(status, 403, "{body}");
    assert!(body.contains("ORIGIN_FORBIDDEN"), "{body}");
    assert_eq!(
        seen(&field_probe)
            .iter()
            .filter(|label| label.starts_with("field-command:"))
            .count(),
        field_commands_before
    );

    let (status, body) = roundtrip(addr, get(path)).await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"actorId\""), "{body}");
    assert!(!body.contains("userId"), "{body}");
    assert!(has(&seen(&probe), "workspace"), "{:?}", seen(&probe));

    let (status, body) = roundtrip(addr, get(&format!("{path}?id=ops-1"))).await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("ops-1"), "{body}");
    assert!(has(&seen(&probe), "detail:ops-1"), "{:?}", seen(&probe));

    let (status, body) = roundtrip(addr, get(&format!("{path}?id=field-1"))).await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("field_service_order"), "{body}");
    assert!(body.contains("\"canWrite\":true"), "{body}");
    assert!(
        has(&seen(&field_probe), "field-fallback:field-1"),
        "{:?}",
        seen(&field_probe)
    );

    let (status, body) = roundtrip(addr, get(&format!("{path}?id=missing-1"))).await;
    assert_eq!(status, 404, "{body}");
    assert!(
        body.contains("Operations exception not found in this scope."),
        "{body}"
    );
    assert!(
        has(&seen(&field_probe), "field-fallback:missing-1"),
        "{:?}",
        seen(&field_probe)
    );

    let bad_origin = "POST /api/v1/holdings/acme/operations HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-context-company: company-1\r\nOrigin: https://other.example.test\r\nIdempotency-Key: key-one-1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
    let (status, body) = roundtrip(addr, bad_origin.to_owned()).await;
    assert_eq!(status, 403, "{body}");
    assert!(body.contains("ORIGIN_FORBIDDEN"), "{body}");

    let (status, body) = roundtrip(addr, post(path, "{}", true, false)).await;
    assert_eq!(status, 422, "{body}");
    assert!(body.contains("COMMAND_KEY_REQUIRED"), "{body}");

    let (status, body) = roundtrip(addr, post(path, "not-json", true, true)).await;
    assert_eq!(status, 422, "{body}");
    assert!(body.contains("INVALID_JSON"), "{body}");

    let (status, body) = roundtrip(addr, post(path, r#"{"entity":"other"}"#, true, true)).await;
    assert_eq!(status, 422, "{body}");
    assert!(body.contains("OPERATIONS_ENTITY_REQUIRED"), "{body}");

    let (status, body) = roundtrip(
        addr,
        post(
            &format!("{path}?id=ops-1"),
            r#"{"entity":"exception","id":"ops-1","action":"close","expectedVersion":1,"reason":"Done now"}"#,
            true,
            true,
        ),
    )
    .await;
    assert_eq!(status, 422, "{body}");
    assert!(body.contains("OPERATIONS_REQUEST_INVALID"), "{body}");

    server.abort();
}

#[tokio::test]
async fn unbound_field_port_and_bad_receipt_fail_closed() {
    let probe = probe_new();
    let router = native_r3_operations_http_router(vec![target(
        probe.clone(),
        Arc::new(UnboundFieldOperationsPort),
    )])
    .expect("router");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let (status, body) = roundtrip(
        addr,
        post(
            "/api/v1/holdings/acme/operations",
            r#"{"entity":"policy","area":"ops","name":"Queue","targetMinutes":30,"sourceKinds":["field_service_order"]}"#,
            true,
            true,
        ),
    )
    .await;
    assert_eq!(status, 503, "{body}");
    assert!(
        body.contains("NATIVE_FIELD_OPERATIONS_UNAVAILABLE"),
        "{body}"
    );
    assert!(!has(&seen(&probe), "draft-policy"), "{:?}", seen(&probe));
    server.abort();

    let probe = probe_new();
    let router = native_r3_operations_http_router(vec![target(
        probe.clone(),
        Arc::new(FakeField {
            probe: probe_new(),
            bad_receipt: true,
        }),
    )])
    .expect("router");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });
    let (status, body) = roundtrip(
        addr,
        post(
            "/api/v1/holdings/acme/operations",
            r#"{"entity":"exception","id":"field-1","action":"close","expectedVersion":1,"reason":"Done now"}"#,
            true,
            true,
        ),
    )
    .await;
    assert_eq!(status, 503, "{body}");
    assert!(
        body.contains("NATIVE_FIELD_OPERATIONS_RESPONSE_INVALID"),
        "{body}"
    );
    assert!(
        !has(&seen(&probe), "change-exception:field-1"),
        "{:?}",
        seen(&probe)
    );
    server.abort();
}

#[tokio::test]
async fn unbound_field_port_direct_calls_fail_closed() {
    let port = UnboundFieldOperationsPort;
    let headers = HeaderMap::new();
    let command_error = port
        .command(&headers, "acme", "company-1", "{}", "key-1")
        .await
        .unwrap_err();
    assert_eq!(command_error.code, "NATIVE_FIELD_OPERATIONS_UNAVAILABLE");
    let fallback_error = port
        .fallback_detail(&headers, "acme", "company-1", "field-1")
        .await
        .unwrap_err();
    assert_eq!(fallback_error.code, "NATIVE_FIELD_OPERATIONS_UNAVAILABLE");
}
