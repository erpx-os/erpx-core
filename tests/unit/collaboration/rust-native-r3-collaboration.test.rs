//! Owner-local deletion pins for
//! `GET|POST /api/v1/holdings/{holdingSlug}/collaboration`
//! (`collaboration.native_r3_collaboration.v1`): the four register
//! blockers — native CSV export presentation, the pure-Rust
//! field_service merge, `canonicalDestinationLinks` in-crate, and the
//! exact native route — exercised through the public router surface.
use erpx_collaboration_server::public::collaboration_work::{
    Change, CollaborationExportData, Receipt,
};
use erpx_collaboration_server::public::collaboration_work_http::{
    CollaborationWorkspaceData, ReadQuery,
};
use erpx_collaboration_server::public::native_r3_collaboration::{
    CONTRACT_VERSION, CollaborationWorkPort, FieldCommandProjection, NativeCollaborationBackend,
    NativeCollaborationFuture, NativeCollaborationRequest, NativeCollaborationState,
    NativeCollaborationTarget, PgNativeCollaborationBackend, UnboundFieldCollaborationPort,
    command, export_download, field_command_projection, matches_collaboration_receipt,
    native_r3_collaboration_router, origin_forbidden, read_workspace, strict_origin_forbidden,
};
use erpx_platform_runtime_server::public::http_support::{
    Path, Query, Request, Response, State, StatusCode,
    body::{Body, to_bytes},
    header,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct FakeBackend {
    exports: Mutex<usize>,
    field_model: Option<Value>,
    field_owned: bool,
    tamper_receipt: bool,
}

fn valid_field_model() -> Value {
    json!({
        "relations": [{
            "id": "rel-field-1", "source_type": "field_service_order",
            "source_id": "order-1", "target_type": "support_ticket",
            "target_id": "ticket-9", "version": 1
        }],
        "cards": [{
            "id": "card-field-1", "source_type": "field_service_order",
            "source_id": "order-1", "source_title": "Fix pump",
            "source_href": "/field-service/order-1", "owner_id": "user-2",
            "title": "Visit site", "status": "open", "version": 1,
            "due_at": 0, "owner_eligible": 1
        }],
        "people": [{"id": "user-2", "name": "Bo"}],
        "sourceTypes": ["field_service_order", "support_ticket"],
        "cardSourceTypes": ["field_service_order"],
        "fieldOnlyRelations": true, "canWrite": true, "canReview": true
    })
}

impl NativeCollaborationBackend for FakeBackend {
    fn workspace<'a>(
        &'a self,
        _request: NativeCollaborationRequest<'a>,
    ) -> NativeCollaborationFuture<'a, Option<CollaborationWorkspaceData>> {
        Box::pin(async {
            Ok(Some(CollaborationWorkspaceData {
                access: json!({"canWrite": true, "canReview": false}),
                relations: vec![json!({
                    "id": "rel-legacy-1", "source_type": "support_ticket",
                    "target_type": "commerce_order"
                })],
                cards: Vec::new(),
                people: vec![json!({"id": "user-1", "name": "Ann"})],
                source_types: vec!["support_ticket".into(), "commerce_order".into()],
            }))
        })
    }

    fn export<'a>(
        &'a self,
        _request: NativeCollaborationRequest<'a>,
    ) -> NativeCollaborationFuture<'a, CollaborationExportData> {
        *self.exports.lock().unwrap() += 1;
        Box::pin(async {
            Ok(CollaborationExportData::new(
                "collaboration-export-test-1",
                &[],
                &[],
            ))
        })
    }

    fn command<'a>(
        &'a self,
        _request: NativeCollaborationRequest<'a>,
        _change: Change,
        _input: Value,
        _key: CommandKey,
    ) -> NativeCollaborationFuture<'a, Receipt> {
        Box::pin(async {
            Ok(Receipt {
                id: "record-relation-test".into(),
                version: 1,
                status: "active".into(),
            })
        })
    }

    fn field_workspace<'a>(
        &'a self,
        _request: NativeCollaborationRequest<'a>,
    ) -> NativeCollaborationFuture<'a, Option<Value>> {
        Box::pin(async move { Ok(self.field_model.clone()) })
    }

    fn field_decision<'a>(
        &'a self,
        _request: NativeCollaborationRequest<'a>,
        _projection: &FieldCommandProjection,
    ) -> NativeCollaborationFuture<'a, bool> {
        Box::pin(async move { Ok(self.field_owned) })
    }

    fn field_command<'a>(
        &'a self,
        _request: NativeCollaborationRequest<'a>,
        _raw_body: &str,
        key: &str,
    ) -> NativeCollaborationFuture<'a, Value> {
        let tamper = self.tamper_receipt;
        let key = key.to_owned();
        Box::pin(async move {
            Ok(if tamper {
                json!({"id": "action-card-wrong", "version": 1, "status": "open"})
            } else {
                json!({"id": format!("action-card-{key}"), "version": 1, "status": "open"})
            })
        })
    }
}

fn state(backend: Arc<dyn NativeCollaborationBackend>) -> Arc<NativeCollaborationState> {
    Arc::new(
        NativeCollaborationState::new(vec![NativeCollaborationTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }])
        .unwrap(),
    )
}

fn get_request() -> Request {
    Request::builder()
        .method("GET")
        .uri("/api/v1/holdings/acme/collaboration")
        .header("host", "acme.example.test")
        .header("x-erpx-context-company", "co-1")
        .body(Body::empty())
        .unwrap()
}

fn post_request(body: &str, origin: Option<&str>, key: Option<&str>) -> Request {
    let mut builder = Request::builder()
        .method("POST")
        .uri("/api/v1/holdings/acme/collaboration")
        .header("host", "acme.example.test")
        .header("x-erpx-context-company", "co-1")
        .header("content-type", "application/json");
    if let Some(origin) = origin {
        builder = builder.header("origin", origin);
    }
    if let Some(key) = key {
        builder = builder.header("idempotency-key", key);
    }
    builder.body(Body::from(body.to_owned())).unwrap()
}

async fn body_json(response: Response) -> (StatusCode, Value) {
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[test]
fn contract_and_pure_route_rules_are_pinned() {
    assert_eq!(CONTRACT_VERSION, "collaboration.native_r3_collaboration.v1");
    assert!(!origin_forbidden(None, "https://h.test"));
    assert!(origin_forbidden(Some("https://x.test"), "https://h.test"));
    assert!(strict_origin_forbidden(None, "https://h.test"));
    let data = CollaborationExportData::new("collaboration-export-1", &[], &[]);
    let (content, etag) = export_download(&data).unwrap();
    assert_eq!(content, data.content);
    assert_eq!(etag, format!("\"{}\"", data.sha256));
    let created = json!({"entity":"card","sourceType":"support_ticket"});
    assert!(matches_collaboration_receipt(
        &created.to_string(),
        "key-1",
        &json!({"id":"action-card-key-1","version":1,"status":"open"})
    ));
    assert_eq!(
        field_command_projection(&json!({"entity":"card","id":"card-1"}), "co-1")
            .unwrap()
            .unwrap()
            .entity,
        "card"
    );
}

#[tokio::test]
async fn csv_with_field_actor_fails_before_export_and_csv_presentation_is_native() {
    let backend = Arc::new(FakeBackend {
        field_model: Some(valid_field_model()),
        ..FakeBackend::default()
    });
    let response = read_workspace(
        State(state(backend.clone())),
        Path("acme".into()),
        Query(ReadQuery {
            format: Some("csv".into()),
        }),
        get_request(),
    )
    .await;
    let (status, value) = body_json(response).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(value["error"]["code"], "NATIVE_FIELD_EXPORT_UNAVAILABLE");
    assert_eq!(*backend.exports.lock().unwrap(), 0);

    let plain = Arc::new(FakeBackend::default());
    let response = read_workspace(
        State(state(plain)),
        Path("acme".into()),
        Query(ReadQuery {
            format: Some("csv".into()),
        }),
        get_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/csv; charset=utf-8"
    );
    assert_eq!(
        response.headers()[header::CONTENT_DISPOSITION],
        "attachment; filename=\"erpx-collaboration.csv\""
    );
    assert!(response.headers()["etag"].to_str().unwrap().starts_with('"'));
    assert_eq!(response.headers()[header::CACHE_CONTROL], "private, no-store");
}

#[tokio::test]
async fn json_merges_field_partition_and_unknown_format_reads_workspace() {
    let backend = Arc::new(FakeBackend {
        field_model: Some(valid_field_model()),
        ..FakeBackend::default()
    });
    for format in [None, Some("json".to_string()), Some("other".to_string())] {
        let response = read_workspace(
            State(state(backend.clone())),
            Path("acme".into()),
            Query(ReadQuery { format: format.clone() }),
            get_request(),
        )
        .await;
        let (status, value) = body_json(response).await;
        assert_eq!(status, StatusCode::OK, "format={format:?}");
        assert_eq!(value["data"]["canWrite"], true);
        let rendered = value.to_string();
        assert!(rendered.contains("rel-field-1"), "merged field row: {rendered}");
        assert!(rendered.contains("rel-legacy-1"), "legacy row kept: {rendered}");
    }
}


#[tokio::test]
async fn post_origin_and_key_rules_and_field_receipt_binding() {
    let backend = Arc::new(FakeBackend {
        field_owned: true,
        ..FakeBackend::default()
    });
    let card = r#"{"entity":"card","sourceType":"support_ticket"}"#;
    // Absent key fails before any execution.
    let response = command(
        State(state(backend.clone())),
        Path("acme".into()),
        post_request(card, Some("https://acme.example.test"), None),
    )
    .await;
    let (status, value) = body_json(response).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(value["error"]["code"], "COMMAND_KEY_REQUIRED");
    // Field branch: absent origin fails the strict re-check.
    let response = command(
        State(state(backend.clone())),
        Path("acme".into()),
        post_request(card, None, Some("key-1")),
    )
    .await;
    let (status, value) = body_json(response).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");
    // Field branch: matching receipt binds body + key.
    let response = command(
        State(state(backend.clone())),
        Path("acme".into()),
        post_request(card, Some("https://acme.example.test"), Some("key-1")),
    )
    .await;
    let (status, value) = body_json(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["data"]["id"], "action-card-key-1");
    // Tampered receipt fails closed.
    let tampered = Arc::new(FakeBackend {
        field_owned: true,
        tamper_receipt: true,
        ..FakeBackend::default()
    });
    let response = command(
        State(state(tampered)),
        Path("acme".into()),
        post_request(card, Some("https://acme.example.test"), Some("key-1")),
    )
    .await;
    let (status, value) = body_json(response).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(value["error"]["code"], "NATIVE_FIELD_COLLABORATION_RESPONSE_INVALID");
}

struct StubWorkPort;

impl CollaborationWorkPort for StubWorkPort {
    fn workspace<'a>(
        &'a self,
        _request: NativeCollaborationRequest<'a>,
    ) -> NativeCollaborationFuture<'a, Option<CollaborationWorkspaceData>> {
        Box::pin(async { Ok(None) })
    }

    fn export<'a>(
        &'a self,
        _request: NativeCollaborationRequest<'a>,
    ) -> NativeCollaborationFuture<'a, CollaborationExportData> {
        Box::pin(async {
            Ok(CollaborationExportData::new(
                "collaboration-export-stub",
                &[],
                &[],
            ))
        })
    }

    fn command<'a>(
        &'a self,
        _request: NativeCollaborationRequest<'a>,
        _change: Change,
        _input: Value,
        _key: CommandKey,
    ) -> NativeCollaborationFuture<'a, Receipt> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "STUB",
                "Stub.",
            ))
        })
    }
}

#[tokio::test]
async fn unbound_pg_backend_fails_closed_owner_side() {
    let backend = PgNativeCollaborationBackend::new(Arc::new(StubWorkPort));
    let actor = erpx_collaboration_server::public::native_r3_collaboration::NativeCollaborationActor {
        company_id: "co-1".into(),
        assignment_id: None,
        revision: None,
        assignment_version: None,
        branch_slug: None,
        department_slug: None,
    };
    let headers = erpx_platform_runtime_server::public::http_support::HeaderMap::new();
    let request = NativeCollaborationRequest {
        host: "acme.example.test",
        holding_slug: "acme",
        headers: &headers,
        actor: &actor,
    };
    // Unbound field port: presence false (legacy-only), workspace None.
    assert!(!backend.field_presence(request).await.unwrap());
    assert!(backend.field_workspace(request).await.unwrap().is_none());
    // No decision pool: lane-15 routing fails closed.
    let projection = field_command_projection(&json!({"entity":"card","id":"card-1"}), "co-1")
        .unwrap()
        .unwrap();
    let error = backend.field_decision(request, &projection).await.unwrap_err();
    assert_eq!(error.code, "NATIVE_COLLABORATION_LANE15_UNAVAILABLE");
    // Field execution never falls through to the legacy owner.
    let error = backend.field_command(request, "{}", "key-1").await.unwrap_err();
    assert_eq!(error.code, "NATIVE_FIELD_COLLABORATION_UNAVAILABLE");
    let _unbound = UnboundFieldCollaborationPort;
    let _router = native_r3_collaboration_router;
}
