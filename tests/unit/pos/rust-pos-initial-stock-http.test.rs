//! Owner-local HTTP adapter tests for the native POS initial physical
//! stock subtree. The exact owner dispatch is exercised without opening
//! a socket; mounting the router into the shared composition backend
//! remains an integration step.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, StatusCode, body::to_bytes, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_pos_server::public::initial_physical_stock_http::{
    Action, ActionInput, AssignFlowRequest, CAPABILITIES, CountReceipt, CreateInput, CreateRequest,
    DecisionLine, FlowAssignReceipt, FlowInput, FlowRequest, GetRoute, INITIAL_STOCK_BASE_PATH,
    INITIAL_STOCK_PATH, InitialStockHttpFuture, LotLine, MARKER, PROOF_KIND,
    PosInitialStockHttpBackend, PosInitialStockHttpState, PosInitialStockHttpTarget, PostRoute,
    ProductChoice, Proof, Record, SOURCE_KIND, Selection, TransitionRequest, Unavailable, View,
    WorkspaceRequest, classify_get, classify_post, initial_physical_stock_accounting_locks,
    pos_initial_stock_router,
};
use std::sync::{Arc, Mutex};

const CTX: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

#[derive(Default)]
struct Probe {
    seen: Arc<Mutex<Vec<String>>>,
    fail: Option<BusinessError>,
    view_company: Option<&'static str>,
    create_id: Option<String>,
    transition_id: Option<String>,
    assign_id: Option<String>,
    flow_kind: Option<&'static str>,
    flow_record: Option<String>,
}

fn seen(probe: &Probe) -> Vec<String> {
    probe.seen.lock().unwrap().clone()
}

impl PosInitialStockHttpBackend for Probe {
    fn company_id(&self) -> &str {
        "company"
    }

    fn workspace<'a>(&'a self, request: WorkspaceRequest<'a>) -> InitialStockHttpFuture<'a, View> {
        Box::pin(async move {
            let selection = request.selection;
            self.seen.lock().unwrap().push(format!(
                "workspace|{}|{}|count={:?}|warehouse={:?}|product={:?}|date={:?}",
                request.host,
                request.holding_slug,
                selection.count_id,
                selection.warehouse_id,
                selection.product_id,
                selection.count_date
            ));
            if let Some(error) = &self.fail {
                return Err(error.clone());
            }
            Ok(View::unavailable(
                self.view_company.unwrap_or("company").to_owned(),
                Unavailable::PosPostingRequired,
            ))
        })
    }

    fn flow<'a>(
        &'a self,
        request: FlowRequest<'a>,
    ) -> InitialStockHttpFuture<'a, serde_json::Value> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "flow|{}|{}|{}",
                request.host, request.holding_slug, request.count_id
            ));
            if let Some(error) = &self.fail {
                return Err(error.clone());
            }
            Ok(serde_json::json!({
                "kind": self.flow_kind.unwrap_or("stock_count"),
                "recordId": self.flow_record.clone().unwrap_or_else(|| request.count_id.to_owned()),
                "recordVersion": 1,
                "version": 0,
            }))
        })
    }

    fn create<'a>(
        &'a self,
        request: CreateRequest<'a>,
    ) -> InitialStockHttpFuture<'a, CountReceipt> {
        Box::pin(async move {
            let input = request.input;
            self.seen.lock().unwrap().push(format!(
                "create|{}|{}|key={}|warehouse={}|date={}|product={}|lines={}|allocations={}|context={}",
                request.host,
                request.holding_slug,
                request.key,
                input.warehouse_id,
                input.count_date,
                input.product_id(),
                input.lines.len(),
                input.lines[0].allocations.len(),
                input.context_key,
            ));
            if let Some(error) = &self.fail {
                return Err(error.clone());
            }
            Ok(CountReceipt {
                id: self
                    .create_id
                    .clone()
                    .unwrap_or_else(|| format!("count-{}", request.key)),
                status: "draft".to_owned(),
                version: 1,
            })
        })
    }

    fn assign_flow<'a>(
        &'a self,
        request: AssignFlowRequest<'a>,
    ) -> InitialStockHttpFuture<'a, FlowAssignReceipt> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "assign|key={}|id={}|step={}|user={}|expected={}|record={}|save={}",
                request.key,
                request.count_id,
                request.input.step_key,
                request.input.user_id,
                request.input.expected_version,
                request.input.record_version,
                request.input.save_default,
            ));
            if let Some(error) = &self.fail {
                return Err(error.clone());
            }
            Ok(FlowAssignReceipt {
                id: self
                    .assign_id
                    .clone()
                    .unwrap_or_else(|| request.count_id.to_owned()),
                version: 2,
            })
        })
    }

    fn transition<'a>(
        &'a self,
        request: TransitionRequest<'a>,
    ) -> InitialStockHttpFuture<'a, CountReceipt> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "transition|key={}|id={}|action={}|expected={}|attachments={}",
                request.key,
                request.count_id,
                request.action.name(),
                request.input.expected_version,
                request.input.attachment_set_ids.len(),
            ));
            if let Some(error) = &self.fail {
                return Err(error.clone());
            }
            Ok(CountReceipt {
                id: self
                    .transition_id
                    .clone()
                    .unwrap_or_else(|| request.count_id.to_owned()),
                status: request.action.status_after().to_owned(),
                version: 3,
            })
        })
    }
}

fn target(backend: Arc<dyn PosInitialStockHttpBackend>) -> PosInitialStockHttpTarget {
    PosInitialStockHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend,
    }
}

fn headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in [
        ("host", "acme.example.test"),
        ("origin", "https://acme.example.test"),
        ("idempotency-key", "initial-stock-key-1"),
        ("x-erpx-context-company", "company"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    headers
}

fn state_for(backend: Arc<Probe>) -> PosInitialStockHttpState {
    PosInitialStockHttpState::new(vec![target(backend)]).unwrap()
}

fn path(segments: &[&str]) -> Vec<String> {
    segments.iter().map(|segment| segment.to_string()).collect()
}

async fn read_reply(
    state: &PosInitialStockHttpState,
    headers: &HeaderMap,
    segments: &[&str],
    query: Option<&str>,
) -> (StatusCode, serde_json::Value) {
    let response = state.read(headers, "acme", &path(segments), query).await;
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn exec_reply(
    state: &PosInitialStockHttpState,
    headers: &HeaderMap,
    segments: &[&str],
    body: &[u8],
) -> (StatusCode, serde_json::Value) {
    let response = state.execute(headers, "acme", &path(segments), body).await;
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

fn create_value() -> serde_json::Value {
    serde_json::json!({
        "expectedVersion": 0,
        "contextKey": CTX,
        "input": {
            "warehouseId": "warehouse-1",
            "countDate": "2026-09-02",
            "reason": "Opening physical count",
            "lines": [{
                "productId": "product-1",
                "countedQuantity": "2",
                "unitCost": "6",
                "allocations": []
            }]
        }
    })
}

fn create_body() -> Vec<u8> {
    create_value().to_string().into_bytes()
}

fn flow_body() -> Vec<u8> {
    serde_json::json!({
        "stepKey": "draft",
        "userId": "user-1",
        "expectedVersion": 0,
        "recordVersion": 1,
        "reason": "Manager prepared the count"
    })
    .to_string()
    .into_bytes()
}

fn action_body() -> Vec<u8> {
    serde_json::json!({"expectedVersion": 1})
        .to_string()
        .into_bytes()
}

fn error_code(value: &serde_json::Value) -> (&str, &str) {
    (
        value["error"]["code"].as_str().unwrap(),
        value["error"]["message"].as_str().unwrap(),
    )
}

#[test]
fn paths_and_configuration_are_exact() {
    assert_eq!(
        INITIAL_STOCK_PATH,
        "/api/v1/holdings/{holding_slug}/pos/initial-physical-stock/{*path}"
    );
    assert_eq!(
        INITIAL_STOCK_BASE_PATH,
        "/api/v1/holdings/{holding_slug}/pos/initial-physical-stock"
    );
    let backend = Arc::new(Probe::default());
    let as_dyn: Arc<dyn PosInitialStockHttpBackend> = backend.clone();
    assert!(pos_initial_stock_router(vec![target(as_dyn.clone())]).is_ok());
    assert!(
        pos_initial_stock_router(vec![target(as_dyn.clone()), target(as_dyn.clone())]).is_err()
    );
    for origin in ["http://acme.example.test", "https://acme.example.test:0"] {
        assert!(
            pos_initial_stock_router(vec![PosInitialStockHttpTarget {
                origin: origin.into(),
                ..target(as_dyn.clone())
            }])
            .is_err()
        );
    }
    for slug in ["", "Bad Slug", "ACME"] {
        assert!(
            pos_initial_stock_router(vec![PosInitialStockHttpTarget {
                holding_slug: slug.into(),
                ..target(as_dyn.clone())
            }])
            .is_err()
        );
    }
}

#[test]
fn domain_contracts_are_exact() {
    assert_eq!(MARKER, "_posInitialPhysicalStockCount");
    assert_eq!(PROOF_KIND, "pos-initial-physical-stock-count");
    assert_eq!(SOURCE_KIND, "pos-initial-physical-stock-count");
    assert_eq!(
        CAPABILITIES,
        ["pos.sales", "inventory.stock-core", "finance.pos-posting"]
    );
    assert_eq!(
        initial_physical_stock_accounting_locks(),
        vec!["LOCK TABLE pos_settings,pos_registers,pos_receipts,pos_audit IN SHARE MODE"]
    );
    for (variant, text) in [
        (Unavailable::PurchaseRequired, "purchase-required"),
        (
            Unavailable::StockAuthorityRequired,
            "stock-authority-required",
        ),
        (Unavailable::SelectionRequired, "selection-required"),
        (Unavailable::SelectionUnavailable, "selection-unavailable"),
        (
            Unavailable::VarianceAccountRequired,
            "variance-account-required",
        ),
        (Unavailable::PeriodRequired, "period-required"),
        (Unavailable::PriorStockHistory, "prior-stock-history"),
        (Unavailable::PosPostingRequired, "pos-posting-required"),
        (
            Unavailable::PosAccountingRequired,
            "pos-accounting-required",
        ),
        (Unavailable::SchemaRequired, "schema-required"),
    ] {
        assert_eq!(variant.as_str(), text);
    }
    for (action, name, status) in [
        (Action::Submit, "submit", "submitted"),
        (Action::Approve, "approve", "approved"),
        (Action::Post, "post", "posted"),
        (Action::Reject, "reject", "rejected"),
        (Action::Cancel, "cancel", "cancelled"),
    ] {
        assert_eq!(Action::parse_segment(name), Some(action));
        assert_eq!(action.name(), name);
        assert_eq!(action.status_after(), status);
    }
    assert_eq!(Action::parse_segment("update"), None);
    assert_eq!(Action::parse_segment("Submit"), None);

    let view = View::unavailable("company".into(), Unavailable::PosPostingRequired);
    let value = view.value();
    assert_eq!(value["available"], false);
    assert_eq!(value["unavailableReason"], "pos-posting-required");
    assert_eq!(value["canPrepare"], false);
    assert_eq!(value["warehouses"], serde_json::json!([]));
    assert_eq!(value["readiness"]["postingConfigured"], false);
    assert_eq!(value["selection"]["warehouseId"], serde_json::Value::Null);
    assert_eq!(value["record"], serde_json::Value::Null);

    let record = Record {
        id: "count-1".into(),
        number: "COUNT-1".into(),
        status: "draft".into(),
        version: 1,
        count_date: "2026-09-02".into(),
        reason: "Opening physical count".into(),
        warehouse_id: "warehouse-1".into(),
        warehouse_name: "Main".into(),
        product_id: "product-1".into(),
        sku: "SKU-1".into(),
        product_name: "Rice".into(),
        unit: "each".into(),
        tracking_mode: "none".into(),
        counted_quantity: "2.000".into(),
        counted_value: "12.00".into(),
        unit_cost: Some("6.00".into()),
        lots: vec![LotLine {
            lot_code: None,
            serial_number: None,
            manufactured_date: None,
            expiry_date: None,
            counted_quantity: "2.000".into(),
            unit_cost: Some("6.00".into()),
        }],
        journal_id: None,
        can_submit: true,
        can_approve: false,
        can_post: false,
        can_reject: false,
        can_cancel: true,
        decisions: vec![DecisionLine {
            action: "submit".into(),
            reason: None,
            actor_name: "Maker".into(),
            created_at: 7,
        }],
    };
    let record_value = record.value();
    assert_eq!(
        record_value["sourceKind"],
        "pos-initial-physical-stock-count"
    );
    assert_eq!(record_value["lots"][0]["countedQuantity"], "2.000");
    assert_eq!(record_value["decisions"][0]["actorName"], "Maker");

    let proof = Proof {
        count_id: "count-1".into(),
        company_id: "company".into(),
        warehouse_id: "warehouse-1".into(),
        branch_id: "branch-1".into(),
        product_id: "product-1".into(),
        count_command_id: "key-1".into(),
        pos_setup_command_id: "setup-1".into(),
        pos_setup_request_hash: "h1".into(),
        pos_bootstrap_receipt_id: "boot-1".into(),
        pos_bootstrap_request_hash: "h2".into(),
        pos_bootstrap_audit_id: "boota-1".into(),
        pos_approval_receipt_id: "appr-1".into(),
        pos_approval_request_hash: "h3".into(),
        pos_approval_audit_id: "appra-1".into(),
        pos_accounting_image_hash: "h4".into(),
        chart_id: "chart-1".into(),
        inventory_account_id: "inv-1".into(),
        variance_account_id: "var-1".into(),
        currency: "THB".into(),
    };
    let proof_value = proof.value();
    assert_eq!(proof_value.as_object().unwrap().len(), 20);
    assert_eq!(proof_value["kind"], "pos-initial-physical-stock-count");
    assert_eq!(proof_value["posSetupCommandId"], "setup-1");
    assert_eq!(proof_value["currency"], "THB");

    assert!(
        CountReceipt {
            id: "count-k".into(),
            status: "draft".into(),
            version: 1
        }
        .valid_create("k")
    );
    assert!(
        !CountReceipt {
            id: "count-x".into(),
            status: "draft".into(),
            version: 1
        }
        .valid_create("k")
    );
    assert!(
        CountReceipt {
            id: "count-1".into(),
            status: "posted".into(),
            version: 4
        }
        .valid_transition("count-1")
    );
    assert!(
        !CountReceipt {
            id: "count-2".into(),
            status: "posted".into(),
            version: 4
        }
        .valid_transition("count-1")
    );
    assert!(
        FlowAssignReceipt {
            id: "count-1".into(),
            version: 2
        }
        .valid_for("count-1")
    );
    assert!(
        !FlowAssignReceipt {
            id: "count-1".into(),
            version: 0
        }
        .valid_for("count-1")
    );
}

#[test]
fn classify_matches_the_retained_route_branches() {
    assert_eq!(
        classify_get(&[], None).unwrap(),
        GetRoute::Workspace(Selection::default())
    );
    assert_eq!(
        classify_get(&path(&["count-1"]), None).unwrap(),
        GetRoute::Workspace(Selection {
            count_id: Some("count-1".into()),
            ..Selection::default()
        })
    );
    assert_eq!(
        classify_get(&path(&["count-1", "flow"]), None).unwrap(),
        GetRoute::Flow("count-1".into())
    );
    assert_eq!(classify_post(&[]).unwrap(), PostRoute::Create);
    assert_eq!(
        classify_post(&path(&["count-1", "flow"])).unwrap(),
        PostRoute::AssignFlow("count-1".into())
    );
    assert_eq!(
        classify_post(&path(&["count-1", "post"])).unwrap(),
        PostRoute::Transition("count-1".into(), Action::Post)
    );
    for segments in [
        path(&["masters"]),
        path(&["count-1"]),
        path(&["count-1", "update"]),
        path(&["masters", "submit"]),
    ] {
        let error = classify_post(&segments).unwrap_err();
        assert_eq!(error.code, "NOT_FOUND");
        assert_eq!(error.message, "Pos initial physical stock route not found.");
    }
    let parsed = CreateInput::parse(&create_value()).unwrap();
    assert_eq!(parsed.product_id(), "product-1");
    assert_eq!(parsed.lines[0].allocations.len(), 0);
    let action = ActionInput::parse(&serde_json::json!({"expectedVersion": 2})).unwrap();
    assert_eq!(action.expected_version, 2);
    assert!(action.attachment_set_ids.is_empty());
    assert_eq!(action.reason, None);
    let flow = FlowInput::parse(&serde_json::json!({
        "stepKey": "draft", "userId": "user-1", "expectedVersion": 0,
        "recordVersion": 1, "reason": "Manager prepared the count"
    }))
    .unwrap();
    assert!(!flow.save_default);
    let _ = ProductChoice {
        id: "p".into(),
        sku: "s".into(),
        name: "n".into(),
        unit: "each".into(),
        tracking_mode: "none".into(),
    };
}

#[test]
fn get_workspace_forwards_selection_and_id() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let state = state_for(probe.clone());
        let (status, value) = read_reply(&state, &headers(), &[], None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["unavailableReason"], "pos-posting-required");
        assert_eq!(value["data"]["companyId"], "company");
        let (status, _) = read_reply(
            &state,
            &headers(),
            &[],
            Some("warehouseId=warehouse-1&productId=product-1&countDate=2026-09-02"),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, _) = read_reply(&state, &headers(), &["count-1"], None).await;
        assert_eq!(status, StatusCode::OK);
        let seen = seen(&probe);
        assert_eq!(seen.len(), 3);
        assert!(seen[0].contains("count=None"));
        assert!(seen[1].contains("warehouse=Some(\"warehouse-1\")"));
        assert!(seen[1].contains("product=Some(\"product-1\")"));
        assert!(seen[1].contains("date=Some(\"2026-09-02\")"));
        assert!(seen[2].contains("count=Some(\"count-1\")"));
    });
}

#[test]
fn get_rejections_never_reach_the_backend() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let state = state_for(probe.clone());
        let cases: Vec<(Vec<String>, Option<&str>, StatusCode, &str, Option<&str>)> = vec![
            (
                vec![],
                Some("unknown=1"),
                StatusCode::UNPROCESSABLE_ENTITY,
                "VALIDATION_FAILED",
                Some("Use one exact warehouse, product and count date selection."),
            ),
            (
                vec![],
                Some("warehouseId=a&warehouseId=b"),
                StatusCode::UNPROCESSABLE_ENTITY,
                "VALIDATION_FAILED",
                Some("Use one exact warehouse, product and count date selection."),
            ),
            (
                vec![],
                Some("countDate=2026-02-30"),
                StatusCode::UNPROCESSABLE_ENTITY,
                "VALIDATION_FAILED",
                None,
            ),
            (
                vec![],
                Some("warehouseId="),
                StatusCode::UNPROCESSABLE_ENTITY,
                "VALIDATION_FAILED",
                None,
            ),
            (
                vec![],
                Some("countId=count-1"),
                StatusCode::UNPROCESSABLE_ENTITY,
                "VALIDATION_FAILED",
                Some("Use one exact warehouse, product and count date selection."),
            ),
            (
                path(&["count-1"]),
                Some("warehouseId=x"),
                StatusCode::UNPROCESSABLE_ENTITY,
                "VALIDATION_FAILED",
                Some("Use one exact warehouse, product and count date selection."),
            ),
            (
                path(&["count-1", "flow"]),
                Some("warehouseId=x"),
                StatusCode::UNPROCESSABLE_ENTITY,
                "VALIDATION_FAILED",
                Some("The record Flow does not accept a selection query."),
            ),
            (
                path(&["masters"]),
                None,
                StatusCode::NOT_FOUND,
                "NOT_FOUND",
                Some("Pos initial physical stock route not found."),
            ),
            (
                path(&["masters", "flow"]),
                None,
                StatusCode::NOT_FOUND,
                "NOT_FOUND",
                Some("Pos initial physical stock route not found."),
            ),
            (
                path(&["count-1", "submit"]),
                None,
                StatusCode::NOT_FOUND,
                "NOT_FOUND",
                Some("Pos initial physical stock route not found."),
            ),
            (
                path(&["count-1", "flow", "extra"]),
                None,
                StatusCode::NOT_FOUND,
                "NOT_FOUND",
                Some("Pos initial physical stock route not found."),
            ),
        ];
        for (segments, query, want_status, want_code, want_message) in cases {
            let response = state.read(&headers(), "acme", &segments, query).await;
            assert_eq!(response.status(), want_status, "{segments:?} {query:?}");
            assert_eq!(
                response.headers().get(header::CACHE_CONTROL),
                None,
                "errors carry no success cache header"
            );
            let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
            let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            let (code, message) = error_code(&value);
            assert_eq!(code, want_code, "{segments:?} {query:?}");
            if let Some(want) = want_message {
                assert_eq!(message, want, "{segments:?} {query:?}");
            }
        }
        assert!(
            seen(&probe).is_empty(),
            "rejections must not reach the backend"
        );
    });
}

#[test]
fn get_flow_passes_through_and_shape_guards_fail_closed() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let state = state_for(probe.clone());
        let (status, value) = read_reply(&state, &headers(), &["count-1", "flow"], None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            value["data"],
            serde_json::json!({"kind": "stock_count", "recordId": "count-1", "recordVersion": 1, "version": 0})
        );
        assert_eq!(seen(&probe).len(), 1);

        let wrong_kind = Arc::new(Probe {
            flow_kind: Some("order"),
            ..Probe::default()
        });
        let (status, value) = read_reply(
            &state_for(wrong_kind),
            &headers(),
            &["count-1", "flow"],
            None,
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            error_code(&value).0,
            "POS_INITIAL_PHYSICAL_STOCK_SOURCE_INVALID"
        );

        let wrong_record = Arc::new(Probe {
            flow_record: Some("count-2".into()),
            ..Probe::default()
        });
        let (status, _) = read_reply(
            &state_for(wrong_record),
            &headers(),
            &["count-1", "flow"],
            None,
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);

        let wrong_company = Arc::new(Probe {
            view_company: Some("other"),
            ..Probe::default()
        });
        let (status, value) = read_reply(&state_for(wrong_company), &headers(), &[], None).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            error_code(&value).0,
            "POS_INITIAL_PHYSICAL_STOCK_SOURCE_INVALID"
        );
    });
}

#[test]
fn post_create_forwards_parsed_input_and_returns_201() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let state = state_for(probe.clone());
        let response = state.execute(&headers(), "acme", &[], &create_body()).await;
        assert_eq!(response.status(), StatusCode::CREATED);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            value,
            serde_json::json!({"data": {"id": "count-initial-stock-key-1", "status": "draft", "version": 1}})
        );
        let entries = seen(&probe);
        assert_eq!(entries.len(), 1);
        assert!(entries[0].contains("key=initial-stock-key-1"));
        assert!(entries[0].contains("warehouse=warehouse-1"));
        assert!(entries[0].contains("date=2026-09-02"));
        assert!(entries[0].contains("product=product-1"));
        assert!(entries[0].contains("lines=1"));
        assert!(entries[0].contains("allocations=0"));
        assert!(entries[0].contains("context=") && entries[0].contains(&"a".repeat(64)));

        // Allocations may be absent entirely (retained default []).
        let mut absent = create_value();
        absent["input"]["lines"][0]
            .as_object_mut()
            .unwrap()
            .remove("allocations");
        let (status, _) = exec_reply(&state, &headers(), &[], absent.to_string().as_bytes()).await;
        assert_eq!(status, StatusCode::CREATED);

        // A tracked allocation with trimmed identity and defaulted dates.
        let mut with_alloc = create_value();
        with_alloc["input"]["lines"][0]["allocations"] = serde_json::json!([{
            "lotCode": "  LOT-1 ", "countedQuantity": "2", "unitCost": "6"
        }]);
        let (status, _) =
            exec_reply(&state, &headers(), &[], with_alloc.to_string().as_bytes()).await;
        assert_eq!(status, StatusCode::CREATED);
        assert!(seen(&probe).last().unwrap().contains("allocations=1"));
    });
}

#[test]
fn post_create_key_json_and_schema_rejections() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let state = state_for(probe.clone());

        let mut no_key = headers();
        no_key.remove("idempotency-key");
        let (status, value) = exec_reply(&state, &no_key, &[], &create_body()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            error_code(&value),
            ("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
        );

        let mut short_key = headers();
        short_key.insert("idempotency-key", HeaderValue::from_static("abc"));
        let (status, value) = exec_reply(&state, &short_key, &[], &create_body()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(error_code(&value).0, "COMMAND_KEY_REQUIRED");

        let (status, value) = exec_reply(&state, &headers(), &[], b"{not json").await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(error_code(&value), ("INVALID_JSON", "Use valid JSON."));

        let mutations: Vec<serde_json::Value> = {
            let mut many = create_value();
            let alloc = serde_json::json!({"countedQuantity": "1"});
            many["input"]["lines"][0]["allocations"] = serde_json::Value::Array(vec![alloc; 501]);
            let mut cases: Vec<serde_json::Value> = Vec::new();
            let mut case = create_value();
            case["expectedVersion"] = serde_json::json!(1);
            cases.push(case);
            let mut case = create_value();
            case["contextKey"] = serde_json::json!("A".repeat(64));
            cases.push(case);
            let mut case = create_value();
            case["contextKey"] = serde_json::json!("short");
            cases.push(case);
            let mut case = create_value();
            case["extra"] = serde_json::json!(1);
            cases.push(case);
            let mut case = create_value();
            case["input"]["expectedVersion"] = serde_json::json!(0);
            cases.push(case);
            let mut case = create_value();
            case["input"]["lines"][0]["extra"] = serde_json::json!(1);
            cases.push(case);
            let mut case = create_value();
            case["input"]["lines"][0]["countedQuantity"] = serde_json::json!("1.2345");
            cases.push(case);
            let mut case = create_value();
            case["input"]["lines"][0]["unitCost"] = serde_json::json!("1.234");
            cases.push(case);
            let mut case = create_value();
            case["input"]["reason"] = serde_json::json!("  ab ");
            cases.push(case);
            let mut case = create_value();
            case["input"]["countDate"] = serde_json::json!("2026-02-30");
            cases.push(case);
            let mut case = create_value();
            case["input"]["lines"] = serde_json::json!([]);
            cases.push(case);
            let mut case = create_value();
            let line = case["input"]["lines"][0].clone();
            case["input"]["lines"] = serde_json::json!([line.clone(), line]);
            cases.push(case);
            let mut case = create_value();
            case["input"]["lines"][0]["allocations"] =
                serde_json::json!([{"countedQuantity": "1", "extra": 1}]);
            cases.push(case);
            cases.push(many);
            cases
        };
        for case in mutations {
            let (status, value) =
                exec_reply(&state, &headers(), &[], case.to_string().as_bytes()).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{case}");
            assert_eq!(error_code(&value).0, "VALIDATION_FAILED", "{case}");
        }
        assert!(
            seen(&probe).is_empty(),
            "schema failures must not reach the backend"
        );
    });
}

#[test]
fn post_origin_precedes_path_gate_and_get_ignores_origin() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let state = state_for(probe.clone());
        let mut wrong_origin = headers();
        wrong_origin.insert(
            "origin",
            HeaderValue::from_static("https://other.example.test"),
        );
        // Origin is checked before the path gate (retained TS order).
        let (status, value) = exec_reply(&state, &wrong_origin, &["masters"], &create_body()).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            error_code(&value),
            (
                "ORIGIN_FORBIDDEN",
                "Use the application origin for this action."
            )
        );
        // A missing Origin is admitted (non-browser clients).
        let mut no_origin = headers();
        no_origin.remove("origin");
        let (status, _) = exec_reply(&state, &no_origin, &[], &create_body()).await;
        assert_eq!(status, StatusCode::CREATED);
        // GET never reads Origin in the retained route.
        let (status, _) = read_reply(&state, &wrong_origin, &[], None).await;
        assert_eq!(status, StatusCode::OK);
    });
}

#[test]
fn post_flow_assign_defaults_and_receipt() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let state = state_for(probe.clone());
        let (status, value) =
            exec_reply(&state, &headers(), &["count-1", "flow"], &flow_body()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            value,
            serde_json::json!({"data": {"id": "count-1", "version": 2}})
        );
        assert!(seen(&probe)[0].contains("save=false"));

        let explicit_false = serde_json::json!({
            "stepKey": "draft", "userId": "user-1", "expectedVersion": 0,
            "recordVersion": 1, "reason": "Manager prepared the count",
            "saveDefault": false
        })
        .to_string()
        .into_bytes();
        let (status, _) =
            exec_reply(&state, &headers(), &["count-1", "flow"], &explicit_false).await;
        assert_eq!(status, StatusCode::OK);

        for bad in [
            serde_json::json!({"stepKey": "draft", "userId": "user-1", "expectedVersion": 0, "recordVersion": 1, "reason": "Manager prepared the count", "saveDefault": true}),
            serde_json::json!({"stepKey": "", "userId": "user-1", "expectedVersion": 0, "recordVersion": 1, "reason": "Manager prepared the count"}),
            serde_json::json!({"stepKey": "draft", "userId": "user-1", "expectedVersion": -1, "recordVersion": 1, "reason": "Manager prepared the count"}),
            serde_json::json!({"stepKey": "draft", "userId": "user-1", "expectedVersion": 0, "recordVersion": 0, "reason": "Manager prepared the count"}),
            serde_json::json!({"stepKey": "draft", "userId": "user-1", "expectedVersion": 0, "recordVersion": 1, "reason": "  x "}),
            serde_json::json!({"stepKey": "draft", "userId": "user-1", "expectedVersion": 0, "recordVersion": 1, "reason": "Manager prepared the count", "extra": 1}),
        ] {
            let (status, value) = exec_reply(
                &state,
                &headers(),
                &["count-1", "flow"],
                bad.to_string().as_bytes(),
            )
            .await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
            assert_eq!(error_code(&value).0, "VALIDATION_FAILED", "{bad}");
        }
        assert_eq!(
            seen(&probe).len(),
            2,
            "only the two valid assigns reach the backend"
        );
    });
}

#[test]
fn post_transitions_actions_receipts_and_path_gate() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let state = state_for(probe.clone());
        for (name, status_after) in [
            ("submit", "submitted"),
            ("approve", "approved"),
            ("post", "posted"),
            ("reject", "rejected"),
            ("cancel", "cancelled"),
        ] {
            let (status, value) =
                exec_reply(&state, &headers(), &["count-1", name], &action_body()).await;
            assert_eq!(status, StatusCode::OK, "{name}");
            assert_eq!(value["data"]["id"], "count-1", "{name}");
            assert_eq!(value["data"]["status"], status_after, "{name}");
            assert_eq!(value["data"]["version"], 3, "{name}");
        }
        assert_eq!(seen(&probe).len(), 5);

        for segments in [
            &["count-1"][..],
            &["count-1", "update"][..],
            &["masters", "submit"][..],
            &["count-1", "flow", "extra"][..],
        ] {
            let (status, value) = exec_reply(&state, &headers(), segments, &action_body()).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{segments:?}");
            assert_eq!(
                error_code(&value),
                ("NOT_FOUND", "Pos initial physical stock route not found.")
            );
        }
        for bad in [
            serde_json::json!({"expectedVersion": 0}),
            serde_json::json!({"expectedVersion": 1, "attachmentSetIds": ["a","b","c","d","e","f","g","h","i","j","k"]}),
            serde_json::json!({"expectedVersion": 1, "attachmentSetIds": [""]}),
            serde_json::json!({"expectedVersion": 1, "reason": "  x ", "extra": 1}),
        ] {
            let (status, value) = exec_reply(
                &state,
                &headers(),
                &["count-1", "submit"],
                bad.to_string().as_bytes(),
            )
            .await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
            assert_eq!(error_code(&value).0, "VALIDATION_FAILED", "{bad}");
        }
        assert_eq!(seen(&probe).len(), 5);
    });
}

#[test]
fn backend_receipt_guards_errors_and_target_resolution() {
    sqlx::test_block_on(async {
        // Create receipt must derive count-{key} in draft.
        let bad_create = Arc::new(Probe {
            create_id: Some("count-other".into()),
            ..Probe::default()
        });
        let (status, value) =
            exec_reply(&state_for(bad_create), &headers(), &[], &create_body()).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            error_code(&value).0,
            "NATIVE_INVENTORY_COUNT_RESPONSE_INVALID"
        );

        let bad_transition = Arc::new(Probe {
            transition_id: Some("count-2".into()),
            ..Probe::default()
        });
        let (status, value) = exec_reply(
            &state_for(bad_transition),
            &headers(),
            &["count-1", "submit"],
            &action_body(),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            error_code(&value).0,
            "NATIVE_INVENTORY_COUNT_RESPONSE_INVALID"
        );

        let bad_assign = Arc::new(Probe {
            assign_id: Some("count-2".into()),
            ..Probe::default()
        });
        let (status, value) = exec_reply(
            &state_for(bad_assign),
            &headers(),
            &["count-1", "flow"],
            &flow_body(),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            error_code(&value).0,
            "NATIVE_INVENTORY_COUNT_RESPONSE_INVALID"
        );

        // Backend business errors pass through with their kind/code/message.
        let failing = Arc::new(Probe {
            fail: Some(BusinessError::new(
                FailureKind::Forbidden,
                "POS_INITIAL_PHYSICAL_STOCK_SETUP_REQUIRED",
                "Configure the real POS posting mapping first.",
            )),
            ..Probe::default()
        });
        let (status, value) =
            exec_reply(&state_for(failing), &headers(), &[], &create_body()).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            error_code(&value),
            (
                "POS_INITIAL_PHYSICAL_STOCK_SETUP_REQUIRED",
                "Configure the real POS posting mapping first."
            )
        );

        let probe = Arc::new(Probe::default());
        let state = state_for(probe.clone());
        let mut unknown_host = headers();
        unknown_host.insert("host", HeaderValue::from_static("other.example.test"));
        let (status, value) = read_reply(&state, &unknown_host, &[], None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            error_code(&value),
            ("NOT_FOUND", "Pos initial physical stock route not found.")
        );

        let mut no_company = headers();
        no_company.remove("x-erpx-context-company");
        let (status, value) = read_reply(&state, &no_company, &[], None).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(error_code(&value).0, "VALIDATION_FAILED");
        assert!(seen(&probe).is_empty());
    });
}

#[test]
fn oversized_post_body_is_rejected_after_the_key_gate() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let state = state_for(probe.clone());
        let oversized = vec![b'x'; 2 * 1024 * 1024 + 1];
        let (status, value) = exec_reply(&state, &headers(), &[], &oversized).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(error_code(&value).0, "VALIDATION_FAILED");
        assert!(seen(&probe).is_empty());
    });
}
