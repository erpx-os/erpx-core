use super::*;
use crate::adapters::transit_guard::require_guard;

    #[tokio::test]
    async fn executed_company_guard_and_lock_carry_company_id() {
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let guard_body = r#"{"kind":"inventory_guard_no_lot_balance","values":["lot-1","warehouse-1"],"operation":"count.post"}"#;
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
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["allowed"], true);
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            json!(["guard-key-1", "count.post", "lot-1", "warehouse-1"])
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["||company-1|inventory_guard_no_lot_balance|[\"lot-1\",\"warehouse-1\"]"]
        );
        let (status, payload) = company_guarded_with(
            state.clone(),
            "company-1",
            post_plan(
                "acme.example.test",
                Some("https://acme.example.test"),
                guard_body,
                None,
            ),
        )
        .await;
        assert_eq!(status, 422, "{payload}");
        assert_eq!(payload["error"]["code"], "COMMAND_KEY_REQUIRED");
        let (status, _) = company_guarded_with(
            state.clone(),
            "company-unknown",
            post_plan(
                "acme.example.test",
                Some("https://acme.example.test"),
                guard_body,
                Some("guard-key-1"),
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(seen.lock().unwrap().len(), 1);
        let (executor, seen_lock) = make_executor(json!({"rows": [{"id": "count-1"}]}), false);
        let (state, _) = plan_state(Some(executor));
        let lock_body = r#"{"kind":"inventory_lock_count_attachment_count","values":["count-1","company-1"]}"#;
        let (status, payload) = company_locked_with(
            state.clone(),
            "company-1",
            post_plan("acme.example.test", None, lock_body, None),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["id"], "count-1");
        assert_eq!(
            seen_lock.lock().unwrap().as_slice(),
            ["||company-1|inventory_lock_count_attachment_count|[\"count-1\",\"company-1\"]"]
        );
        let (status, _) = company_locked_with(
            state,
            "company-unknown",
            post_plan("acme.example.test", None, lock_body, None),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(seen_lock.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn company_guard_non_transit_origin_ignored_retains_head() {
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let no_lot_body = r#"{"kind":"inventory_guard_no_lot_balance","values":["lot-1","warehouse-1"],"operation":"count.post"}"#;
        for origin in [Some("http://acme.example.test"), None, Some("https://acme.example.test")] {
            let (status, payload) = company_guarded_with(
                state.clone(),
                "company-1",
                post_plan("acme.example.test", origin, no_lot_body, Some("guard-key-1")),
            )
            .await;
            assert_eq!(status, 200, "{origin:?}: {payload}");
            assert_eq!(payload["data"]["rows"][0]["allowed"], true, "{payload}");
        }
        assert_eq!(seen.lock().unwrap().len(), 3);
        let mut duplicate = post_plan(
            "acme.example.test",
            Some("https://acme.example.test"),
            no_lot_body,
            Some("guard-key-1"),
        );
        duplicate.headers_mut().append(
            HeaderName::from_static("origin"),
            HeaderValue::from_static("https://acme.example.test"),
        );
        let (status, payload) = company_guarded_with(state.clone(), "company-1", duplicate).await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(seen.lock().unwrap().len(), 4);
        let transfers_body = guard_body(
            "inventory_guard_attachment_owner_transfers",
            json!(["transfer-1", "company-2", 3]),
        );
        for origin in [Some("http://acme.example.test"), None] {
            let (status, payload) = company_guarded_with(
                state.clone(),
                "company-1",
                post_plan("acme.example.test", origin, &transfers_body, Some("guard-key-1")),
            )
            .await;
            assert_eq!(status, 200, "{origin:?}: {payload}");
            assert_eq!(payload["data"]["rows"][0]["allowed"], true, "{payload}");
        }
        assert_eq!(seen.lock().unwrap().len(), 6);
        assert!(seen.lock().unwrap()[5].contains("company-2"), "{:?}", seen.lock().unwrap());
        let (status, _) = company_guarded_with(
            state.clone(),
            "company-unknown",
            post_plan(
                "acme.example.test",
                Some("http://acme.example.test"),
                no_lot_body,
                Some("guard-key-1"),
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(seen.lock().unwrap().len(), 6);
        let (status, payload) = company_guarded_with(
            state,
            "company-1",
            post_plan_actor(
                Some("http://acme.example.test"),
                &transfers_body,
                Some("guard-key-1"),
                "company-1",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN", "{payload}");
        assert_eq!(seen.lock().unwrap().len(), 6);
    }

    #[tokio::test]
    async fn company_guard_non_transit_origin_ignored_without_configured_origin() {
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state_with_origins(Some(executor), BTreeMap::new());
        let no_lot_body = r#"{"kind":"inventory_guard_no_lot_balance","values":["lot-1","warehouse-1"],"operation":"count.post"}"#;
        for origin in [Some("https://acme.example.test"), None] {
            let (status, payload) = company_guarded_with(
                state.clone(),
                "company-1",
                post_plan("acme.example.test", origin, no_lot_body, Some("guard-key-1")),
            )
            .await;
            assert_eq!(status, 200, "{origin:?}: {payload}");
            assert_eq!(payload["data"]["rows"][0]["allowed"], true, "{payload}");
        }
        assert_eq!(seen.lock().unwrap().len(), 2);
        let parent_body = guard_body(
            "inventory_guard_attachment_owner_transfers_transit_parent",
            json!(["transfer-1", "company-1", 3, "transit-1", 1, "branch-1", "branch-1", "assignment-1", "user-1", 1]),
        );
        for origin in [None, Some("https://acme.example.test")] {
            let (status, payload) = company_guarded_with(
                state.clone(),
                "company-1",
                post_plan_actor(
                    origin,
                    &parent_body,
                    Some("guard-key-1"),
                    "company-1",
                    Some("inventory.read,inventory.prepare"),
                ),
            )
            .await;
            assert_eq!(status, 403, "{origin:?}: {payload}");
            assert_eq!(payload["error"]["code"], "ORIGIN_FORBIDDEN", "{payload}");
        }
        assert_eq!(seen.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn company_guard_transit_kinds_require_exact_origin() {
        let mut authority_values = vec![
            json!("transit-1"),
            json!("transit-1"),
            json!("company-1"),
            json!("branch-1"),
            json!("branch-1"),
            Value::Null,
        ];
        for _ in 0..4 {
            authority_values.extend([
                json!("assignment-1"),
                json!("user-1"),
                json!("warehouse_manager"),
            ]);
        }
        let cases: Vec<(&str, Value)> = vec![
            (
                "inventory_guard_attachment_owner_transit",
                json!(["transit-1", "company-1", 1, "assignment-1", "user-1", "warehouse_manager", 1]),
            ),
            (
                "inventory_guard_transit_file_owner",
                json!(["transit-1", "company-1", "transit-image-1"]),
            ),
            (
                "inventory_guard_transit_authority",
                Value::Array(authority_values),
            ),
            (
                "inventory_guard_attachment_owner_transfers_transit_parent",
                json!(["transfer-1", "company-1", 3, "transit-1", 1, "branch-1", "branch-1", "assignment-1", "user-1", 1]),
            ),
        ];
        for (kind, values) in cases {
            let body = guard_body(kind, values.clone());
            for origin in [Some("http://acme.example.test"), None] {
                let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
                let (state, _) = plan_state(Some(executor));
                let (status, payload) = company_guarded_with(
                    state,
                    "company-1",
                    post_plan_actor(
                        origin,
                        &body,
                        Some("transit-guard-key-1"),
                        "company-1",
                        Some("inventory.read,inventory.prepare"),
                    ),
                )
                .await;
                assert_eq!(status, 403, "{kind} {origin:?}: {payload}");
                assert_eq!(payload["error"]["code"], "ORIGIN_FORBIDDEN", "{kind}: {payload}");
                assert!(seen.lock().unwrap().is_empty(), "{kind}: {:?}", seen.lock().unwrap());
            }
            let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
            let (state, _) = plan_state(Some(executor));
            let (status, payload) = company_guarded_with(
                state,
                "company-1",
                post_plan_actor(
                    Some("https://acme.example.test"),
                    &body,
                    Some("transit-guard-key-1"),
                    "company-1",
                    Some("inventory.read,inventory.prepare"),
                ),
            )
            .await;
            assert_eq!(status, 200, "{kind}: {payload}");
            assert_eq!(payload["data"]["rows"][0]["allowed"], true, "{kind}: {payload}");
            assert_eq!(seen.lock().unwrap().len(), 1, "{kind}: {:?}", seen.lock().unwrap());
            assert!(seen.lock().unwrap()[0].contains(kind), "{kind}: {:?}", seen.lock().unwrap());
        }
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let body = guard_body(
            "inventory_guard_attachment_owner_transit",
            json!(["transit-1", "company-1", 1, "assignment-1", "user-1", "warehouse_manager", 1]),
        );
        let (status, payload) = company_guarded_with(
            state,
            "company-1",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-1",
                Some("inventory.read"),
            ),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN", "{payload}");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn company_guard_transit_origin_precedes_actor_and_unknown_company() {
        let parent_body = guard_body(
            "inventory_guard_attachment_owner_transfers_transit_parent",
            json!(["transfer-1", "company-1", 3, "transit-1", 1, "branch-1", "branch-1", "assignment-1", "user-1", 1]),
        );
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = company_guarded_with(
            state.clone(),
            "company-1",
            post_plan_actor(
                Some("http://acme.example.test"),
                &parent_body,
                Some("transit-guard-key-1"),
                "company-1",
                None,
            ),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(payload["error"]["code"], "ORIGIN_FORBIDDEN", "{payload}");
        assert!(seen.lock().unwrap().is_empty());
        let (status, payload) = company_guarded_with(
            state.clone(),
            "company-unknown",
            post_plan_actor(
                Some("http://acme.example.test"),
                &parent_body,
                Some("transit-guard-key-1"),
                "company-1",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 404, "{payload}");
        assert!(seen.lock().unwrap().is_empty());
        let mut duplicate = post_plan_actor(
            Some("https://acme.example.test"),
            &parent_body,
            Some("transit-guard-key-1"),
            "company-1",
            Some("inventory.read,inventory.prepare"),
        );
        duplicate.headers_mut().append(
            HeaderName::from_static("origin"),
            HeaderValue::from_static("https://acme.example.test"),
        );
        let (status, payload) = company_guarded_with(state.clone(), "company-1", duplicate).await;
        assert_eq!(status, 422, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_NATIVE_COMMAND_INVALID", "{payload}");
        assert!(seen.lock().unwrap().is_empty());
        let guard_body = r#"{"kind":"inventory_guard_no_lot_balance","values":["lot-1","warehouse-1"],"operation":"count.post"}"#;
        let (status, payload) = company_guarded_with(
            state,
            "company-1",
            post_plan_actor(
                Some("http://acme.example.test"),
                guard_body,
                Some("guard-key-1"),
                "company-1",
                None,
            ),
        )
        .await;
        assert_eq!(status, 401, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_ACTOR_INVALID", "{payload}");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn company_router_with_origins_requires_exact_valid_company_origins() {
        let backend: Arc<dyn NativeCommandHttpBackend> = Arc::new(ProbeBackend {
            seen: Arc::new(Mutex::new(Vec::new())),
        });
        assert!(
            native_company_command_router_with_plan_executor_and_origins(
                vec!["company-1".to_owned()],
                backend.clone(),
                None,
                vec![(
                    "company-1".to_owned(),
                    "https://acme.example.test".to_owned(),
                )],
            )
            .is_ok()
        );
        assert!(
            native_company_command_router_with_plan_executor_and_origins(
                vec!["company-1".to_owned()],
                backend.clone(),
                None,
                Vec::new(),
            )
            .is_err()
        );
        assert!(
            native_company_command_router_with_plan_executor_and_origins(
                vec!["company-1".to_owned()],
                backend.clone(),
                None,
                vec![(
                    "company-1".to_owned(),
                    "http://acme.example.test".to_owned(),
                )],
            )
            .is_err()
        );
        assert!(
            native_company_command_router_with_plan_executor_and_origins(
                vec!["company-1".to_owned()],
                backend,
                None,
                vec![(
                    "company-2".to_owned(),
                    "https://acme.example.test".to_owned(),
                )],
            )
            .is_err()
        );
    }

    #[tokio::test]
    async fn company_guard_rejects_stamp_from_other_company() {
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let guard_body = r#"{"kind":"inventory_guard_no_lot_balance","values":["lot-1","warehouse-1"],"operation":"count.post"}"#;
        let mut request = post_plan(
            "acme.example.test",
            Some("https://acme.example.test"),
            guard_body,
            Some("guard-key-1"),
        );
        request.headers_mut().insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("company-2"),
        );
        let (status, payload) = company_guarded_with(state, "company-1", request).await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn transit_guards_require_read_and_prepare() {
        fn scope(permissions: &[&str]) -> crate::domain::native_command::ActorScope {
            crate::domain::native_command::ActorScope {
                user: "user-1".to_owned(),
                company: "company-1".to_owned(),
                branch: None,
                assignment: "assignment-1".to_owned(),
                revision: 1,
                assignment_version: 1,
                permissions: permissions.iter().map(|v| v.to_string()).collect(),
                modules: vec!["inventory".to_owned()],
            }
        }
        fn branched(permissions: &[&str]) -> crate::domain::native_command::ActorScope {
            crate::domain::native_command::ActorScope {
                branch: Some("branch-1".to_owned()),
                ..scope(permissions)
            }
        }
        let both = scope(&["inventory.read", "inventory.prepare"]);
        let both_branched = branched(&["inventory.read", "inventory.prepare"]);
        let owner = vec![json!("transit-1"), json!("company-1"), json!(1), json!("assignment-1"), json!("user-1"), json!("warehouse_manager"), json!(1)];
        let file = vec![json!("transit-1"), json!("company-1"), json!("witness")];
        let mut authority = vec![
            json!("transit-1"),
            json!("transit-1"),
            json!("company-1"),
            json!("branch-1"),
            json!("branch-1"),
            Value::Null,
        ];
        for _ in 0..4 {
            authority.extend([
                json!("assignment-1"),
                json!("user-1"),
                json!("warehouse_manager"),
            ]);
        }
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSIT,
                &both,
                &owner,
                None
            )
            .is_ok()
        );
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_FILE_OWNER,
                &both,
                &file,
                None
            )
            .is_ok()
        );
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY,
                &both_branched,
                &authority,
                None
            )
            .is_ok()
        );
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSIT,
                &scope(&["inventory.read"]),
                &owner,
                None
            )
            .is_err()
        );
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSIT,
                &scope(&["inventory.prepare"]),
                &owner,
                None
            )
            .is_err()
        );
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSIT,
                &scope(&["inventory.write"]),
                &owner,
                None
            )
            .is_err()
        );
        let other = vec![json!("transit-1"), json!("company-2"), json!(1), json!("assignment-1"), json!("user-1"), json!("warehouse_manager"), json!(1)];
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSIT,
                &both,
                &other,
                None
            )
            .is_err()
        );
        let other_file = vec![json!("transit-1"), json!("company-2"), json!("witness")];
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_FILE_OWNER,
                &both,
                &other_file,
                None
            )
            .is_err()
        );
        let mut wrong_company = authority.clone();
        wrong_company[2] = json!("company-2");
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY,
                &both_branched,
                &wrong_company,
                None
            )
            .is_err()
        );
        let mut mismatched = authority.clone();
        mismatched[0] = json!("transit-2");
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY,
                &both_branched,
                &mismatched,
                None
            )
            .is_err()
        );
        let mut department = authority.clone();
        department[5] = json!("department-1");
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY,
                &both_branched,
                &department,
                None
            )
            .is_err()
        );
        let mut wrong_branch = authority.clone();
        wrong_branch[3] = json!("branch-2");
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY,
                &both_branched,
                &wrong_branch,
                None
            )
            .is_err()
        );
        wrong_branch[3] = Value::Null;
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY,
                &both_branched,
                &wrong_branch,
                None
            )
            .is_err()
        );
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY,
                &both,
                &authority,
                None
            )
            .is_err()
        );
        let mut branchless = authority.clone();
        branchless[3] = Value::Null;
        branchless[4] = Value::Null;
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY,
                &both,
                &branchless,
                None
            )
            .is_ok()
        );
        let mut wrong_assignment = authority.clone();
        wrong_assignment[15] = json!("assignment-2");
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY,
                &both_branched,
                &wrong_assignment,
                None
            )
            .is_err()
        );
        let mut wrong_user = authority.clone();
        wrong_user[7] = json!("user-2");
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY,
                &both_branched,
                &wrong_user,
                None
            )
            .is_err()
        );
        let mut numeric_assignment = authority.clone();
        numeric_assignment[6] = json!(1);
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY,
                &both_branched,
                &numeric_assignment,
                None
            )
            .is_err()
        );
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSFERS,
                &both,
                &owner,
                None
            )
            .is_err()
        );
        assert!(
            require_guard(
                crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSFERS,
                &scope(&["inventory.write"]),
                &owner,
                None
            )
            .is_ok()
        );
        assert!(require_guard("inventory_guard_no_lot_balance", &both, &owner, None).is_err());
        assert!(
            require_guard(
                "inventory_guard_no_lot_balance",
                &scope(&["inventory.write"]),
                &owner,
                None
            )
            .is_ok()
        );
    }

    fn pinbind_post(body: &str, branch: &str, permissions: &str) -> Request {
        use erpx_platform_runtime_server::public::http_support::body::Body;
        Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/inventory/command-plan")
            .header(header::HOST, "acme.example.test")
            .header(header::CONTENT_TYPE, "application/json")
            .header("origin", "https://acme.example.test")
            .header(KEY_HEADER.clone(), "pinbind-guard-key-1")
            .header("x-erpx-context-user", "user-1")
            .header("x-erpx-context-company", "company-1")
            .header("x-erpx-context-branch", branch)
            .header("x-erpx-context-assignment", "assignment-1")
            .header("x-erpx-context-revision", "1")
            .header("x-erpx-context-assignment-version", "1")
            .header("x-erpx-context-permissions", permissions)
            .header("x-erpx-context-modules", "inventory")
            .body(Body::from(body.to_owned()))
            .unwrap()
    }

    fn pinbind_body(kind: &str, values: Value) -> String {
        json!({"kind": kind, "values": values, "operation": "transit.dispatch"}).to_string()
    }

    async fn pinbind_attempt(
        kind: &str,
        values: Value,
        branch: &str,
        permissions: &str,
    ) -> (u16, Value, Vec<String>) {
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let body = pinbind_body(kind, values);
        let (status, payload) =
            guarded_with(state, "acme", pinbind_post(&body, branch, permissions)).await;
        (status, payload, seen.lock().unwrap().clone())
    }

    fn pinbind_company_state(
        plan_executor: Option<Arc<dyn InventoryPlanExecutePort>>,
    ) -> Arc<AppState> {
        let mut targets = BTreeMap::new();
        targets.insert(
            ("acme.example.test".to_owned(), "acme".to_owned()),
            NativeCommandHttpTarget {
                host: "acme.example.test".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.example.test".to_owned(),
                backend: Arc::new(ProbeBackend {
                    seen: Arc::new(Mutex::new(Vec::new())),
                }),
            },
        );
        let mut companies = BTreeMap::new();
        companies.insert(
            "company-1".to_owned(),
            Arc::new(ProbeBackend {
                seen: Arc::new(Mutex::new(Vec::new())),
            }) as Arc<dyn NativeCommandHttpBackend>,
        );
        companies.insert(
            "company-2".to_owned(),
            Arc::new(ProbeBackend {
                seen: Arc::new(Mutex::new(Vec::new())),
            }) as Arc<dyn NativeCommandHttpBackend>,
        );
        Arc::new(AppState {
            targets,
            companies,
            company_origins: BTreeMap::from([
                (
                    "company-1".to_owned(),
                    "https://acme.example.test".to_owned(),
                ),
                (
                    "company-2".to_owned(),
                    "https://acme.example.test".to_owned(),
                ),
            ]),
            plan_executor,
        })
    }

    async fn pinbind_company_attempt(
        kind: &str,
        values: Value,
        branch: &str,
        permissions: &str,
        company: &str,
    ) -> (u16, Value, Vec<String>) {
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let state = pinbind_company_state(Some(executor));
        let body = pinbind_body(kind, values);
        let (status, payload) =
            company_guarded_with(state, company, pinbind_post(&body, branch, permissions)).await;
        (status, payload, seen.lock().unwrap().clone())
    }

    fn pinbind_pinned_authority_values(branch: Value) -> Value {
        let mut values = vec![
            json!("transit-1"),
            json!("transit-1"),
            json!("company-1"),
            branch.clone(),
            branch,
            Value::Null,
        ];
        for _ in 0..4 {
            values.extend([
                json!("assignment-1"),
                json!("user-1"),
                json!("warehouse_manager"),
            ]);
        }
        Value::Array(values)
    }

    #[tokio::test]
    async fn transit_guard_substituted_company_is_rejected_before_execution() {
        let cases: Vec<(&str, Value)> = vec![
            (
                "inventory_guard_attachment_owner_transit",
                json!(["transit-1", "company-2", 1, "assignment-1", "user-1", "warehouse_manager", 1]),
            ),
            (
                "inventory_guard_transit_file_owner",
                json!(["transit-1", "company-2", "transit-image-1"]),
            ),
        ];
        for (kind, values) in cases {
            let (status, payload, seen) =
                pinbind_attempt(kind, values, "branch-1", "inventory.read,inventory.prepare").await;
            assert_eq!(status, 403, "{kind}: {payload}");
            assert_eq!(
                payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
                "{kind}: {payload}"
            );
            assert!(payload.get("data").is_none(), "{kind}: {payload}");
            assert!(seen.is_empty(), "{kind}: {seen:?}");
        }
    }

    #[tokio::test]
    async fn transit_guard_company_route_path_mismatch_rejected_before_pinning() {
        let values = json!(["transit-1", "company-2", 1, "assignment-1", "user-1", "warehouse_manager", 1]);
        let (status, payload, seen) = pinbind_company_attempt(
            "inventory_guard_attachment_owner_transit",
            values.clone(),
            "branch-1",
            "inventory.read,inventory.prepare",
            "company-2",
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(payload.get("data").is_none(), "{payload}");
        assert!(seen.is_empty(), "{seen:?}");
        let (status, payload, seen) = pinbind_company_attempt(
            "inventory_guard_attachment_owner_transit",
            values.clone(),
            "branch-1",
            "inventory.read,inventory.prepare",
            "company-1",
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(payload.get("data").is_none(), "{payload}");
        assert!(seen.is_empty(), "{seen:?}");
        let (status, payload, seen) = pinbind_company_attempt(
            "inventory_guard_attachment_owner_transit",
            json!(["transit-1", "company-1", 1, "assignment-1", "user-1", "warehouse_manager", 1]),
            "branch-1",
            "inventory.read,inventory.prepare",
            "company-1",
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            json!([
                "pinbind-guard-key-1",
                "transit.dispatch",
                "transit-1",
                "company-1",
                1,
                "assignment-1",
                "user-1",
                "warehouse_manager",
                1
            ]),
            "{payload}"
        );
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert!(seen[0].starts_with("||company-1|"), "{seen:?}");
    }

    #[tokio::test]
    async fn transit_guard_distinct_holding_slug_is_rejected_before_actor() {
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let body = pinbind_body(
            "inventory_guard_attachment_owner_transit",
            json!(["transit-1", "company-2", 1, "assignment-1", "user-1", "warehouse_manager", 1]),
        );
        let (status, payload) = guarded_with(
            state,
            "other",
            pinbind_post(&body, "branch-1", "inventory.read,inventory.prepare"),
        )
        .await;
        assert_eq!(status, 404, "{payload}");
        assert_eq!(payload["error"]["code"], "NOT_FOUND", "{payload}");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn transit_authority_substituted_branch_assignment_and_user_are_rejected() {
        let mut wrong_branch = pinbind_pinned_authority_values(json!("branch-1"));
        wrong_branch.as_array_mut().unwrap()[3] = json!("branch-2");
        wrong_branch.as_array_mut().unwrap()[4] = json!("branch-2");
        let mut null_branch = pinbind_pinned_authority_values(json!("branch-1"));
        null_branch.as_array_mut().unwrap()[3] = Value::Null;
        null_branch.as_array_mut().unwrap()[4] = Value::Null;
        let mut wrong_assignment = pinbind_pinned_authority_values(json!("branch-1"));
        wrong_assignment.as_array_mut().unwrap()[6] = json!("assignment-2");
        let mut wrong_last_assignment = pinbind_pinned_authority_values(json!("branch-1"));
        wrong_last_assignment.as_array_mut().unwrap()[15] = json!("assignment-2");
        let mut wrong_user = pinbind_pinned_authority_values(json!("branch-1"));
        wrong_user.as_array_mut().unwrap()[7] = json!("user-2");
        let cases: Vec<(&str, Value, &str)> = vec![
            ("branch-1", wrong_branch, "branch"),
            ("branch-1", null_branch, "null-branch"),
            (
                "-",
                pinbind_pinned_authority_values(json!("branch-1")),
                "smuggled-branch",
            ),
            ("branch-1", wrong_assignment, "assignment"),
            ("branch-1", wrong_last_assignment, "last-assignment"),
            ("branch-1", wrong_user, "user"),
        ];
        for (branch_header, values, label) in cases {
            let (status, payload, seen) = pinbind_attempt(
                "inventory_guard_transit_authority",
                values,
                branch_header,
                "inventory.read,inventory.prepare",
            )
            .await;
            assert_eq!(status, 403, "{label}: {payload}");
            assert_eq!(
                payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
                "{label}: {payload}"
            );
            assert!(payload.get("data").is_none(), "{label}: {payload}");
            assert!(seen.is_empty(), "{label}: {seen:?}");
        }
    }

    #[tokio::test]
    async fn transit_authority_matched_branch_and_branchless_binds_pass_through() {
        for (branch_header, branch) in [("branch-1", json!("branch-1")), ("-", Value::Null)] {
            let values = pinbind_pinned_authority_values(branch);
            let (status, payload, seen) = pinbind_attempt(
                "inventory_guard_transit_authority",
                values.clone(),
                branch_header,
                "inventory.read,inventory.prepare",
            )
            .await;
            assert_eq!(status, 200, "{branch_header}: {payload}");
            assert_eq!(
                payload["data"]["rows"][0]["allowed"], true,
                "{branch_header}: {payload}"
            );
            let mut expected = json!(["pinbind-guard-key-1", "transit.dispatch"]);
            expected
                .as_array_mut()
                .unwrap()
                .extend(values.as_array().unwrap().iter().cloned());
            assert_eq!(
                payload["data"]["statements"][0]["values"], expected,
                "{branch_header}: {payload}"
            );
            assert_eq!(seen.len(), 1, "{branch_header}: {seen:?}");
        }
    }

    #[tokio::test]
    async fn transit_authority_non_null_department_is_invalid_and_target_mismatch_is_forbidden() {
        let mut department = pinbind_pinned_authority_values(json!("branch-1"));
        department.as_array_mut().unwrap()[5] = json!("department-2");
        let (status, payload, seen) = pinbind_attempt(
            "inventory_guard_transit_authority",
            department,
            "branch-1",
            "inventory.read,inventory.prepare",
        )
        .await;
        assert_eq!(status, 422, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_NATIVE_COMMAND_INVALID",
            "{payload}"
        );
        assert!(payload.get("data").is_none(), "{payload}");
        assert!(seen.is_empty(), "{seen:?}");
        let mut mismatched = pinbind_pinned_authority_values(json!("branch-1"));
        mismatched.as_array_mut().unwrap()[1] = json!("transit-2");
        let (status, payload, seen) = pinbind_attempt(
            "inventory_guard_transit_authority",
            mismatched,
            "branch-1",
            "inventory.read,inventory.prepare",
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(payload.get("data").is_none(), "{payload}");
        assert!(seen.is_empty(), "{seen:?}");
    }

    #[tokio::test]
    async fn parent_transfer_guard_keeps_write_permission_and_unpinned_binds() {
        let values = json!(["transfer-1", "company-2", 3]);
        let (status, payload, seen) = pinbind_attempt(
            "inventory_guard_attachment_owner_transfers",
            values.clone(),
            "branch-1",
            "inventory.read,inventory.prepare",
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.is_empty(), "{seen:?}");
        let (status, payload, seen) = pinbind_attempt(
            "inventory_guard_attachment_owner_transfers",
            values,
            "branch-1",
            "inventory.read,inventory.prepare,inventory.write",
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["allowed"], true, "{payload}");
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            json!([
                "pinbind-guard-key-1",
                "transit.dispatch",
                "transfer-1",
                "company-2",
                3
            ]),
            "{payload}"
        );
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert!(seen[0].contains("company-2"), "{seen:?}");
    }

    #[tokio::test]
    async fn transit_authority_company_route_rejects_substituted_binds_and_department() {
        let mut wrong_assignment = pinbind_pinned_authority_values(json!("branch-1"));
        wrong_assignment.as_array_mut().unwrap()[9] = json!("assignment-2");
        let (status, payload, seen) = pinbind_company_attempt(
            "inventory_guard_transit_authority",
            wrong_assignment,
            "branch-1",
            "inventory.read,inventory.prepare",
            "company-1",
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(payload.get("data").is_none(), "{payload}");
        assert!(seen.is_empty(), "{seen:?}");
        let mut department = pinbind_pinned_authority_values(json!("branch-1"));
        department.as_array_mut().unwrap()[5] = json!("department-2");
        let (status, payload, seen) = pinbind_company_attempt(
            "inventory_guard_transit_authority",
            department,
            "branch-1",
            "inventory.read,inventory.prepare",
            "company-1",
        )
        .await;
        assert_eq!(status, 422, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_NATIVE_COMMAND_INVALID",
            "{payload}"
        );
        assert!(seen.is_empty(), "{seen:?}");
        let (status, payload, seen) = pinbind_company_attempt(
            "inventory_guard_transit_authority",
            pinbind_pinned_authority_values(json!("branch-1")),
            "branch-1",
            "inventory.read,inventory.prepare",
            "company-1",
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["allowed"], true, "{payload}");
        assert_eq!(seen.len(), 1, "{seen:?}");
    }

    fn post_plan_actor(
        origin: Option<&str>,
        body: &str,
        key: Option<&str>,
        company: &str,
        permissions: Option<&str>,
    ) -> Request {
        use erpx_platform_runtime_server::public::http_support::body::Body;
        let mut builder = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/inventory/command-plan")
            .header(header::HOST, "acme.example.test")
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(permissions) = permissions {
            builder = builder
                .header("x-erpx-context-user", "user-1")
                .header("x-erpx-context-company", company)
                .header("x-erpx-context-branch", "branch-1")
                .header("x-erpx-context-assignment", "assignment-1")
                .header("x-erpx-context-revision", "1")
                .header("x-erpx-context-assignment-version", "1")
                .header("x-erpx-context-permissions", permissions)
                .header("x-erpx-context-modules", "inventory");
        }
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        if let Some(key) = key {
            builder = builder.header(KEY_HEADER.clone(), key);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    fn guard_body(kind: &str, values: Value) -> String {
        json!({"kind": kind, "values": values, "operation": "transit.dispatch"}).to_string()
    }

    async fn transit_guard_attempt(
        kind: &str,
        values: Value,
        permissions: &str,
    ) -> (u16, Value, Vec<String>) {
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let body = guard_body(kind, values);
        let (status, payload) = guarded_with(
            state,
            "acme",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-1",
                Some(permissions),
            ),
        )
        .await;
        (status, payload, seen.lock().unwrap().clone())
    }

    #[tokio::test]
    async fn transit_attachment_guard_requires_read_and_prepare_together() {
        let mut authority_values = vec![
            json!("transit-1"),
            json!("transit-1"),
            json!("company-1"),
            json!("branch-1"),
            json!("branch-1"),
            Value::Null,
        ];
        for _ in 0..4 {
            authority_values.extend([
                json!("assignment-1"),
                json!("user-1"),
                json!("warehouse_manager"),
            ]);
        }
        let cases: Vec<(&str, Value)> = vec![
            (
                "inventory_guard_attachment_owner_transit",
                json!(["transit-1", "company-1", 1, "assignment-1", "user-1", "warehouse_manager", 1]),
            ),
            (
                "inventory_guard_transit_file_owner",
                json!(["transit-1", "company-1", "transit-image-1"]),
            ),
            (
                "inventory_guard_transit_authority",
                Value::Array(authority_values),
            ),
        ];
        for (kind, values) in cases {
            for permissions in ["inventory.read", "inventory.prepare"] {
                let (status, payload, seen) =
                    transit_guard_attempt(kind, values.clone(), permissions).await;
                assert_eq!(status, 403, "{kind} {permissions}: {payload}");
                assert_eq!(
                    payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
                    "{kind} {permissions}: {payload}"
                );
                assert!(seen.is_empty(), "{kind} {permissions}: {seen:?}");
            }
            let (status, payload, seen) =
                transit_guard_attempt(kind, values.clone(), "inventory.read,inventory.prepare")
                    .await;
            assert_eq!(status, 200, "{kind}: {payload}");
            assert_eq!(
                payload["data"]["rows"][0]["allowed"], true,
                "{kind}: {payload}"
            );
            assert!(
                payload["data"]["statements"][0]["sql"]
                    .as_str()
                    .unwrap()
                    .starts_with("INSERT INTO command_assertions"),
                "{kind}: {payload}"
            );
            let mut expected = json!(["transit-guard-key-1", "transit.dispatch"]);
            expected
                .as_array_mut()
                .unwrap()
                .extend(values.as_array().unwrap().iter().cloned());
            assert_eq!(
                payload["data"]["statements"][0]["values"], expected,
                "{kind}: {payload}"
            );
            assert_eq!(seen.len(), 1, "{kind}: {seen:?}");
            assert!(seen[0].contains(kind), "{kind}: {seen:?}");
        }
    }

    #[tokio::test]
    async fn transit_attachment_guard_absent_actor_and_wrong_company_fail_closed() {
        let body = guard_body(
            "inventory_guard_attachment_owner_transit",
            json!(["transit-1", "company-1", 1, "assignment-1", "user-1", "warehouse_manager", 1]),
        );
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = guarded_with(
            state.clone(),
            "acme",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-1",
                None,
            ),
        )
        .await;
        assert_eq!(status, 401, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_INVALID",
            "{payload}"
        );
        assert!(seen.lock().unwrap().is_empty());
        let (status, payload) = company_guarded_with(
            state.clone(),
            "company-1",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-2",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.lock().unwrap().is_empty());
        let (status, payload) = company_guarded_with(
            state,
            "company-1",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-1",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["allowed"], true, "{payload}");
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn transit_attachment_guard_wrong_company_bind_fails_closed() {
        let (status, payload, seen) = transit_guard_attempt(
            "inventory_guard_attachment_owner_transit",
            json!(["transit-1", "company-2", 1, "assignment-1", "user-1", "warehouse_manager", 1]),
            "inventory.read,inventory.prepare",
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.is_empty(), "{seen:?}");
        let mut authority_values = vec![
            json!("transit-1"),
            json!("transit-1"),
            json!("company-1"),
            json!("branch-1"),
            json!("branch-1"),
            Value::Null,
        ];
        for _ in 0..4 {
            authority_values.extend([
                json!("assignment-1"),
                json!("user-1"),
                json!("warehouse_manager"),
            ]);
        }
        let mut wrong_company = authority_values.clone();
        wrong_company[2] = json!("company-2");
        let (status, payload, seen) = transit_guard_attempt(
            "inventory_guard_transit_authority",
            Value::Array(wrong_company),
            "inventory.read,inventory.prepare",
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.is_empty(), "{seen:?}");
        let mut mismatched = authority_values;
        mismatched[0] = json!("transit-2");
        let (status, payload, seen) = transit_guard_attempt(
            "inventory_guard_transit_authority",
            Value::Array(mismatched),
            "inventory.read,inventory.prepare",
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.is_empty(), "{seen:?}");
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let body = guard_body(
            "inventory_guard_attachment_owner_transit",
            json!(["transit-1", "company-2", 1, "assignment-1", "user-1", "warehouse_manager", 1]),
        );
        let (status, payload) = company_guarded_with(
            state,
            "company-1",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-1",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn transit_attachment_guard_shape_and_ordering_fails_closed() {
        let correct = vec![
            json!("transit-1"),
            json!("company-1"),
            json!(1),
            json!("assignment-1"),
            json!("user-1"),
            json!("warehouse_manager"),
            json!(1),
        ];
        let mut numeric_assignment = correct.clone();
        numeric_assignment[3] = json!(1);
        let mut null_user = correct.clone();
        null_user[4] = Value::Null;
        let mut missing_role = correct.clone();
        missing_role[5] = Value::Null;
        let mut string_version = correct.clone();
        string_version[6] = json!("1");
        let mut wrong_company_numeric = correct.clone();
        wrong_company_numeric[1] = json!("company-2");
        wrong_company_numeric[3] = json!(1);
        let mut wrong_assignment_null_role = correct.clone();
        wrong_assignment_null_role[3] = json!("assignment-2");
        wrong_assignment_null_role[5] = Value::Null;
        let mut wrong_user_string_version = correct.clone();
        wrong_user_string_version[4] = json!("user-2");
        wrong_user_string_version[6] = json!("1");
        let mut truncated = correct.clone();
        truncated.pop();
        let cases: Vec<(&str, Vec<Value>, u16, &str)> = vec![
            ("numeric-assignment", numeric_assignment, 422, "INVENTORY_NATIVE_COMMAND_INVALID"),
            ("null-user", null_user, 422, "INVENTORY_NATIVE_COMMAND_INVALID"),
            ("missing-role", missing_role, 422, "INVENTORY_NATIVE_COMMAND_INVALID"),
            ("string-version", string_version, 422, "INVENTORY_NATIVE_COMMAND_INVALID"),
            ("wrong-company-numeric-assignment", wrong_company_numeric, 403, "INVENTORY_ACTOR_FORBIDDEN"),
            ("wrong-assignment-null-role", wrong_assignment_null_role, 403, "INVENTORY_ACTOR_FORBIDDEN"),
            ("wrong-user-string-version", wrong_user_string_version, 403, "INVENTORY_ACTOR_FORBIDDEN"),
            ("truncated-six-binds", truncated, 422, "INVENTORY_NATIVE_COMMAND_INVALID"),
        ];
        for (label, values, status_code, code) in cases {
            let (status, payload, seen) = transit_guard_attempt(
                "inventory_guard_attachment_owner_transit",
                Value::Array(values),
                "inventory.read,inventory.prepare",
            )
            .await;
            assert_eq!(status, status_code, "{label}: {payload}");
            assert_eq!(payload["error"]["code"], code, "{label}: {payload}");
            assert!(payload.get("data").is_none(), "{label}: {payload}");
            assert!(seen.is_empty(), "{label}: {seen:?}");
        }
    }

    #[tokio::test]
    async fn transit_attachment_guard_without_inner_approval_fails_closed() {
        let body = guard_body(
            "inventory_guard_attachment_owner_transit",
            json!(["transit-1", "company-1", 1, "assignment-1", "user-1", "warehouse_manager", 1]),
        );
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), true);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = guarded_with(
            state.clone(),
            "acme",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-1",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(payload["error"]["code"], "PLAN_DENIED", "{payload}");
        assert!(payload.get("data").is_none(), "{payload}");
        assert_eq!(seen.lock().unwrap().len(), 1);
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": false}]}), false);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = guarded_with(
            state,
            "acme",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-1",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["allowed"], false, "{payload}");
        let sql = payload["data"]["statements"][0]["sql"].as_str().unwrap();
        assert!(sql.starts_with("INSERT INTO command_assertions"), "{sql}");
        assert!(sql.contains("inventory_transit"), "{sql}");
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn non_transit_guard_still_requires_write_permission() {
        let cases: Vec<(&str, Value)> = vec![
            (
                "inventory_guard_attachment_owner_counts",
                json!(["count-1", "company-1", 1]),
            ),
            (
                "inventory_guard_attachment_owner_transfers",
                json!(["transfer-1", "company-1", 3]),
            ),
            (
                "inventory_guard_no_lot_balance",
                json!(["lot-1", "warehouse-1"]),
            ),
        ];
        for (kind, values) in cases {
            let (status, payload, seen) =
                transit_guard_attempt(kind, values.clone(), "inventory.read,inventory.prepare")
                    .await;
            assert_eq!(status, 403, "{kind}: {payload}");
            assert_eq!(
                payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
                "{kind}: {payload}"
            );
            assert!(seen.is_empty(), "{kind}: {seen:?}");
            let (status, payload, seen) = transit_guard_attempt(
                kind,
                values,
                "inventory.read,inventory.prepare,inventory.write",
            )
            .await;
            assert_eq!(status, 200, "{kind}: {payload}");
            assert_eq!(seen.len(), 1, "{kind}: {seen:?}");
        }
    }

    #[tokio::test]
    async fn execute_and_write_kind_still_require_write_permission() {
        let write_body = r#"{"kind":"inventory_write_attachment_version_transit","values":[1700000000000,"transit-1",1]}"#;
        let (executor, seen) = make_executor(json!({"affected": 1}), false);
        let (state, _) = plan_state(Some(executor));
        let read_prepare = post_plan_actor(
            Some("https://acme.example.test"),
            write_body,
            None,
            "company-1",
            Some("inventory.read,inventory.prepare"),
        );
        let (status, payload) = planned_with(state.clone(), "acme", read_prepare).await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.lock().unwrap().is_empty());
        let (status, payload) = company_planned_with(
            state.clone(),
            "company-1",
            post_plan_actor(
                None,
                write_body,
                None,
                "company-1",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.lock().unwrap().is_empty());
        let (status, payload) = planned_with(
            state.clone(),
            "acme",
            post_plan_actor(
                Some("https://acme.example.test"),
                write_body,
                None,
                "company-1",
                Some("inventory.read,inventory.prepare,inventory.write"),
            ),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(
            payload["data"]["statements"][0]["sql"],
            "UPDATE inventory_transit SET version=version+1,updated_at=? WHERE id=? AND version=?",
            "{payload}"
        );
        assert!(seen.lock().unwrap().is_empty());
        let execute_body =
            r#"{"kind":"inventory_stmt_9","values":[5,10,"warehouse-1","product-1"]}"#;
        let (executor, seen) = make_executor(json!({"affected": 1}), false);
        let (state, backend_seen) = plan_state(Some(executor));
        let (status, payload) = executed_with(
            state.clone(),
            "acme",
            post_plan_actor(
                Some("https://acme.example.test"),
                execute_body,
                Some("execute-key-1"),
                "company-1",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(backend_seen.lock().unwrap().is_empty());
        assert!(seen.lock().unwrap().is_empty());
        let (status, payload) = executed_with(
            state,
            "acme",
            post_plan_actor(
                Some("https://acme.example.test"),
                execute_body,
                Some("execute-key-1"),
                "company-1",
                Some("inventory.read,inventory.prepare,inventory.write"),
            ),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(
            backend_seen.lock().unwrap().as_slice(),
            ["inventory_stmt_9"]
        );
    }

    #[tokio::test]
    async fn transit_parent_guard_requires_read_and_prepare_on_dedicated_kind_only() {
        let parent = "inventory_guard_attachment_owner_transfers_transit_parent";
        let values = json!(["transfer-1", "company-1", 3, "transit-1", 1, "branch-1", "branch-1", "assignment-1", "user-1", 1]);
        let (status, payload, seen) =
            transit_guard_attempt(parent, values.clone(), "inventory.read,inventory.prepare").await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["allowed"], true, "{payload}");
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert!(seen[0].contains(parent), "{seen:?}");
        let sql = payload["data"]["statements"][0]["sql"].as_str().unwrap();
        assert!(sql.contains("inventory_transfers"), "{sql}");
        assert!(sql.contains("inventory_transit"), "{sql}");
        assert!(sql.contains("awaiting_dispatch"), "{sql}");
        assert!(sql.contains("posted"), "{sql}");
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            json!([
                "transit-guard-key-1",
                "transit.dispatch",
                "transfer-1",
                "company-1",
                3,
                "transit-1",
                1,
                "branch-1",
                "branch-1",
                "assignment-1",
                "user-1",
                1
            ]),
            "{payload}"
        );
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": false}]}), false);
        let (state, _) = plan_state(Some(executor));
        let body = guard_body(parent, values.clone());
        let (status, payload) = guarded_with(
            state,
            "acme",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-1",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["allowed"], false, "{payload}");
        assert_eq!(seen.lock().unwrap().len(), 1, "{seen:?}");
        assert!(seen.lock().unwrap()[0].contains(parent), "{seen:?}");
        for permissions in ["inventory.read", "inventory.prepare", "inventory.write"] {
            let (status, payload, seen) =
                transit_guard_attempt(parent, values.clone(), permissions).await;
            assert_eq!(status, 403, "{permissions}: {payload}");
            assert_eq!(
                payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
                "{permissions}: {payload}"
            );
            assert!(seen.is_empty(), "{permissions}: {seen:?}");
        }
        let (status, payload, seen) = transit_guard_attempt(
            parent,
            json!(["transfer-1", "company-2", 3, "transit-1", 1, "branch-1", "branch-1", "assignment-1", "user-1", 1]),
            "inventory.read,inventory.prepare",
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.is_empty(), "{seen:?}");
        for bad in [
            json!(["transfer-1", "company-1", 3, 7, 1, "branch-1", "branch-1", "assignment-1", "user-1", 1]),
            json!(["transfer-1", "company-1", "3", "transit-1", 1, "branch-1", "branch-1", "assignment-1", "user-1", 1]),
            json!(["transfer-1", "company-1", 3, "transit-1", "1", "branch-1", "branch-1", "assignment-1", "user-1", 1]),
            json!(["", "company-1", 3, "transit-1", 1, "branch-1", "branch-1", "assignment-1", "user-1", 1]),
        ] {
            let (status, payload, seen) =
                transit_guard_attempt(parent, bad, "inventory.read,inventory.prepare").await;
            assert_eq!(status, 422, "{payload}");
            assert_eq!(
                payload["error"]["code"], "INVENTORY_NATIVE_COMMAND_INVALID",
                "{payload}"
            );
            assert!(seen.is_empty(), "{seen:?}");
        }
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = guarded_with(
            state,
            "acme",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-1",
                None,
            ),
        )
        .await;
        assert_eq!(status, 401, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_INVALID",
            "{payload}"
        );
        assert!(seen.lock().unwrap().is_empty());
        let (status, payload, seen) = transit_guard_attempt(
            parent,
            values.clone(),
            "inventory.read,inventory.prepare,inventory.write",
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert!(seen[0].contains(parent), "{seen:?}");
        let (status, payload, seen) = transit_guard_attempt(
            "inventory_guard_attachment_owner_transfers",
            json!(["transfer-1", "company-1", 3]),
            "inventory.read,inventory.prepare",
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.is_empty(), "{seen:?}");
        let (status, payload, seen) = transit_guard_attempt(
            "inventory_guard_attachment_owner_transfers",
            values,
            "inventory.read,inventory.prepare",
        )
        .await;
        assert_eq!(status, 422, "{payload}");
        assert!(seen.is_empty(), "{seen:?}");
    }

    #[tokio::test]
    async fn transit_attachment_guard_wrong_assignment_user_and_stale_version_fail_closed() {
        for values in [
            json!(["transit-1", "company-1", 1, "assignment-2", "user-1", "warehouse_manager", 1]),
            json!(["transit-1", "company-1", 1, "assignment-1", "user-2", "warehouse_manager", 1]),
            json!(["transit-1", "company-1", 1, "assignment-1", "user-1", "warehouse_manager", 2]),
        ] {
            let (status, payload, seen) = transit_guard_attempt(
                "inventory_guard_attachment_owner_transit",
                values,
                "inventory.read,inventory.prepare",
            )
            .await;
            assert_eq!(status, 403, "{payload}");
            assert_eq!(
                payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
                "{payload}"
            );
            assert!(payload.get("data").is_none(), "{payload}");
            assert!(seen.is_empty(), "{seen:?}");
        }
    }

    #[tokio::test]
    async fn transit_parent_guard_wrong_assignment_user_and_stale_version_fail_closed() {
        for values in [
            json!(["transfer-1", "company-1", 3, "transit-1", 1, "branch-1", "branch-1", "assignment-2", "user-1", 1]),
            json!(["transfer-1", "company-1", 3, "transit-1", 1, "branch-1", "branch-1", "assignment-1", "user-2", 1]),
            json!(["transfer-1", "company-1", 3, "transit-1", 1, "branch-1", "branch-1", "assignment-1", "user-1", 2]),
        ] {
            let (status, payload, seen) = transit_guard_attempt(
                "inventory_guard_attachment_owner_transfers_transit_parent",
                values,
                "inventory.read,inventory.prepare",
            )
            .await;
            assert_eq!(status, 403, "{payload}");
            assert_eq!(
                payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
                "{payload}"
            );
            assert!(payload.get("data").is_none(), "{payload}");
            assert!(seen.is_empty(), "{seen:?}");
        }
    }

    #[tokio::test]
    async fn transit_parent_guard_shape_and_ordering_fails_closed() {
        let parent = "inventory_guard_attachment_owner_transfers_transit_parent";
        let correct = vec![
            json!("transfer-1"),
            json!("company-1"),
            json!(3),
            json!("transit-1"),
            json!(1),
            json!("branch-1"),
            json!("branch-1"),
            json!("assignment-1"),
            json!("user-1"),
            json!(1),
        ];
        let mut string_version = correct.clone();
        string_version[9] = json!("1");
        let mut numeric_assignment = correct.clone();
        numeric_assignment[7] = json!(1);
        let mut null_user = correct.clone();
        null_user[8] = Value::Null;
        let mut wrong_branch = correct.clone();
        wrong_branch[5] = json!("branch-2");
        wrong_branch[6] = json!("branch-2");
        let mut numeric_branch = correct.clone();
        numeric_branch[5] = json!(1);
        let mut wrong_company_numeric = correct.clone();
        wrong_company_numeric[1] = json!("company-2");
        wrong_company_numeric[7] = json!(1);
        let mut malformed_transfer_version_wrong_company = correct.clone();
        malformed_transfer_version_wrong_company[1] = json!("company-2");
        malformed_transfer_version_wrong_company[2] = json!("3");
        let mut wrong_assignment_string_version = correct.clone();
        wrong_assignment_string_version[7] = json!("assignment-2");
        wrong_assignment_string_version[9] = json!("1");
        let truncated = vec![
            json!("transfer-1"),
            json!("company-2"),
            json!(3),
            json!("transit-1"),
            json!(1),
        ];
        let cases: Vec<(&str, Vec<Value>, u16, &str)> = vec![
            ("string-version", string_version, 422, "INVENTORY_NATIVE_COMMAND_INVALID"),
            ("numeric-assignment", numeric_assignment, 422, "INVENTORY_NATIVE_COMMAND_INVALID"),
            ("null-user", null_user, 422, "INVENTORY_NATIVE_COMMAND_INVALID"),
            ("wrong-branch", wrong_branch, 403, "INVENTORY_ACTOR_FORBIDDEN"),
            ("numeric-branch", numeric_branch, 422, "INVENTORY_NATIVE_COMMAND_INVALID"),
            ("wrong-company-numeric-assignment", wrong_company_numeric, 403, "INVENTORY_ACTOR_FORBIDDEN"),
            ("malformed-transfer-version-wrong-company", malformed_transfer_version_wrong_company, 422, "INVENTORY_NATIVE_COMMAND_INVALID"),
            ("wrong-assignment-string-version", wrong_assignment_string_version, 403, "INVENTORY_ACTOR_FORBIDDEN"),
            ("truncated-five-binds-wrong-company", truncated, 422, "INVENTORY_NATIVE_COMMAND_INVALID"),
        ];
        for (label, values, status_code, code) in cases {
            let (status, payload, seen) = transit_guard_attempt(
                parent,
                Value::Array(values),
                "inventory.read,inventory.prepare",
            )
            .await;
            assert_eq!(status, status_code, "{label}: {payload}");
            assert_eq!(payload["error"]["code"], code, "{label}: {payload}");
            assert!(payload.get("data").is_none(), "{label}: {payload}");
            assert!(seen.is_empty(), "{label}: {seen:?}");
        }
    }

    #[tokio::test]
    async fn transit_parent_guard_company_route_requires_same_company() {
        let parent = "inventory_guard_attachment_owner_transfers_transit_parent";
        let body = guard_body(
            parent,
            json!(["transfer-1", "company-1", 3, "transit-1", 1, "branch-1", "branch-1", "assignment-1", "user-1", 1]),
        );
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = company_guarded_with(
            state.clone(),
            "company-1",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-1",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(seen.lock().unwrap().len(), 1, "{seen:?}");
        assert!(seen.lock().unwrap()[0].contains(parent), "{seen:?}");
        let sql = payload["data"]["statements"][0]["sql"].as_str().unwrap();
        assert!(sql.contains("inventory_transit"), "{sql}");
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = company_guarded_with(
            state,
            "company-1",
            post_plan_actor(
                Some("https://acme.example.test"),
                &body,
                Some("transit-guard-key-1"),
                "company-2",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.lock().unwrap().is_empty());
        let substituted = guard_body(
            parent,
            json!(["transfer-1", "company-2", 3, "transit-1", 1, "branch-1", "branch-1", "assignment-1", "user-1", 1]),
        );
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = company_guarded_with(
            state,
            "company-1",
            post_plan_actor(
                Some("https://acme.example.test"),
                &substituted,
                Some("transit-guard-key-1"),
                "company-1",
                Some("inventory.read,inventory.prepare"),
            ),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(
            payload["error"]["code"], "INVENTORY_ACTOR_FORBIDDEN",
            "{payload}"
        );
        assert!(seen.lock().unwrap().is_empty());
    }
