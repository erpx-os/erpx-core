use super::*;
use super::guard::{company_plan_guard, plan_guard};
use super::plan::{company_plan_lock, company_plan_read, plan_lock, plan_read, write};
use serde_json::json;
use std::sync::Mutex;
use crate::domain::native_command::{ActorScope, test_actor};

mod guard;

    struct ProbeBackend {
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl NativeCommandHttpBackend for ProbeBackend {
        fn execute<'a>(&'a self, request: NativeCommandHttpRequest<'a>) -> NativeCommandHttpFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(request.command.kind.clone());
                Ok(json!({}))
            })
        }
    }

    struct ProbeExecutor {
        seen: Arc<Mutex<Vec<String>>>,
        result: Value,
        deny: bool,
    }

    impl InventoryPlanExecutePort for ProbeExecutor {
        fn execute_plan<'a>(&'a self, request: InventoryPlanExecuteRequest<'a>) -> InventoryPlanExecuteFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.company_id,
                    request.kind,
                    serde_json::to_string(request.values).unwrap_or_default()
                ));
                if self.deny {
                    return Err(BusinessError::new(FailureKind::Forbidden, "PLAN_DENIED", "Denied."));
                }
                Ok(self.result.clone())
            })
        }
    }

    fn plan_state(
        plan_executor: Option<Arc<dyn InventoryPlanExecutePort>>,
    ) -> (Arc<AppState>, Arc<Mutex<Vec<String>>>) {
        plan_state_with_origins(
            plan_executor,
            BTreeMap::from([(
                "company-1".to_owned(),
                "https://acme.example.test".to_owned(),
            )]),
        )
    }

    fn plan_state_with_origins(
        plan_executor: Option<Arc<dyn InventoryPlanExecutePort>>,
        company_origins: BTreeMap<String, String>,
    ) -> (Arc<AppState>, Arc<Mutex<Vec<String>>>) {
        let backend_seen = Arc::new(Mutex::new(Vec::new()));
        let mut targets = BTreeMap::new();
        targets.insert(
            ("acme.example.test".to_owned(), "acme".to_owned()),
            NativeCommandHttpTarget {
                host: "acme.example.test".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.example.test".to_owned(),
                backend: Arc::new(ProbeBackend { seen: backend_seen.clone() }),
            },
        );
        let mut companies = BTreeMap::new();
        companies.insert(
            "company-1".to_owned(),
            Arc::new(ProbeBackend { seen: backend_seen.clone() }) as Arc<dyn NativeCommandHttpBackend>,
        );
        (
            Arc::new(AppState {
                targets,
                companies,
                company_origins,
                plan_executor,
            }),
            backend_seen,
        )
    }

    fn make_executor(
        result: Value,
        deny: bool,
    ) -> (Arc<dyn InventoryPlanExecutePort>, Arc<Mutex<Vec<String>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        (
            Arc::new(ProbeExecutor {
                seen: seen.clone(),
                result,
                deny,
            }),
            seen,
        )
    }

    fn post_plan(host: &str, origin: Option<&str>, body: &str, key: Option<&str>) -> Request {
        use erpx_platform_runtime_server::public::http_support::body::Body;
        let mut builder = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/inventory/command-plan")
            .header(header::HOST, host)
            .header(header::CONTENT_TYPE, "application/json")
            .header("x-erpx-context-user", "user-1")
            .header("x-erpx-context-company", "company-1")
            .header("x-erpx-context-assignment", "assignment-1")
            .header("x-erpx-context-revision", "1")
            .header("x-erpx-context-assignment-version", "1")
            .header(
                "x-erpx-context-permissions",
                "inventory.read,inventory.write",
            )
            .header("x-erpx-context-modules", "inventory");
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        if let Some(key) = key {
            builder = builder.header(KEY_HEADER.clone(), key);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    async fn planned_with(state: Arc<AppState>, slug: &str, request: Request) -> (u16, Value) {
        let response = plan_read(State(state), Path(slug.to_owned()), request).await;
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    async fn company_planned_with(state: Arc<AppState>, company_id: &str, request: Request) -> (u16, Value) {
        let response = company_plan_read(State(state), Path(company_id.to_owned()), request).await;
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    async fn guarded_with(state: Arc<AppState>, slug: &str, request: Request) -> (u16, Value) {
        let response = plan_guard(State(state), Path(slug.to_owned()), request).await;
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    async fn locked_with(state: Arc<AppState>, slug: &str, request: Request) -> (u16, Value) {
        let response = plan_lock(State(state), Path(slug.to_owned()), request).await;
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    async fn company_guarded_with(state: Arc<AppState>, company_id: &str, request: Request) -> (u16, Value) {
        let response = company_plan_guard(State(state), Path(company_id.to_owned()), request).await;
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    async fn company_locked_with(state: Arc<AppState>, company_id: &str, request: Request) -> (u16, Value) {
        let response = company_plan_lock(State(state), Path(company_id.to_owned()), request).await;
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn executed_read_returns_rows_with_full_payload() {
        let (executor, seen) = make_executor(json!({"rows": [{"status": "draft"}]}), false);
        let (state, backend_seen) = plan_state(Some(executor));
        let body = r#"{"kind":"inventory_rd_count_status","values":["count-1","company-1"]}"#;
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), body, None),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["status"], "draft");
        assert_eq!(
            payload["data"]["statements"][0]["sql"],
            "SELECT status FROM inventory_counts WHERE id=? AND company_id=?"
        );
        assert_eq!(payload["data"]["statements"][0]["values"], json!(["count-1", "company-1"]));
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["acme.example.test|acme|company-1|inventory_rd_count_status|[\"count-1\",\"company-1\"]"]
        );
        assert!(backend_seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn write_kinds_return_caller_unit_plan_without_executor_execution() {
        let (executor, seen) = make_executor(json!({"affected": 1}), false);
        let (state, _) = plan_state(Some(executor));
        let body = r#"{"kind":"inventory_stmt_9","values":[5,10,"warehouse-1","product-1"]}"#;
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), body, None),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert!(payload["data"].get("affected").is_none(), "{payload}");
        assert_eq!(
            payload["data"]["statements"][0]["sql"],
            "UPDATE commerce_stock SET quantity_milli=quantity_milli+$1,value_minor=value_minor+$2,version=version+1 WHERE warehouse_id=$3 AND product_id=$4"
        );
        assert_eq!(payload["data"]["statements"][0]["values"], json!([5, 10, "warehouse-1", "product-1"]));
        assert!(seen.lock().unwrap().is_empty());
        let (executor, seen_attach) = make_executor(json!({"affected": 1}), false);
        let (state, _) = plan_state(Some(executor));
        let attach_body = r#"{"kind":"inventory_write_attachment_version_counts","values":[1700000000000,"count-1",1]}"#;
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), attach_body, None),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert!(payload["data"].get("affected").is_none(), "{payload}");
        assert!(seen_attach.lock().unwrap().is_empty());
        let (executor, seen_stmt) = make_executor(json!({"affected": 1}), false);
        let (state, _) = plan_state(Some(executor));
        let stmt_body = r#"{"kind":"inventory_stmt_1","values":["res-1","line-1","warehouse-1","product-1",500,1700003600000,"maker","fixture",1700000000000]}"#;
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), stmt_body, None),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert!(payload["data"].get("affected").is_none(), "{payload}");
        assert!(seen_stmt.lock().unwrap().is_empty());
        let (state, _) = plan_state(None);
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), body, None),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["statements"][0]["values"], json!([5, 10, "warehouse-1", "product-1"]));
    }

    #[tokio::test]
    async fn executed_guard_returns_allowed_and_assertion_statement() {
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let body = r#"{"kind":"inventory_guard_no_lot_balance","values":["lot-1","warehouse-1"],"operation":"count.post"}"#;
        let (status, payload) = guarded_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), body, Some("guard-key-1")),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["allowed"], true);
        assert!(payload["data"]["statements"][0]["sql"]
            .as_str()
            .unwrap()
            .starts_with("INSERT INTO command_assertions"));
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            json!(["guard-key-1", "count.post", "lot-1", "warehouse-1"])
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["acme.example.test|acme|company-1|inventory_guard_no_lot_balance|[\"lot-1\",\"warehouse-1\"]"]
        );
    }

    #[tokio::test]
    async fn executed_lock_returns_rows_and_affected_with_full_payload() {
        let (executor, seen) = make_executor(json!({"rows": [{"id": "count-1"}]}), false);
        let (state, backend_seen) = plan_state(Some(executor));
        let body = r#"{"kind":"inventory_lock_count_attachment_count","values":["count-1","company-1"]}"#;
        let (status, payload) = locked_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), body, None),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["id"], "count-1");
        assert_eq!(
            payload["data"]["statements"][0]["sql"],
            "SELECT id FROM inventory_counts WHERE id=? AND company_id=? FOR SHARE"
        );
        assert_eq!(payload["data"]["statements"][0]["values"], json!(["count-1", "company-1"]));
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert!(backend_seen.lock().unwrap().is_empty());
        let (executor, seen_table) = make_executor(json!({"affected": 0}), false);
        let (state, _) = plan_state(Some(executor));
        let table_body = r#"{"kind":"inventory_lock_company_package_grants","values":[]}"#;
        let (status, payload) = locked_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), table_body, None),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["affected"], 0);
        assert_eq!(seen_table.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn executed_company_read_carries_company_id() {
        let (executor, seen) = make_executor(json!({"rows": [{"status": "draft"}]}), false);
        let (state, _) = plan_state(Some(executor));
        let body = r#"{"kind":"inventory_rd_count_status","values":["count-1","company-1"]}"#;
        let (status, payload) = company_planned_with(
            state,
            "company-1",
            post_plan("acme.example.test", None, body, None),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["status"], "draft");
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["||company-1|inventory_rd_count_status|[\"count-1\",\"company-1\"]"]
        );
        let (executor, seen_missing) = make_executor(json!({"rows": []}), false);
        let (state, _) = plan_state(Some(executor));
        let (status, _) = company_planned_with(
            state,
            "company-unknown",
            post_plan("acme.example.test", None, body, None),
        )
        .await;
        assert_eq!(status, 404);
        assert!(seen_missing.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn text_bounds_count_unicode_scalars_at_http_entry() {
        let (executor, seen) = make_executor(json!({"rows": [{"status": "draft"}]}), false);
        let (state, _) = plan_state(Some(executor));
        let at_limit = "\u{1f600}".repeat(crate::domain::native_command::MAX_VALUE_BYTES - 2);
        let body = format!(
            r#"{{"kind":"inventory_rd_count_status","values":["{at_limit}","company-1"]}}"#
        );
        let (status, payload) = planned_with(
            state.clone(),
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), &body, None),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(seen.lock().unwrap().len(), 1);
        let over_limit = "\u{00e9}".repeat(crate::domain::native_command::MAX_VALUE_BYTES - 1);
        let body = format!(
            r#"{{"kind":"inventory_rd_count_status","values":["{over_limit}","company-1"]}}"#
        );
        let (status, payload) = planned_with(
            state.clone(),
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), &body, None),
        )
        .await;
        assert_eq!(status, 422, "{payload}");
        assert_eq!(seen.lock().unwrap().len(), 1);
        let write_body = format!(
            r#"{{"kind":"inventory_stmt_9","values":[5,10,"{over_limit}","product-1"]}}"#
        );
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), &write_body, None),
        )
        .await;
        assert_eq!(status, 422, "{payload}");
        assert!(decode(json!({"kind": "inventory_stmt_9", "values": [5, 10, over_limit, "product-1"]})).is_err());
        assert!(decode(json!({"kind": "inventory_stmt_9", "values": [5, 10, at_limit, "product-1"]})).is_ok());
    }

    #[tokio::test]
    async fn unknown_kinds_and_wrong_arity_never_execute() {
        let (executor, seen) = make_executor(json!({"rows": [{"id": "x"}]}), false);
        let (state, _) = plan_state(Some(executor));
        for body in [
            r#"{"kind":"inventory_rd_not_registered","values":["x"]}"#,
            r#"{"kind":"inventory_rd_count_status","values":["only"]}"#,
            r#"{"kind":"inventory_rd_count_status","values":["a","b","c"]}"#,
            r#"{"kind":"SELECT * FROM inventory_counts","values":["x"]}"#,
            r#"{"kind":"inventory_guard_no_lot_balance","values":["lot-1","warehouse-1"]}"#,
            r#"{"kind":"inventory_lock_company_package_grants","values":[]}"#,
        ] {
            let (status, _) = planned_with(
                state.clone(),
                "acme",
                post_plan("acme.example.test", Some("https://acme.example.test"), body, Some("guard-key-1")),
            )
            .await;
            assert_eq!(status, 422, "{body}");
        }
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn authorization_gates_precede_execution() {
        let (executor, seen) = make_executor(json!({"rows": [{"id": "x"}]}), false);
        let (state, _) = plan_state(Some(executor));
        let body = r#"{"kind":"inventory_rd_count_status","values":["count-1","company-1"]}"#;
        let (status, _) = planned_with(
            state.clone(),
            "acme",
            post_plan("other.example.test", Some("https://acme.example.test"), body, None),
        )
        .await;
        assert_eq!(status, 404);
        let (status, _) = planned_with(
            state.clone(),
            "unknown",
            post_plan("acme.example.test", Some("https://acme.example.test"), body, None),
        )
        .await;
        assert_eq!(status, 404);
        let (status, payload) = planned_with(
            state.clone(),
            "acme",
            post_plan("acme.example.test", Some("https://evil.example.test"), body, None),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(payload["error"]["code"], "ORIGIN_FORBIDDEN");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn executor_denial_and_invalid_rows_fail_closed() {
        let body = r#"{"kind":"inventory_rd_count_status","values":["count-1","company-1"]}"#;
        let (executor, seen) = make_executor(json!({"rows": [{"status": "draft"}]}), true);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), body, None),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(payload["error"]["code"], "PLAN_DENIED");
        assert!(payload["data"].get("rows").is_none());
        assert_eq!(seen.lock().unwrap().len(), 1);
        let (executor, _) = make_executor(json!({"rows": [1, 2]}), false);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), body, None),
        )
        .await;
        assert_eq!(status, 503, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_PLAN_EXECUTE_UNAVAILABLE");
        let oversized_rows: Vec<Value> = (0..=crate::adapters::inventory_plan_execute::MAX_ROWS)
            .map(|_| json!({"id": 1}))
            .collect();
        let (executor, _) = make_executor(json!({"rows": oversized_rows}), false);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), body, None),
        )
        .await;
        assert_eq!(status, 503, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_PLAN_EXECUTE_UNAVAILABLE");
    }

    #[tokio::test]
    async fn plan_without_executor_fails_closed() {
        let (state, backend_seen) = plan_state(None);
        let body = r#"{"kind":"inventory_rd_count_status","values":["count-1","company-1"]}"#;
        let (status, payload) = planned_with(
            state.clone(),
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), body, None),
        )
        .await;
        assert_eq!(status, 503, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_PLAN_EXECUTE_UNAVAILABLE");
        assert!(payload.get("data").is_none(), "{payload}");
        let (status, payload) = company_planned_with(
            state.clone(),
            "company-1",
            post_plan("acme.example.test", None, body, None),
        )
        .await;
        assert_eq!(status, 503, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_PLAN_EXECUTE_UNAVAILABLE");
        let guard_body = r#"{"kind":"inventory_guard_no_lot_balance","values":["lot-1","warehouse-1"],"operation":"count.post"}"#;
        let (status, payload) = guarded_with(
            state.clone(),
            "acme",
            post_plan(
                "acme.example.test",
                Some("https://acme.example.test"),
                guard_body,
                Some("guard-key-1"),
            ),
        )
        .await;
        assert_eq!(status, 503, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_PLAN_EXECUTE_UNAVAILABLE");
        let lock_body = r#"{"kind":"inventory_lock_company_package_grants","values":[]}"#;
        let (status, payload) = locked_with(
            state.clone(),
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), lock_body, None),
        )
        .await;
        assert_eq!(status, 503, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_PLAN_EXECUTE_UNAVAILABLE");
        let (status, payload) = company_guarded_with(
            state.clone(),
            "company-1",
            post_plan(
                "acme.example.test",
                Some("https://acme.example.test"),
                guard_body,
                Some("guard-key-1"),
            ),
        )
        .await;
        assert_eq!(status, 503, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_PLAN_EXECUTE_UNAVAILABLE");
        let (status, payload) = company_locked_with(
            state.clone(),
            "company-1",
            post_plan("acme.example.test", None, lock_body, None),
        )
        .await;
        assert_eq!(status, 503, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_PLAN_EXECUTE_UNAVAILABLE");
        assert!(backend_seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn missing_origin_and_missing_actor_fail_closed() {
        let (executor, seen) = make_executor(json!({"rows": [{"id": "x"}]}), false);
        let (state, _) = plan_state(Some(executor));
        let body = r#"{"kind":"inventory_rd_count_status","values":["count-1","company-1"]}"#;
        let (status, payload) = planned_with(
            state.clone(),
            "acme",
            post_plan("acme.example.test", None, body, None),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(payload["error"]["code"], "ORIGIN_FORBIDDEN");
        assert!(seen.lock().unwrap().is_empty());
        assert!(actor(&HeaderMap::new()).is_err());
        let forged = crate::domain::native_command::fingerprint("inventory_stmt_9", &[json!(1)]);
        let mut command = NativeCommand {
            kind: "inventory_stmt_9".into(),
            values: vec![json!(1)],
            now: 0,
            operation: Some("count.post".into()),
            record_id: Some("count-1".into()),
            request_hash: Some("0".repeat(64)),
            result: Some(json!({})),
            authority: Some(json!({})),
        };
        assert!(envelope(&command).is_err());
        command.request_hash = Some(forged);
        assert!(envelope(&command).is_ok());
        assert_eq!(seen.lock().unwrap().len(), 0);
    }

    async fn executed_with(state: Arc<AppState>, slug: &str, request: Request) -> (u16, Value) {
        let response = write(State(state), Path(slug.to_owned()), request).await;
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    fn header_map(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        use erpx_platform_runtime_server::public::http_support::HeaderValue;
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.insert(
                HeaderName::from_static(name),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        headers
    }

    fn stamped_headers() -> HeaderMap {
        header_map(&[
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-revision", "2"),
            ("x-erpx-context-assignment-version", "3"),
            ("x-erpx-context-permissions", "inventory.read"),
            ("x-erpx-context-modules", "inventory"),
        ])
    }

    #[test]
    fn headers_or_session_keeps_header_validation_when_stamped() {
        let branch = HeaderName::from_static("x-erpx-workspace-branch");
        let built = ActorScope::from_headers_or_session(
            &stamped_headers(),
            branch.clone(),
            Some(test_actor()),
        )
        .unwrap();
        assert_eq!(built.user, "user-1");
        let mut missing_modules = stamped_headers();
        missing_modules.remove("x-erpx-context-modules");
        let error = ActorScope::from_headers_or_session(
            &missing_modules,
            branch.clone(),
            Some(test_actor()),
        )
        .unwrap_err();
        assert_eq!(error.code, "INVENTORY_ACTOR_INVALID");
        let mut duplicated = stamped_headers();
        duplicated.append(
            HeaderName::from_static("x-erpx-context-user"),
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                "user-2",
            ),
        );
        let error =
            ActorScope::from_headers_or_session(&duplicated, branch, Some(test_actor())).unwrap_err();
        assert_eq!(error.code, "INVENTORY_ACTOR_INVALID");
    }

    #[test]
    fn headers_or_session_derives_actor_from_session_without_owner_headers() {
        let branch = HeaderName::from_static("x-erpx-workspace-branch");
        let built =
            ActorScope::from_headers_or_session(&HeaderMap::new(), branch.clone(), Some(test_actor()))
                .unwrap();
        assert_eq!(built.assignment, "assignment-1");
        assert_eq!(built.revision, 2);
        let cas_headers = header_map(&[
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-revision", "2"),
            ("x-erpx-context-assignment-version", "3"),
        ]);
        let built =
            ActorScope::from_headers_or_session(&cas_headers, branch.clone(), Some(test_actor()))
                .unwrap();
        assert_eq!(built.company, "company-1");
        let stale = header_map(&[
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-revision", "99"),
            ("x-erpx-context-assignment-version", "3"),
        ]);
        let error =
            ActorScope::from_headers_or_session(&stale, branch.clone(), Some(test_actor()))
                .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        let partial = header_map(&[("x-erpx-context-revision", "2")]);
        let error =
            ActorScope::from_headers_or_session(&partial, branch, Some(test_actor())).unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    }

    #[test]
    fn headers_or_session_without_session_stays_unauthenticated() {
        let branch = HeaderName::from_static("x-erpx-workspace-branch");
        let error =
            ActorScope::from_headers_or_session(&HeaderMap::new(), branch, None).unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, "INVENTORY_ACTOR_INVALID");
    }
