use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, StatusCode, body::to_bytes, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_pos_server::public::initial_physical_stock_http::{
    Action, AssignFlowRequest, BranchChoice, CAPABILITIES, CountReceipt, CreateRequest,
    FlowAssignReceipt, FlowRequest, INITIAL_STOCK_BASE_PATH, INITIAL_STOCK_PATH,
    InitialStockHttpFuture, PosInitialStockHttpBackend, PosInitialStockHttpState,
    PosInitialStockHttpTarget, ProductChoice, Readiness, Record, Selection, SelectionView,
    TransitionRequest, Unavailable, View, WarehouseChoice, WorkspaceRequest, classify_get,
    classify_post, initial_physical_stock_accounting_locks, pos_initial_stock_router,
};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Probe {
    seen: Arc<Mutex<Vec<String>>>,
    fail: Option<BusinessError>,
    company: Option<&'static str>,
    wrong_view_company: bool,
    wrong_flow: bool,
    bad_receipt: bool,
}

fn view(selection: &Selection) -> View {
    View {
        company_id: "company".to_owned(),
        available: true,
        currency: Some("THB".to_owned()),
        document_currency: Some("THB".to_owned()),
        context_key: Some("a".repeat(64)),
        unavailable_reason: None,
        can_prepare: true,
        can_create_warehouse: false,
        can_create_product: false,
        selection: SelectionView {
            warehouse_id: selection.warehouse_id.clone(),
            product_id: selection.product_id.clone(),
            count_date: selection.count_date.clone(),
        },
        readiness: Readiness {
            schema_available: true,
            posting_configured: true,
            accounting_approved: true,
            variance_account_available: true,
            posting_period_available: true,
        },
        warehouses: vec![WarehouseChoice {
            id: "wh-1".to_owned(),
            name: "Main warehouse".to_owned(),
            branch_id: "br-1".to_owned(),
        }],
        branches: vec![BranchChoice {
            id: "br-1".to_owned(),
            name: "Main branch".to_owned(),
        }],
        products: vec![ProductChoice {
            id: "prod-1".to_owned(),
            sku: "SKU-1".to_owned(),
            name: "Coffee beans".to_owned(),
            unit: "kg".to_owned(),
            tracking_mode: "lot".to_owned(),
        }],
        record: None,
    }
}

impl PosInitialStockHttpBackend for Probe {
    fn company_id(&self) -> &str {
        self.company.unwrap_or("company")
    }

    fn workspace<'a>(&'a self, request: WorkspaceRequest<'a>) -> InitialStockHttpFuture<'a, View> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "workspace|{}|{}|{}|{}|{}|{}",
                request.host,
                request.holding_slug,
                request.selection.warehouse_id.as_deref().unwrap_or("-"),
                request.selection.product_id.as_deref().unwrap_or("-"),
                request.selection.count_date.as_deref().unwrap_or("-"),
                request.selection.count_id.as_deref().unwrap_or("-"),
            ));
            if let Some(error) = self.fail.clone() {
                return Err(error);
            }
            let mut value = view(request.selection);
            if self.wrong_view_company {
                value.company_id = "wrong".to_owned();
            }
            Ok(value)
        })
    }

    fn flow<'a>(
        &'a self,
        request: FlowRequest<'a>,
    ) -> InitialStockHttpFuture<'a, serde_json::Value> {
        Box::pin(async move {
            self.seen
                .lock()
                .unwrap()
                .push(format!("flow|{}|{}", request.host, request.count_id));
            if let Some(error) = self.fail.clone() {
                return Err(error);
            }
            Ok(serde_json::json!({
                "kind": "stock_count",
                "recordId": if self.wrong_flow { "count-other" } else { request.count_id },
            }))
        })
    }

    fn create<'a>(
        &'a self,
        request: CreateRequest<'a>,
    ) -> InitialStockHttpFuture<'a, CountReceipt> {
        Box::pin(async move {
            let line = &request.input.lines[0];
            self.seen.lock().unwrap().push(format!(
                "create|{}|{}|{}|{}|{}|{}|{}|{}",
                request.key,
                request.input.warehouse_id,
                line.product_id,
                request.input.count_date,
                request.input.reason,
                line.counted_quantity,
                line.unit_cost.as_deref().unwrap_or("-"),
                line.allocations
                    .first()
                    .and_then(|lot| lot.lot_code.as_deref())
                    .unwrap_or("-"),
            ));
            if let Some(error) = self.fail.clone() {
                return Err(error);
            }
            Ok(CountReceipt {
                id: if self.bad_receipt {
                    "count-other".to_owned()
                } else {
                    format!("count-{}", request.key)
                },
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
                "assign|{}|{}|{}|{}|{}|{}|{}",
                request.key,
                request.count_id,
                request.input.step_key,
                request.input.user_id,
                request.input.expected_version,
                request.input.record_version,
                request.input.save_default,
            ));
            if let Some(error) = self.fail.clone() {
                return Err(error);
            }
            Ok(FlowAssignReceipt {
                id: if self.bad_receipt {
                    "count-other".to_owned()
                } else {
                    request.count_id.to_owned()
                },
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
                "transition|{}|{}|{}|{}",
                request.key,
                request.count_id,
                request.action.name(),
                request.input.expected_version,
            ));
            if let Some(error) = self.fail.clone() {
                return Err(error);
            }
            Ok(CountReceipt {
                id: if self.bad_receipt {
                    "count-other".to_owned()
                } else {
                    request.count_id.to_owned()
                },
                status: request.action.status_after().to_owned(),
                version: request.input.expected_version + 1,
            })
        })
    }
}

fn target(backend: Arc<dyn PosInitialStockHttpBackend>) -> PosInitialStockHttpTarget {
    PosInitialStockHttpTarget {
        host: "acme.example.test".to_owned(),
        holding_slug: "acme".to_owned(),
        origin: "https://acme.example.test".to_owned(),
        backend,
    }
}

fn headers(overrides: &[(&'static str, &'static str)]) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in [
        ("host", "acme.example.test"),
        ("origin", "https://acme.example.test"),
        ("idempotency-key", "initial-stock-0001"),
        ("x-erpx-context-company", "company"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    for (name, value) in overrides {
        headers.insert(*name, HeaderValue::from_static(value));
    }
    headers
}

async fn get(
    state: &PosInitialStockHttpState,
    headers: &HeaderMap,
    path: &[String],
    query: Option<&str>,
) -> (StatusCode, serde_json::Value) {
    let response = state.read(headers, "acme", path, query).await;
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn post(
    state: &PosInitialStockHttpState,
    headers: &HeaderMap,
    path: &[String],
    body: &[u8],
) -> (StatusCode, serde_json::Value) {
    let response = state.execute(headers, "acme", path, body).await;
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

fn create_body() -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "expectedVersion": 0,
        "contextKey": "a".repeat(64),
        "input": {
            "warehouseId": "wh-1",
            "countDate": "2027-01-15",
            "reason": "  Opening physical count  ",
            "lines": [{
                "productId": "prod-1",
                "countedQuantity": "10.500",
                "unitCost": "25.00",
                "allocations": [{"lotCode": "LOT-1", "countedQuantity": "10.500"}]
            }]
        }
    }))
    .unwrap()
}

fn flow_body() -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "stepKey": "approval-1",
        "userId": "user-1",
        "expectedVersion": 0,
        "recordVersion": 1,
        "reason": "Assign approver"
    }))
    .unwrap()
}

fn path(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_owned()).collect()
}

#[test]
fn paths_capabilities_and_classification_are_exact() {
    assert_eq!(
        INITIAL_STOCK_BASE_PATH,
        "/api/v1/holdings/{holding_slug}/pos/initial-physical-stock"
    );
    assert_eq!(
        INITIAL_STOCK_PATH,
        "/api/v1/holdings/{holding_slug}/pos/initial-physical-stock/{*path}"
    );
    assert_eq!(
        CAPABILITIES,
        ["pos.sales", "inventory.stock-core", "finance.pos-posting"]
    );
    assert_eq!(
        Record::value(&Record {
            id: "count-1".to_owned(),
            number: "SC-1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            count_date: "2027-01-15".to_owned(),
            reason: "Opening count".to_owned(),
            warehouse_id: "wh-1".to_owned(),
            warehouse_name: "Main warehouse".to_owned(),
            product_id: "prod-1".to_owned(),
            sku: "SKU-1".to_owned(),
            product_name: "Coffee beans".to_owned(),
            unit: "kg".to_owned(),
            tracking_mode: "lot".to_owned(),
            counted_quantity: "10.500".to_owned(),
            counted_value: "262.50".to_owned(),
            unit_cost: None,
            lots: Vec::new(),
            journal_id: None,
            can_submit: true,
            can_approve: false,
            can_post: false,
            can_reject: false,
            can_cancel: true,
            decisions: Vec::new(),
        })["sourceKind"],
        "pos-initial-physical-stock-count"
    );
    assert_eq!(
        classify_get(&path(&["count-1", "flow"]), None).unwrap(),
        erpx_pos_server::public::initial_physical_stock_http::GetRoute::Flow("count-1".to_owned())
    );
    assert_eq!(
        classify_post(&path(&["count-1", "post"])).unwrap(),
        erpx_pos_server::public::initial_physical_stock_http::PostRoute::Transition(
            "count-1".to_owned(),
            Action::Post,
        )
    );
    assert!(classify_post(&path(&["masters", "products"])).is_err());
    assert!(classify_get(&path(&["masters"]), None).is_err());
    assert_eq!(Unavailable::SchemaRequired.as_str(), "schema-required");
    assert_eq!(initial_physical_stock_accounting_locks().len(), 1);
    assert!(!initial_physical_stock_accounting_locks()[0].is_empty());
}

#[test]
fn target_configuration_requires_distinct_exact_https_holdings() {
    let backend = Arc::new(Probe::default());
    assert!(pos_initial_stock_router(vec![target(backend.clone())]).is_ok());
    assert!(
        pos_initial_stock_router(vec![target(backend.clone()), target(backend.clone())]).is_err()
    );
    let other = Arc::new(Probe {
        company: Some("other-co"),
        ..Probe::default()
    });
    assert!(
        pos_initial_stock_router(vec![
            target(backend.clone()),
            PosInitialStockHttpTarget {
                backend: other,
                ..target(backend.clone())
            },
        ])
        .is_ok()
    );
    for origin in ["http://acme.example.test", "https://acme.example.test:0"] {
        assert!(
            pos_initial_stock_router(vec![PosInitialStockHttpTarget {
                origin: origin.to_owned(),
                ..target(backend.clone())
            }])
            .is_err(),
            "{origin}"
        );
    }
    for slug in ["", "Bad Slug", "ACME"] {
        assert!(
            pos_initial_stock_router(vec![PosInitialStockHttpTarget {
                holding_slug: slug.to_owned(),
                ..target(backend.clone())
            }])
            .is_err(),
            "{slug}"
        );
    }
    assert!(
        pos_initial_stock_router(vec![PosInitialStockHttpTarget {
            host: String::new(),
            ..target(backend.clone())
        }])
        .is_err()
    );
    assert!(
        pos_initial_stock_router(vec![target(Arc::new(Probe {
            company: Some(""),
            ..Probe::default()
        }))])
        .is_err()
    );
}

#[test]
fn workspace_get_forwards_exact_selection_and_returns_private_json() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let state = PosInitialStockHttpState::new(vec![target(probe.clone())]).unwrap();
        let response = state
            .read(
                &headers(&[("origin", "https://evil.example.test")]),
                "acme",
                &[],
                Some("warehouseId=wh-1&productId=prod-1&countDate=2027-01-15"),
            )
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        assert_eq!(
            response.headers().get(header::REFERRER_POLICY).unwrap(),
            "no-referrer"
        );
        assert_eq!(
            response
                .headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .unwrap(),
            "nosniff"
        );
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["data"]["companyId"], "company");
        assert_eq!(value["data"]["available"], true);
        assert_eq!(value["data"]["currency"], "THB");
        assert_eq!(value["data"]["contextKey"], "a".repeat(64));
        assert_eq!(value["data"]["unavailableReason"], serde_json::Value::Null);
        assert_eq!(value["data"]["canPrepare"], true);
        assert_eq!(value["data"]["selection"]["warehouseId"], "wh-1");
        assert_eq!(value["data"]["selection"]["productId"], "prod-1");
        assert_eq!(value["data"]["selection"]["countDate"], "2027-01-15");
        assert_eq!(value["data"]["readiness"]["schemaAvailable"], true);
        assert_eq!(value["data"]["readiness"]["postingPeriodAvailable"], true);
        assert_eq!(value["data"]["warehouses"][0]["branchId"], "br-1");
        assert_eq!(value["data"]["products"][0]["sku"], "SKU-1");
        assert_eq!(value["data"]["record"], serde_json::Value::Null);
        assert_eq!(
            probe.seen.lock().unwrap().as_slice(),
            ["workspace|acme.example.test|acme|wh-1|prod-1|2027-01-15|-"]
        );

        let (status, value) = get(&state, &headers(&[]), &path(&["count-1"]), None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            value["data"]["selection"]["warehouseId"],
            serde_json::Value::Null
        );
        assert_eq!(
            probe.seen.lock().unwrap().last().unwrap(),
            "workspace|acme.example.test|acme|-|-|-|count-1"
        );

        let (status, _) = get(&state, &headers(&[]), &[], Some("")).await;
        assert_eq!(status, StatusCode::OK);
    });
}

#[test]
fn workspace_get_rejects_bad_targets_queries_and_backend_failures() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let state = PosInitialStockHttpState::new(vec![target(probe.clone())]).unwrap();
        let unknown_slug = state.read(&headers(&[]), "other", &[], None).await;
        assert_eq!(unknown_slug.status(), StatusCode::NOT_FOUND);
        let (status, value) = get(
            &state,
            &headers(&[("host", "evil.example.test")]),
            &[],
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "NOT_FOUND");

        let mut missing = headers(&[]);
        missing.remove("x-erpx-context-company");
        let (status, value) = get(&state, &missing, &[], None).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "VALIDATION_FAILED");

        for (segments, query) in [
            (path(&[]), Some("warehouseId=wh-1&warehouseId=wh-2")),
            (path(&[]), Some("branchId=br-1")),
            (path(&[]), Some("countDate=2027-02-30")),
            (path(&[]), Some("countDate=")),
            (path(&["count-1"]), Some("warehouseId=wh-1")),
            (path(&["count-1", "flow"]), Some("warehouseId=wh-1")),
        ] {
            let (status, value) = get(&state, &headers(&[]), &segments, query).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{query:?}");
            assert_eq!(value["error"]["code"], "VALIDATION_FAILED", "{query:?}");
        }
        for segments in [
            path(&["masters"]),
            path(&["count-1", "unknown"]),
            path(&["a", "b", "c"]),
        ] {
            let (status, value) = get(&state, &headers(&[]), &segments, None).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert_eq!(value["error"]["code"], "NOT_FOUND");
        }
        assert!(probe.seen.lock().unwrap().is_empty());

        let failing = Arc::new(Probe {
            fail: Some(BusinessError::new(
                FailureKind::Conflict,
                "POS_INITIAL_STOCK_CONFLICT",
                "Synthetic changed source.",
            )),
            ..Probe::default()
        });
        let state = PosInitialStockHttpState::new(vec![target(failing)]).unwrap();
        let (status, value) = get(&state, &headers(&[]), &[], None).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(value["error"]["code"], "POS_INITIAL_STOCK_CONFLICT");

        let mismatched = Arc::new(Probe {
            wrong_view_company: true,
            ..Probe::default()
        });
        let state = PosInitialStockHttpState::new(vec![target(mismatched)]).unwrap();
        let (status, value) = get(&state, &headers(&[]), &[], None).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            value["error"]["code"],
            "POS_INITIAL_PHYSICAL_STOCK_SOURCE_INVALID"
        );
    });
}

#[test]
fn flow_get_returns_only_the_matching_stock_count_flow() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let state = PosInitialStockHttpState::new(vec![target(probe.clone())]).unwrap();
        let (status, value) = get(&state, &headers(&[]), &path(&["count-1", "flow"]), None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["kind"], "stock_count");
        assert_eq!(value["data"]["recordId"], "count-1");
        assert_eq!(
            probe.seen.lock().unwrap().as_slice(),
            ["flow|acme.example.test|count-1"]
        );

        let mismatched = Arc::new(Probe {
            wrong_flow: true,
            ..Probe::default()
        });
        let state = PosInitialStockHttpState::new(vec![target(mismatched)]).unwrap();
        let (status, value) = get(&state, &headers(&[]), &path(&["count-1", "flow"]), None).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            value["error"]["code"],
            "POS_INITIAL_PHYSICAL_STOCK_SOURCE_INVALID"
        );
    });
}

#[test]
fn create_post_parses_strict_input_and_returns_201_draft() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let state = PosInitialStockHttpState::new(vec![target(probe.clone())]).unwrap();
        let (status, value) = post(&state, &headers(&[]), &[], &create_body()).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(
            value,
            serde_json::json!({
                "data": {"id": "count-initial-stock-0001", "status": "draft", "version": 1}
            })
        );
        assert_eq!(
            probe.seen.lock().unwrap().as_slice(),
            [
                "create|initial-stock-0001|wh-1|prod-1|2027-01-15|Opening physical count|10.500|25.00|LOT-1"
            ]
        );
    });
}

#[test]
fn create_post_rejects_key_origin_json_and_schema_before_backend() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let state = PosInitialStockHttpState::new(vec![target(probe.clone())]).unwrap();

        let mut no_key = headers(&[]);
        no_key.remove("idempotency-key");
        let (status, value) = post(&state, &no_key, &[], &create_body()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "COMMAND_KEY_REQUIRED");

        let (status, value) = post(
            &state,
            &headers(&[("idempotency-key", "short")]),
            &[],
            &create_body(),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "COMMAND_KEY_REQUIRED");

        let (status, value) = post(
            &state,
            &headers(&[("origin", "https://evil.example.test")]),
            &[],
            &create_body(),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");

        let (status, value) = post(&state, &headers(&[]), &[], b"{not json").await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "INVALID_JSON");

        let oversized = vec![b'x'; 2 * 1024 * 1024 + 1];
        let (status, value) = post(&state, &headers(&[]), &[], &oversized).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "VALIDATION_FAILED");

        let base: serde_json::Value = serde_json::from_slice(&create_body()).unwrap();
        let mut extra = base.clone();
        extra
            .as_object_mut()
            .unwrap()
            .insert("extra".to_owned(), serde_json::json!(1));
        let mut version = base.clone();
        version["expectedVersion"] = serde_json::json!(1);
        let mut context = base.clone();
        context["contextKey"] = serde_json::json!("not-hex");
        let mut two_lines = base.clone();
        two_lines["input"]["lines"] = serde_json::json!([
            base["input"]["lines"][0].clone(),
            base["input"]["lines"][0].clone()
        ]);
        let mut short_reason = base.clone();
        short_reason["input"]["reason"] = serde_json::json!("tiny");
        let mut bad_quantity = base.clone();
        bad_quantity["input"]["lines"][0]["countedQuantity"] = serde_json::json!("1.0000");
        for variant in [
            extra,
            version,
            context,
            two_lines,
            short_reason,
            bad_quantity,
        ] {
            let body = serde_json::to_vec(&variant).unwrap();
            let (status, value) = post(&state, &headers(&[]), &[], &body).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{variant}");
            assert_eq!(value["error"]["code"], "VALIDATION_FAILED", "{variant}");
        }

        let (status, value) =
            post(&state, &headers(&[]), &path(&["count-1"]), &create_body()).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "NOT_FOUND");
        assert!(probe.seen.lock().unwrap().is_empty());

        let broken = Arc::new(Probe {
            bad_receipt: true,
            ..Probe::default()
        });
        let state = PosInitialStockHttpState::new(vec![target(broken)]).unwrap();
        let (status, value) = post(&state, &headers(&[]), &[], &create_body()).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            value["error"]["code"],
            "NATIVE_INVENTORY_COUNT_RESPONSE_INVALID"
        );
    });
}

#[test]
fn flow_assign_and_transitions_forward_and_validate_receipts() {
    sqlx::test_block_on(async {
        let probe = Arc::new(Probe::default());
        let state = PosInitialStockHttpState::new(vec![target(probe.clone())]).unwrap();

        let (status, value) = post(
            &state,
            &headers(&[]),
            &path(&["count-1", "flow"]),
            &flow_body(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            value,
            serde_json::json!({"data": {"id": "count-1", "version": 2}})
        );
        assert_eq!(
            probe.seen.lock().unwrap().as_slice(),
            ["assign|initial-stock-0001|count-1|approval-1|user-1|0|1|false"]
        );

        let action_body = br#"{"expectedVersion":1,"reason":"Ready"}"#;
        for (segment, status_after) in [
            ("submit", "submitted"),
            ("approve", "approved"),
            ("post", "posted"),
            ("reject", "rejected"),
            ("cancel", "cancelled"),
        ] {
            let (status, value) = post(
                &state,
                &headers(&[]),
                &path(&["count-1", segment]),
                action_body,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{segment}");
            assert_eq!(value["data"]["id"], "count-1", "{segment}");
            assert_eq!(value["data"]["status"], status_after, "{segment}");
            assert_eq!(value["data"]["version"], 2, "{segment}");
        }
        assert_eq!(
            probe.seen.lock().unwrap()[1..],
            [
                "transition|initial-stock-0001|count-1|submit|1",
                "transition|initial-stock-0001|count-1|approve|1",
                "transition|initial-stock-0001|count-1|post|1",
                "transition|initial-stock-0001|count-1|reject|1",
                "transition|initial-stock-0001|count-1|cancel|1",
            ]
        );

        let (status, _) = post(
            &state,
            &headers(&[]),
            &path(&["count-1", "publish"]),
            action_body,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let zero_version = br#"{"expectedVersion":0}"#;
        let (status, value) = post(
            &state,
            &headers(&[]),
            &path(&["count-1", "submit"]),
            zero_version,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "VALIDATION_FAILED");
        let bad_flow = serde_json::to_vec(&serde_json::json!({
            "stepKey": "approval-1",
            "userId": "user-1",
            "expectedVersion": 0,
            "recordVersion": 1,
            "reason": "Assign approver",
            "saveDefault": true
        }))
        .unwrap();
        let (status, value) = post(
            &state,
            &headers(&[]),
            &path(&["count-1", "flow"]),
            &bad_flow,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "VALIDATION_FAILED");

        let broken = Arc::new(Probe {
            bad_receipt: true,
            ..Probe::default()
        });
        let state = PosInitialStockHttpState::new(vec![target(broken)]).unwrap();
        let (status, value) = post(
            &state,
            &headers(&[]),
            &path(&["count-1", "submit"]),
            action_body,
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            value["error"]["code"],
            "NATIVE_INVENTORY_COUNT_RESPONSE_INVALID"
        );
        let (status, value) = post(
            &state,
            &headers(&[]),
            &path(&["count-1", "flow"]),
            &flow_body(),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            value["error"]["code"],
            "NATIVE_INVENTORY_COUNT_RESPONSE_INVALID"
        );
    });
}
