use erpx_collaboration_server::public::collaboration_work::{
    Change, CollaborationExportData, Receipt,
};
use erpx_collaboration_server::public::collaboration_work_http::{
    CollaborationWorkspaceData, ReadQuery,
};
use erpx_collaboration_server::public::native_r3_collaboration::{
    COMMAND_BODY_LIMIT, CONTRACT_VERSION, CollaborationWorkPort, FieldCollaborationPort,
    FieldCommandProjection, NativeCollaborationActor, NativeCollaborationBackend,
    NativeCollaborationFuture, NativeCollaborationRequest, NativeCollaborationState,
    NativeCollaborationTarget, PgNativeCollaborationBackend, UnboundFieldCollaborationPort,
    command, command_key_value, command_operation, command_too_large, export_download,
    export_unavailable, field_command_projection, field_export_unavailable, field_response_invalid,
    lane15_unavailable, matches_collaboration_receipt, native_collaboration_actor,
    native_r3_collaboration_router, origin_forbidden, read_workspace, strict_origin_forbidden,
    valid_field_command_reply, workspace_invalid,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, Path, Query, Request, Response, State, StatusCode,
    body::{Body, to_bytes},
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Probe {
    workspace_calls: Mutex<usize>,
    export_calls: Mutex<usize>,
    commands: Mutex<Vec<String>>,
    field_workspace_calls: Mutex<usize>,
    field_commands: Mutex<usize>,
    field_model: Option<Value>,
    field_presence: Option<bool>,
    field_owned: bool,
    decision_fails: bool,
    tamper_receipt: bool,
    workspace_none: bool,
    export_tampered: bool,
    field_read_fails: bool,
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

impl NativeCollaborationBackend for Probe {
    fn workspace<'a>(
        &'a self,
        _request: NativeCollaborationRequest<'a>,
    ) -> NativeCollaborationFuture<'a, Option<CollaborationWorkspaceData>> {
        *self.workspace_calls.lock().unwrap() += 1;
        let none = self.workspace_none;
        Box::pin(async move {
            Ok(if none {
                None
            } else {
                Some(CollaborationWorkspaceData {
                    access: json!({"canWrite": true, "canReview": false}),
                    relations: vec![json!({
                        "id": "rel-legacy-1", "source_type": "support_ticket",
                        "target_type": "commerce_order"
                    })],
                    cards: Vec::new(),
                    people: vec![json!({"id": "user-1", "name": "Ann"})],
                    source_types: vec!["support_ticket".into(), "commerce_order".into()],
                })
            })
        })
    }

    fn export<'a>(
        &'a self,
        _request: NativeCollaborationRequest<'a>,
    ) -> NativeCollaborationFuture<'a, CollaborationExportData> {
        *self.export_calls.lock().unwrap() += 1;
        let tampered = self.export_tampered;
        Box::pin(async move {
            let mut data = CollaborationExportData::new("collaboration-export-test-1", &[], &[]);
            if tampered {
                data.content.push('x');
            }
            Ok(data)
        })
    }

    fn command<'a>(
        &'a self,
        _request: NativeCollaborationRequest<'a>,
        change: Change,
        _input: Value,
        key: CommandKey,
    ) -> NativeCollaborationFuture<'a, Receipt> {
        let name = match &change {
            Change::CreateRelation { .. } => "CreateRelation",
            Change::RemoveRelation { .. } => "RemoveRelation",
            Change::CreateCard { .. } => "CreateCard",
            Change::ChangeCard { .. } => "ChangeCard",
        };
        self.commands
            .lock()
            .unwrap()
            .push(format!("{name}:{}", key.as_str()));
        Box::pin(async {
            Ok(Receipt {
                id: "record-relation-test".into(),
                version: 1,
                status: "active",
            })
        })
    }

    fn field_presence<'a>(
        &'a self,
        _request: NativeCollaborationRequest<'a>,
    ) -> NativeCollaborationFuture<'a, bool> {
        let presence = self.field_presence.unwrap_or(self.field_model.is_some());
        Box::pin(async move { Ok(presence) })
    }

    fn field_workspace<'a>(
        &'a self,
        _request: NativeCollaborationRequest<'a>,
    ) -> NativeCollaborationFuture<'a, Option<Value>> {
        *self.field_workspace_calls.lock().unwrap() += 1;
        if self.field_read_fails {
            return Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "TEST_FIELD_READ_FAILED",
                    "Field read failed.",
                ))
            });
        }
        Box::pin(async move { Ok(self.field_model.clone()) })
    }

    fn field_decision<'a>(
        &'a self,
        _request: NativeCollaborationRequest<'a>,
        _projection: &FieldCommandProjection,
    ) -> NativeCollaborationFuture<'a, bool> {
        if self.decision_fails {
            return Box::pin(async { Err(lane15_unavailable()) });
        }
        let owned = self.field_owned;
        Box::pin(async move { Ok(owned) })
    }

    fn field_command<'a>(
        &'a self,
        _request: NativeCollaborationRequest<'a>,
        _raw_body: &str,
        key: &str,
    ) -> NativeCollaborationFuture<'a, Value> {
        *self.field_commands.lock().unwrap() += 1;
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
                status: "active",
            })
        })
    }
}

fn target(backend: Arc<dyn NativeCollaborationBackend>) -> NativeCollaborationTarget {
    NativeCollaborationTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend,
    }
}

fn state(backend: Arc<Probe>) -> Arc<NativeCollaborationState> {
    Arc::new(NativeCollaborationState::new(vec![target(backend)]).unwrap())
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

async fn reply(response: Response) -> (StatusCode, Value) {
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[test]
fn contract_bound_and_error_shapes_are_pinned() {
    assert_eq!(CONTRACT_VERSION, "collaboration.native_r3_collaboration.v1");
    assert_eq!(COMMAND_BODY_LIMIT, 65_536);
    let cases = [
        (
            workspace_invalid(),
            "NATIVE_COLLABORATION_RESPONSE_INVALID",
            FailureKind::Unavailable,
            "Collaboration workspace unavailable.",
        ),
        (
            field_response_invalid(),
            "NATIVE_FIELD_COLLABORATION_RESPONSE_INVALID",
            FailureKind::Unavailable,
            "Field collaboration is unavailable.",
        ),
        (
            field_export_unavailable(),
            "NATIVE_FIELD_EXPORT_UNAVAILABLE",
            FailureKind::Unavailable,
            "A complete native collaboration export is not available.",
        ),
        (
            export_unavailable(),
            "NATIVE_COLLABORATION_EXPORT_UNAVAILABLE",
            FailureKind::Unavailable,
            "A native collaboration export is not available.",
        ),
        (
            lane15_unavailable(),
            "NATIVE_COLLABORATION_LANE15_UNAVAILABLE",
            FailureKind::Unavailable,
            "The native field-command routing read is unavailable.",
        ),
        (
            command_too_large(),
            "VALIDATION_FAILED",
            FailureKind::InvalidInput,
            "The command exceeds its bounded input.",
        ),
    ];
    for (error, code, kind, message) in cases {
        assert_eq!(error.code, code);
        assert_eq!(error.kind, kind);
        assert_eq!(error.message, message);
    }
}

#[test]
fn state_and_router_reject_inexact_targets() {
    let probe: Arc<dyn NativeCollaborationBackend> = Arc::new(Probe::default());
    assert!(NativeCollaborationState::new(vec![target(probe.clone())]).is_ok());
    assert!(native_r3_collaboration_router(vec![target(probe.clone())]).is_ok());
    assert!(NativeCollaborationState::new(vec![]).is_ok());
    let rejected = |targets: Vec<NativeCollaborationTarget>| {
        let error = NativeCollaborationState::new(targets).err().unwrap();
        assert_eq!(error.code, "COLLABORATION_HTTP_CONFIGURATION_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(
            error.message,
            "Use exact distinct registered Holding targets."
        );
    };
    rejected(vec![target(probe.clone()), target(probe.clone())]);
    rejected(vec![NativeCollaborationTarget {
        host: String::new(),
        ..target(probe.clone())
    }]);
    rejected(vec![NativeCollaborationTarget {
        holding_slug: String::new(),
        ..target(probe.clone())
    }]);
    rejected(vec![NativeCollaborationTarget {
        origin: "https://other.example.test".into(),
        ..target(probe.clone())
    }]);
    rejected(vec![NativeCollaborationTarget {
        origin: "http://acme.example.test".into(),
        ..target(probe.clone())
    }]);
    let error = native_r3_collaboration_router(vec![target(probe.clone()), target(probe)])
        .err()
        .unwrap();
    assert_eq!(error.code, "COLLABORATION_HTTP_CONFIGURATION_INVALID");
}

#[test]
fn actor_facts_require_one_nonempty_company_header() {
    let mut headers = HeaderMap::new();
    headers.insert(
        HeaderName::from_static("x-erpx-context-company"),
        HeaderValue::from_static("co-1"),
    );
    headers.insert(
        HeaderName::from_static("x-erpx-context-assignment"),
        HeaderValue::from_static("asg-1"),
    );
    headers.insert(
        HeaderName::from_static("x-erpx-context-revision"),
        HeaderValue::from_static("rev-1"),
    );
    headers.insert(
        HeaderName::from_static("x-erpx-context-assignment-version"),
        HeaderValue::from_static("7"),
    );
    headers.insert(
        HeaderName::from_static("x-erpx-workspace-branch"),
        HeaderValue::from_static("main"),
    );
    headers.insert(
        HeaderName::from_static("x-erpx-workspace-department"),
        HeaderValue::from_static("ops"),
    );
    let actor = native_collaboration_actor(&headers).unwrap();
    assert_eq!(actor.company_id, "co-1");
    assert_eq!(actor.assignment_id.as_deref(), Some("asg-1"));
    assert_eq!(actor.revision.as_deref(), Some("rev-1"));
    assert_eq!(actor.assignment_version.as_deref(), Some("7"));
    assert_eq!(actor.branch_slug.as_deref(), Some("main"));
    assert_eq!(actor.department_slug.as_deref(), Some("ops"));

    let mut minimal = HeaderMap::new();
    minimal.insert(
        HeaderName::from_static("x-erpx-context-company"),
        HeaderValue::from_static("co-9"),
    );
    let actor = native_collaboration_actor(&minimal).unwrap();
    assert_eq!(actor.company_id, "co-9");
    assert_eq!(actor.assignment_id, None);
    assert_eq!(actor.revision, None);
    assert_eq!(actor.assignment_version, None);
    assert_eq!(actor.branch_slug, None);
    assert_eq!(actor.department_slug, None);

    for bad in [
        HeaderMap::new(),
        {
            let mut empty = HeaderMap::new();
            empty.insert(
                HeaderName::from_static("x-erpx-context-company"),
                HeaderValue::from_static(""),
            );
            empty
        },
        {
            let mut doubled = HeaderMap::new();
            doubled.append(
                HeaderName::from_static("x-erpx-context-company"),
                HeaderValue::from_static("co-1"),
            );
            doubled.append(
                HeaderName::from_static("x-erpx-context-company"),
                HeaderValue::from_static("co-2"),
            );
            doubled
        },
    ] {
        let error = native_collaboration_actor(&bad).unwrap_err();
        assert_eq!(error.code, "COLLABORATION_REQUEST_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }
}

#[test]
fn origin_key_and_projection_rules_fail_closed() {
    assert!(!origin_forbidden(None, "https://h.test"));
    assert!(!origin_forbidden(Some("https://h.test"), "https://h.test"));
    assert!(origin_forbidden(Some("https://x.test"), "https://h.test"));
    assert!(origin_forbidden(Some(""), "https://h.test"));
    assert!(strict_origin_forbidden(None, "https://h.test"));
    assert!(!strict_origin_forbidden(
        Some("https://h.test"),
        "https://h.test"
    ));
    assert!(strict_origin_forbidden(
        Some("https://x.test"),
        "https://h.test"
    ));
    assert_eq!(command_key_value(Some("k")).unwrap(), "k");
    for missing in [None, Some("")] {
        let error = command_key_value(missing).unwrap_err();
        assert_eq!(error.code, "COMMAND_KEY_REQUIRED");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.message, "Idempotency-Key is required.");
    }

    let by_id = field_command_projection(&json!({"entity": "card", "id": "card-1"}), "co-1")
        .unwrap()
        .unwrap();
    assert_eq!(
        by_id,
        FieldCommandProjection {
            entity: "card".into(),
            id: Some("card-1".into()),
            source_type: None,
            target_type: None,
        }
    );
    let typed = field_command_projection(
        &json!({"entity": "relation", "sourceType": "support_ticket", "targetType": "commerce_order"}),
        "co-1",
    )
    .unwrap()
    .unwrap();
    assert_eq!(typed.entity, "relation");
    assert_eq!(typed.id, None);
    assert_eq!(typed.source_type.as_deref(), Some("support_ticket"));
    assert_eq!(typed.target_type.as_deref(), Some("commerce_order"));
    let plain = field_command_projection(&json!({}), "co-1")
        .unwrap()
        .unwrap();
    assert_eq!(plain.entity, "card");
    assert_eq!(plain.id, None);
    let numeric_id =
        field_command_projection(&json!({"id": 123, "sourceType": "support_ticket"}), "co-1")
            .unwrap()
            .unwrap();
    assert_eq!(numeric_id.id, None);
    assert_eq!(numeric_id.source_type.as_deref(), Some("support_ticket"));
    for non_object in [json!([1, 2]), json!("text"), Value::Null, json!(true)] {
        assert!(
            field_command_projection(&non_object, "co-1")
                .unwrap()
                .is_none()
        );
    }
    for invalid in [
        json!({"id": "bad id!"}),
        json!({"id": ""}),
        json!({"id": "a".repeat(201)}),
        json!({"sourceType": Value::Null}),
        json!({"sourceType": 7}),
        json!({"sourceType": "a".repeat(65)}),
        json!({"targetType": "a".repeat(65)}),
    ] {
        let error = field_command_projection(&invalid, "co-1").unwrap_err();
        assert_eq!(error.code, "NATIVE_COLLABORATION_LANE15_INPUT_INVALID");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }
    let boundary = field_command_projection(
        &json!({"id": "a".repeat(200), "sourceType": "b".repeat(64)}),
        "co-1",
    )
    .unwrap()
    .unwrap();
    assert_eq!(boundary.id.unwrap().len(), 200);
}

#[test]
fn command_operation_derivation_keeps_retained_messages() {
    assert_eq!(
        command_operation(&json!({"entity": "card"})).unwrap(),
        ("collaboration.action.create".into(), None)
    );
    assert_eq!(
        command_operation(&json!({"entity": "relation"})).unwrap(),
        ("collaboration.relation.create".into(), None)
    );
    assert_eq!(
        command_operation(&json!({"entity": "relation", "action": "create"})).unwrap(),
        ("collaboration.relation.create".into(), None)
    );
    assert_eq!(
        command_operation(&json!({"entity": "relation", "action": "remove", "id": "r1"})).unwrap(),
        ("collaboration.relation.remove".into(), Some("r1".into()))
    );
    for action in ["complete", "cancel", "reassign"] {
        assert_eq!(
            command_operation(&json!({"entity": "card", "id": "c1", "action": action})).unwrap(),
            (format!("collaboration.action.{action}"), Some("c1".into()))
        );
    }
    let cases = [
        (
            json!({"entity": "card", "id": "c1"}),
            "Choose a card action.",
        ),
        (
            json!({"entity": "card", "id": "c1", "action": "bogus"}),
            "Choose a card action.",
        ),
        (json!({"entity": "card", "id": ""}), "Choose a card action."),
        (json!({"id": "c1"}), "Choose a collaboration command."),
        (
            json!({"entity": "bogus"}),
            "Choose a collaboration command.",
        ),
        (json!({"entity": 7}), "Choose a collaboration command."),
        (
            json!({"entity": "relation", "action": "remove"}),
            "Choose a relation to remove.",
        ),
        (
            json!({"entity": "relation", "action": "remove", "id": ""}),
            "Choose a relation to remove.",
        ),
    ];
    for (input, message) in cases {
        let error = command_operation(&input).unwrap_err();
        assert_eq!(error.code, "COLLABORATION_INPUT_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.message, message);
    }
}

#[test]
fn receipt_binding_requires_the_implied_id_version_and_status() {
    let relation_create = json!({"entity": "relation", "sourceType": "support_ticket"});
    assert!(matches_collaboration_receipt(
        &relation_create.to_string(),
        "k1",
        &json!({"id": "record-relation-k1", "version": 1, "status": "active"})
    ));
    assert!(!matches_collaboration_receipt(
        &relation_create.to_string(),
        "k1",
        &json!({"id": "record-relation-k1", "version": 1, "status": "open"})
    ));
    assert!(!matches_collaboration_receipt(
        &relation_create.to_string(),
        "k1",
        &json!({"id": "record-relation-k1", "version": 2, "status": "active"})
    ));
    assert!(!matches_collaboration_receipt(
        &relation_create.to_string(),
        "other-key",
        &json!({"id": "record-relation-k1", "version": 1, "status": "active"})
    ));
    let card_create = json!({"entity": "card", "sourceType": "support_ticket"});
    assert!(matches_collaboration_receipt(
        &card_create.to_string(),
        "k1",
        &json!({"id": "action-card-k1", "version": 1, "status": "open"})
    ));
    let removed =
        json!({"entity": "relation", "id": "rel-1", "action": "remove", "expectedVersion": 2});
    assert!(matches_collaboration_receipt(
        &removed.to_string(),
        "k1",
        &json!({"id": "rel-1", "version": 3, "status": "removed"})
    ));
    assert!(!matches_collaboration_receipt(
        &removed.to_string(),
        "k1",
        &json!({"id": "rel-1", "version": 3, "status": "completed"})
    ));
    for (action, status) in [
        ("complete", "completed"),
        ("cancel", "cancelled"),
        ("reassign", "open"),
    ] {
        let body =
            json!({"entity": "card", "id": "card-1", "action": action, "expectedVersion": 4});
        assert!(matches_collaboration_receipt(
            &body.to_string(),
            "k1",
            &json!({"id": "card-1", "version": 5, "status": status})
        ));
        assert!(!matches_collaboration_receipt(
            &body.to_string(),
            "k1",
            &json!({"id": "card-1", "version": 5, "status": "active"})
        ));
    }
    let no_version = json!({"entity": "card", "id": "card-1", "action": "complete"});
    assert!(!matches_collaboration_receipt(
        &no_version.to_string(),
        "k1",
        &json!({"id": "card-1", "version": 2, "status": "completed"})
    ));
    for body in [
        json!({"entity": "card", "id": "card-1", "action": "complete", "expectedVersion": 0}),
        json!({"entity": "card", "id": "card-1", "action": "complete", "expectedVersion": -1}),
        json!({"entity": "card", "id": "", "action": "complete", "expectedVersion": 1}),
        json!({"entity": "relation", "id": "rel-1", "action": "create", "expectedVersion": 1}),
        json!({"entity": "card", "id": "card-1", "action": "complete", "expectedVersion": 9_007_199_254_740_991i64}),
    ] {
        assert!(!matches_collaboration_receipt(
            &body.to_string(),
            "k1",
            &json!({"id": "card-1", "version": 2, "status": "completed"})
        ));
    }
    assert!(!matches_collaboration_receipt(
        "not json",
        "k1",
        &json!({"id": "action-card-k1", "version": 1, "status": "open"})
    ));
    assert!(!matches_collaboration_receipt(
        "[1,2]",
        "k1",
        &json!({"id": "action-card-k1", "version": 1, "status": "open"})
    ));
    assert!(!matches_collaboration_receipt(
        &card_create.to_string(),
        "k1",
        &json!([1, 2])
    ));
    assert!(!matches_collaboration_receipt(
        &card_create.to_string(),
        "k1",
        &json!({"id": "action-card-k1", "status": "open"})
    ));
}

#[test]
fn field_reply_shape_and_export_download_fail_closed() {
    assert_eq!(
        valid_field_command_reply(&json!({"data": {"fieldOwned": true}})),
        Some(true)
    );
    assert_eq!(
        valid_field_command_reply(&json!({"data": {"fieldOwned": false}})),
        Some(false)
    );
    for invalid in [
        json!({"data": {"fieldOwned": true, "extra": 1}}),
        json!({"data": {}}),
        json!({"data": {"fieldOwned": "true"}}),
        json!({"data": [true]}),
        json!({}),
        json!([{"data": {"fieldOwned": true}}]),
    ] {
        assert_eq!(valid_field_command_reply(&invalid), None);
    }
    let data = CollaborationExportData::new("collaboration-export-1", &[], &[]);
    assert_eq!(data.format, "csv");
    assert_eq!(data.rows, 0);
    let (content, etag) = export_download(&data).unwrap();
    assert_eq!(content, data.content);
    assert_eq!(etag, data.sha256);
    let mut tampered = data.clone();
    tampered.content.push('x');
    let error = export_download(&tampered).unwrap_err();
    assert_eq!(error.code, "NATIVE_COLLABORATION_EXPORT_UNAVAILABLE");
    assert_eq!(error.kind, FailureKind::Unavailable);
    let mut wrong_format = data;
    wrong_format.format = "json".into();
    let error = export_download(&wrong_format).unwrap_err();
    assert_eq!(error.code, "NATIVE_COLLABORATION_EXPORT_UNAVAILABLE");
}

#[tokio::test]
async fn workspace_reads_legacy_only_without_a_field_actor() {
    let probe = Arc::new(Probe {
        field_presence: Some(false),
        field_read_fails: true,
        ..Probe::default()
    });
    let shared = state(probe.clone());
    let response = read_workspace(
        State(shared.clone()),
        Path("acme".into()),
        Query(ReadQuery { format: None }),
        get_request(),
    )
    .await;
    let (status, value) = reply(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["data"]["canWrite"], true);
    assert_eq!(value["data"]["canReview"], false);
    assert_eq!(value["data"]["relations"].as_array().unwrap().len(), 1);
    assert_eq!(value["data"]["relations"][0]["id"], "rel-legacy-1");
    assert_eq!(value["data"]["cards"].as_array().unwrap().len(), 0);
    assert_eq!(*probe.field_workspace_calls.lock().unwrap(), 0);
    assert_eq!(*probe.workspace_calls.lock().unwrap(), 1);

    let response = read_workspace(
        State(shared.clone()),
        Path("acme".into()),
        Query(ReadQuery {
            format: Some("pdf".into()),
        }),
        get_request(),
    )
    .await;
    assert_eq!(reply(response).await.0, StatusCode::OK);
    let response = read_workspace(
        State(shared.clone()),
        Path("acme".into()),
        Query(ReadQuery {
            format: Some("CSV".into()),
        }),
        get_request(),
    )
    .await;
    assert_eq!(reply(response).await.0, StatusCode::OK);
    assert_eq!(*probe.export_calls.lock().unwrap(), 0);

    let response = read_workspace(
        State(shared.clone()),
        Path("unknown".into()),
        Query(ReadQuery { format: None }),
        get_request(),
    )
    .await;
    let (status, value) = reply(response).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(value["error"]["code"], "NOT_FOUND");

    let bare = Request::builder()
        .method("GET")
        .uri("/api/v1/holdings/acme/collaboration")
        .header("host", "acme.example.test")
        .body(Body::empty())
        .unwrap();
    let before = *probe.workspace_calls.lock().unwrap();
    let response = read_workspace(
        State(shared),
        Path("acme".into()),
        Query(ReadQuery { format: None }),
        bare,
    )
    .await;
    let (status, value) = reply(response).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(value["error"]["code"], "COLLABORATION_REQUEST_INVALID");
    assert_eq!(*probe.workspace_calls.lock().unwrap(), before);
}

#[tokio::test]
async fn workspace_merges_the_field_partition_and_fails_closed() {
    let probe = Arc::new(Probe {
        field_model: Some(valid_field_model()),
        ..Probe::default()
    });
    let response = read_workspace(
        State(state(probe.clone())),
        Path("acme".into()),
        Query(ReadQuery { format: None }),
        get_request(),
    )
    .await;
    let (status, value) = reply(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["data"]["relations"].as_array().unwrap().len(), 2);
    assert_eq!(value["data"]["relations"][1]["id"], "rel-field-1");
    assert_eq!(value["data"]["cards"].as_array().unwrap().len(), 1);
    assert_eq!(value["data"]["cards"][0]["id"], "card-field-1");
    assert_eq!(value["data"]["people"].as_array().unwrap().len(), 2);
    assert_eq!(value["data"]["canWrite"], true);
    assert_eq!(value["data"]["canReview"], false);
    assert_eq!(*probe.field_workspace_calls.lock().unwrap(), 1);

    let absent = Arc::new(Probe {
        field_presence: Some(true),
        ..Probe::default()
    });
    let response = read_workspace(
        State(state(absent)),
        Path("acme".into()),
        Query(ReadQuery { format: None }),
        get_request(),
    )
    .await;
    let (status, value) = reply(response).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        value["error"]["code"],
        "NATIVE_FIELD_COLLABORATION_RESPONSE_INVALID"
    );

    let invalid = Arc::new(Probe {
        field_model: Some(json!({"relations": [], "cards": [], "people": []})),
        ..Probe::default()
    });
    let response = read_workspace(
        State(state(invalid)),
        Path("acme".into()),
        Query(ReadQuery { format: None }),
        get_request(),
    )
    .await;
    let (status, value) = reply(response).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        value["error"]["code"],
        "NATIVE_FIELD_COLLABORATION_RESPONSE_INVALID"
    );

    let missing = Arc::new(Probe {
        workspace_none: true,
        field_presence: Some(false),
        ..Probe::default()
    });
    let response = read_workspace(
        State(state(missing)),
        Path("acme".into()),
        Query(ReadQuery { format: None }),
        get_request(),
    )
    .await;
    let (status, value) = reply(response).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        value["error"]["code"],
        "NATIVE_COLLABORATION_RESPONSE_INVALID"
    );
}

#[tokio::test]
async fn csv_export_gates_field_actors_and_carries_edge_presentation() {
    let expected = CollaborationExportData::new("collaboration-export-test-1", &[], &[]);
    let probe = Arc::new(Probe {
        field_presence: Some(false),
        ..Probe::default()
    });
    let response = read_workspace(
        State(state(probe.clone())),
        Path("acme".into()),
        Query(ReadQuery {
            format: Some("csv".into()),
        }),
        get_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let headers = response.headers().clone();
    assert_eq!(headers["content-type"], "text/csv; charset=utf-8");
    assert_eq!(
        headers["content-disposition"],
        "attachment; filename=\"erpx-collaboration.csv\""
    );
    assert_eq!(headers["etag"], expected.sha256);
    assert_eq!(headers["cache-control"], "private, no-store");
    assert_eq!(headers["referrer-policy"], "no-referrer");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert_eq!(text, expected.content);
    assert!(text.starts_with("\"kind\",\"id\""));
    assert_eq!(*probe.export_calls.lock().unwrap(), 1);

    let field_actor = Arc::new(Probe {
        field_model: Some(valid_field_model()),
        ..Probe::default()
    });
    let response = read_workspace(
        State(state(field_actor.clone())),
        Path("acme".into()),
        Query(ReadQuery {
            format: Some("csv".into()),
        }),
        get_request(),
    )
    .await;
    let (status, value) = reply(response).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(value["error"]["code"], "NATIVE_FIELD_EXPORT_UNAVAILABLE");
    assert_eq!(*field_actor.export_calls.lock().unwrap(), 0);

    let tampered = Arc::new(Probe {
        field_presence: Some(false),
        export_tampered: true,
        ..Probe::default()
    });
    let response = read_workspace(
        State(state(tampered)),
        Path("acme".into()),
        Query(ReadQuery {
            format: Some("csv".into()),
        }),
        get_request(),
    )
    .await;
    let (status, value) = reply(response).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        value["error"]["code"],
        "NATIVE_COLLABORATION_EXPORT_UNAVAILABLE"
    );
}

#[tokio::test]
async fn legacy_post_executes_the_owner_command() {
    let probe = Arc::new(Probe::default());
    let shared = state(probe.clone());
    let relation = json!({
        "entity": "relation", "sourceType": "support_ticket",
        "sourceId": "ticket-1", "targetType": "field_service_order",
        "targetId": "order-1", "relation": "related",
        "reason": "Same customer issue"
    })
    .to_string();
    let response = command(
        State(shared.clone()),
        Path("acme".into()),
        post_request(&relation, None, Some("collaboration-key-0001")),
    )
    .await;
    let (status, value) = reply(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["data"]["id"], "record-relation-test");
    assert_eq!(value["data"]["version"], 1);
    assert_eq!(value["data"]["status"], "active");

    let complete = json!({
        "entity": "card", "id": "card-1", "action": "complete",
        "expectedVersion": 3, "evidence": "Delivered", "reason": "Work complete"
    })
    .to_string();
    let response = command(
        State(shared),
        Path("acme".into()),
        post_request(
            &complete,
            Some("https://acme.example.test"),
            Some("collaboration-key-0001"),
        ),
    )
    .await;
    assert_eq!(reply(response).await.0, StatusCode::OK);
    assert_eq!(
        probe.commands.lock().unwrap().clone(),
        vec![
            "CreateRelation:collaboration-key-0001".to_string(),
            "ChangeCard:collaboration-key-0001".to_string(),
        ]
    );
    assert_eq!(*probe.field_commands.lock().unwrap(), 0);
}

#[tokio::test]
async fn post_guards_never_reach_the_owner() {
    let probe = Arc::new(Probe::default());
    let shared = state(probe.clone());
    let relation = json!({
        "entity": "relation", "sourceType": "support_ticket",
        "sourceId": "ticket-1", "targetType": "field_service_order",
        "targetId": "order-1", "relation": "related",
        "reason": "Same customer issue"
    })
    .to_string();
    for (body, origin, key, code, message) in [
        (
            relation.as_str(),
            None,
            None,
            "COMMAND_KEY_REQUIRED",
            "Idempotency-Key is required.",
        ),
        (
            relation.as_str(),
            None,
            Some(""),
            "COMMAND_KEY_REQUIRED",
            "Idempotency-Key is required.",
        ),
        (
            "{not json",
            None,
            Some("collaboration-key-0001"),
            "INVALID_JSON",
            "Provide a valid collaboration command.",
        ),
        (
            r#"{"entity":"bogus"}"#,
            None,
            Some("collaboration-key-0001"),
            "COLLABORATION_INPUT_INVALID",
            "Choose a collaboration command.",
        ),
        (
            r#"{"entity":"card","id":"card-1"}"#,
            None,
            Some("collaboration-key-0001"),
            "COLLABORATION_INPUT_INVALID",
            "Choose a card action.",
        ),
        (
            relation.as_str(),
            None,
            Some("short"),
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key for this action.",
        ),
    ] {
        let response = command(
            State(shared.clone()),
            Path("acme".into()),
            post_request(body, origin, key),
        )
        .await;
        let (status, value) = reply(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{code}");
        assert_eq!(value["error"]["code"], code);
        assert_eq!(value["error"]["message"], message);
    }
    let oversized = "x".repeat(COMMAND_BODY_LIMIT + 1);
    let response = command(
        State(shared.clone()),
        Path("acme".into()),
        post_request(&oversized, None, Some("collaboration-key-0001")),
    )
    .await;
    let (status, value) = reply(response).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(value["error"]["code"], "VALIDATION_FAILED");
    assert_eq!(
        value["error"]["message"],
        "The command exceeds its bounded input."
    );

    let response = command(
        State(shared),
        Path("acme".into()),
        post_request(
            &relation,
            Some("https://evil.example.test"),
            Some("collaboration-key-0001"),
        ),
    )
    .await;
    let (status, value) = reply(response).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");
    assert_eq!(value["error"]["message"], "Use the application origin.");
    assert!(probe.commands.lock().unwrap().is_empty());
    assert_eq!(*probe.field_commands.lock().unwrap(), 0);
}

#[tokio::test]
async fn field_post_requires_strict_origin_and_a_bound_receipt() {
    let probe = Arc::new(Probe {
        field_owned: true,
        ..Probe::default()
    });
    let shared = state(probe.clone());
    let payload = json!({"entity": "card", "sourceType": "field_service_order"}).to_string();
    let response = command(
        State(shared.clone()),
        Path("acme".into()),
        post_request(&payload, None, Some("collaboration-key-0002")),
    )
    .await;
    assert_eq!(reply(response).await.0, StatusCode::FORBIDDEN);
    assert_eq!(*probe.field_commands.lock().unwrap(), 0);
    assert!(probe.commands.lock().unwrap().is_empty());

    let response = command(
        State(shared.clone()),
        Path("acme".into()),
        post_request(
            &payload,
            Some("https://acme.example.test"),
            Some("collaboration-key-0002"),
        ),
    )
    .await;
    let (status, value) = reply(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(value["data"]["id"], "action-card-collaboration-key-0002");
    assert_eq!(value["data"]["version"], 1);
    assert_eq!(value["data"]["status"], "open");
    assert_eq!(*probe.field_commands.lock().unwrap(), 1);
    assert!(probe.commands.lock().unwrap().is_empty());

    let tampered = Arc::new(Probe {
        field_owned: true,
        tamper_receipt: true,
        ..Probe::default()
    });
    let response = command(
        State(state(tampered)),
        Path("acme".into()),
        post_request(
            &payload,
            Some("https://acme.example.test"),
            Some("collaboration-key-0002"),
        ),
    )
    .await;
    let (status, value) = reply(response).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        value["error"]["code"],
        "NATIVE_FIELD_COLLABORATION_RESPONSE_INVALID"
    );
}

#[tokio::test]
async fn field_decision_failure_fails_closed_without_executing() {
    let probe = Arc::new(Probe {
        decision_fails: true,
        ..Probe::default()
    });
    let payload = json!({"entity": "card", "sourceType": "field_service_order"}).to_string();
    let response = command(
        State(state(probe.clone())),
        Path("acme".into()),
        post_request(
            &payload,
            Some("https://acme.example.test"),
            Some("collaboration-key-0003"),
        ),
    )
    .await;
    let (status, value) = reply(response).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        value["error"]["code"],
        "NATIVE_COLLABORATION_LANE15_UNAVAILABLE"
    );
    assert!(probe.commands.lock().unwrap().is_empty());
    assert_eq!(*probe.field_commands.lock().unwrap(), 0);
}

#[tokio::test]
async fn unbound_pg_backend_serves_legacy_and_refuses_every_field_path() {
    let headers = HeaderMap::new();
    let actor = NativeCollaborationActor {
        company_id: "co-1".into(),
        assignment_id: None,
        revision: None,
        assignment_version: None,
        branch_slug: None,
        department_slug: None,
    };
    let ctx = NativeCollaborationRequest {
        host: "acme.example.test",
        holding_slug: "acme",
        headers: &headers,
        actor: &actor,
    };
    let backend = PgNativeCollaborationBackend::new(Arc::new(StubWorkPort));
    assert!(!backend.field_presence(ctx).await.unwrap());
    assert!(backend.field_workspace(ctx).await.unwrap().is_none());
    let projection = FieldCommandProjection {
        entity: "card".into(),
        id: Some("card-1".into()),
        source_type: None,
        target_type: None,
    };
    assert_eq!(
        backend
            .field_decision(ctx, &projection)
            .await
            .unwrap_err()
            .code,
        "NATIVE_COLLABORATION_LANE15_UNAVAILABLE"
    );
    assert_eq!(
        backend
            .field_command(ctx, "{}", "collaboration-key-0003")
            .await
            .unwrap_err()
            .code,
        "NATIVE_FIELD_COLLABORATION_UNAVAILABLE"
    );
    assert!(backend.workspace(ctx).await.unwrap().is_none());
    let exported = backend.export(ctx).await.unwrap();
    assert_eq!(exported.format, "csv");
    assert_eq!(export_download(&exported).unwrap().1, exported.sha256);
    let receipt = backend
        .command(
            ctx,
            Change::RemoveRelation {
                id: "rel-1".into(),
                expected_version: 2,
                reason: "No longer related".into(),
            },
            json!({"entity": "relation", "action": "remove", "id": "rel-1"}),
            CommandKey::new("collaboration-key-0003").unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(receipt.id, "record-relation-test");
    assert_eq!(receipt.status, "active");

    let unbound = UnboundFieldCollaborationPort;
    assert!(!unbound.presence(ctx).await.unwrap());
    assert!(unbound.workspace(ctx).await.unwrap().is_none());
    assert_eq!(
        unbound
            .command(ctx, "{}", "collaboration-key-0003")
            .await
            .unwrap_err()
            .code,
        "NATIVE_FIELD_COLLABORATION_UNAVAILABLE"
    );
}
