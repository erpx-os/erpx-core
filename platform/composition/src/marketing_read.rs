use erpx_marketing_server::public::marketing_plan_execute::PgMarketingPlanExecutor;
use erpx_marketing_server::public::native_read_http::{
    MarketingPlanExecuteFuture, MarketingPlanExecutePort, MarketingPlanExecuteRequest,
    NativeReadPlanBackend, NativeReadPlanFuture, NativeReadPlanRequest, NativeReadPlanTarget,
    native_marketing_read_router, native_marketing_read_router_with_plan_executor, plan,
};
use erpx_platform_runtime_server::public::http_support::Router;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::sync::Arc;

pub struct MarketingReadPlanBackend;

impl NativeReadPlanBackend for MarketingReadPlanBackend {
    fn plan<'a>(&'a self, request: NativeReadPlanRequest<'a>) -> NativeReadPlanFuture<'a> {
        let result = plan(request.kind, request.scope);
        Box::pin(async move { result })
    }
}

struct MarketingPlanExecutors {
    by_target: BTreeMap<(String, String), Arc<dyn MarketingPlanExecutePort>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

impl MarketingPlanExecutePort for MarketingPlanExecutors {
    fn execute_plan<'a>(
        &'a self,
        request: MarketingPlanExecuteRequest<'a>,
    ) -> MarketingPlanExecuteFuture<'a> {
        let executor = self
            .by_target
            .get(&(request.host.to_owned(), request.holding_slug.to_owned()))
            .cloned();
        Box::pin(async move {
            let executor = executor.ok_or_else(missing)?;
            executor.execute_plan(request).await
        })
    }
}

fn composed(
    targets: Vec<NativeReadPlanTarget>,
    executors: BTreeMap<(String, String), Arc<dyn MarketingPlanExecutePort>>,
) -> Result<Router, BusinessError> {
    let plan_executor: Option<Arc<dyn MarketingPlanExecutePort>> = if executors.is_empty() {
        None
    } else {
        Some(Arc::new(MarketingPlanExecutors {
            by_target: executors,
        }))
    };
    native_marketing_read_router_with_plan_executor(targets, plan_executor)
}

pub fn marketing_read_composed_router(
    host: impl Into<String>,
    holding_slug: impl Into<String>,
    origin: impl Into<String>,
) -> Result<Router, BusinessError> {
    native_marketing_read_router(vec![NativeReadPlanTarget {
        host: host.into(),
        holding_slug: holding_slug.into(),
        origin: origin.into(),
        backend: Arc::new(MarketingReadPlanBackend),
    }])
}

pub fn marketing_read_all_composed_router(
    targets: Vec<(String, String, String)>,
) -> Result<Router, BusinessError> {
    native_marketing_read_router(
        targets
            .into_iter()
            .map(|(host, holding_slug, origin)| NativeReadPlanTarget {
                host,
                holding_slug,
                origin,
                backend: Arc::new(MarketingReadPlanBackend),
            })
            .collect(),
    )
}

pub fn marketing_read_execute_composed_router(
    host: impl Into<String>,
    holding_slug: impl Into<String>,
    origin: impl Into<String>,
    pool: DatabasePool,
) -> Result<Router, BusinessError> {
    let host = host.into();
    let holding_slug = holding_slug.into();
    let mut executors: BTreeMap<(String, String), Arc<dyn MarketingPlanExecutePort>> =
        BTreeMap::new();
    executors.insert(
        (host.clone(), holding_slug.clone()),
        Arc::new(PgMarketingPlanExecutor::new(pool)),
    );
    composed(
        vec![NativeReadPlanTarget {
            host,
            holding_slug,
            origin: origin.into(),
            backend: Arc::new(MarketingReadPlanBackend),
        }],
        executors,
    )
}

pub fn marketing_read_execute_all_composed_router(
    targets: Vec<(String, String, String, DatabasePool)>,
) -> Result<Router, BusinessError> {
    let mut plan_targets = Vec::with_capacity(targets.len());
    let mut executors: BTreeMap<(String, String), Arc<dyn MarketingPlanExecutePort>> =
        BTreeMap::new();
    for (host, holding_slug, origin, pool) in targets {
        executors.insert(
            (host.clone(), holding_slug.clone()),
            Arc::new(PgMarketingPlanExecutor::new(pool)),
        );
        plan_targets.push(NativeReadPlanTarget {
            host,
            holding_slug,
            origin,
            backend: Arc::new(MarketingReadPlanBackend),
        });
    }
    composed(plan_targets, executors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_marketing_server::public::native_guard::GUARD_FORM_CONTENT_EXISTS;
    use erpx_marketing_server::public::native_read as kinds;
    use erpx_platform_runtime_server::public::http_support::{
        Body, Request, StatusCode, body::to_bytes,
    };
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PoolLimits, connect_pool_lazy,
    };
    use serde_json::Value;
    use std::sync::Mutex;
    use tower::ServiceExt;

    fn pool() -> DatabasePool {
        connect_pool_lazy(
            &DatabaseConfig::from_url("postgres://erpx_test_admin@127.0.0.1:5432/postgres")
                .unwrap(),
            PoolLimits::default(),
        )
        .unwrap()
    }

    struct Stub {
        seen: Arc<Mutex<Vec<String>>>,
        rows: Option<Value>,
        deny: bool,
    }

    impl MarketingPlanExecutePort for Stub {
        fn execute_plan<'a>(
            &'a self,
            request: MarketingPlanExecuteRequest<'a>,
        ) -> MarketingPlanExecuteFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}|{}|{}",
                    request.host, request.holding_slug, request.kind
                ));
                if self.deny {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PLAN_DENIED",
                        "Denied.",
                    ));
                }
                Ok(self.rows.clone().unwrap_or(Value::Null))
            })
        }
    }

    fn stub_router(
        acme_rows: Value,
        north_rows: Value,
        deny: bool,
    ) -> (Router, Arc<Mutex<Vec<String>>>, Arc<Mutex<Vec<String>>>) {
        let acme_seen = Arc::new(Mutex::new(Vec::new()));
        let north_seen = Arc::new(Mutex::new(Vec::new()));
        let mut executors: BTreeMap<(String, String), Arc<dyn MarketingPlanExecutePort>> =
            BTreeMap::new();
        executors.insert(
            ("acme.example.test".to_owned(), "acme".to_owned()),
            Arc::new(Stub {
                seen: acme_seen.clone(),
                rows: Some(acme_rows),
                deny,
            }),
        );
        executors.insert(
            ("north.example.test".to_owned(), "north".to_owned()),
            Arc::new(Stub {
                seen: north_seen.clone(),
                rows: Some(north_rows),
                deny,
            }),
        );
        let targets = vec![
            NativeReadPlanTarget {
                host: "acme.example.test".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.example.test".to_owned(),
                backend: Arc::new(MarketingReadPlanBackend),
            },
            NativeReadPlanTarget {
                host: "north.example.test".to_owned(),
                holding_slug: "north".to_owned(),
                origin: "https://north.example.test".to_owned(),
                backend: Arc::new(MarketingReadPlanBackend),
            },
        ];
        (composed(targets, executors).unwrap(), acme_seen, north_seen)
    }

    async fn post(
        router: &Router,
        path: &str,
        host: &str,
        origin: &str,
        body: &str,
    ) -> (StatusCode, Value) {
        let request = Request::builder()
            .method("POST")
            .uri(path)
            .header("host", host)
            .header("origin", origin)
            .header("content-type", "application/json")
            .header("x-erpx-context-company", "company-1")
            .header("x-erpx-context-user", "user-1")
            .header("x-erpx-context-assignment", "assignment-1")
            .header("x-erpx-context-role", "owner")
            .header(
                "x-erpx-context-permissions",
                "records.read,records.write,finance.read",
            )
            .body(Body::from(body.to_owned()))
            .unwrap();
        let response = router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 8192).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    const FULL_SCOPE: &str = r#"{"assetId":"asset-1","companyId":"company-1","version":3,"campaignId":"campaign-1","commandId":"command-1","operation":"marketing.asset.activate","recordId":"record-1","actorId":"user-1","submissionKey":"submission-1","assignmentId":"assignment-1","userId":"user-1","role":"owner","departmentId":"department-1","workIds":"[\"candidate-1\"]"}"#;

    #[test]
    fn executor_resolves_owner_reads_only() {
        for kind in kinds::kinds() {
            assert!(PgMarketingPlanExecutor::resolves(kind), "{kind}");
        }
        for kind in kinds::lock_kinds() {
            assert!(PgMarketingPlanExecutor::resolves(kind), "{kind}");
        }
        for kind in [
            GUARD_FORM_CONTENT_EXISTS,
            "marketing_attachment_asset_version_step",
            "marketing_attachment_campaign_version_step",
        ] {
            assert!(PgMarketingPlanExecutor::resolves(kind), "{kind}");
        }
        for kind in ["marketing_campaigns_read", "marketing_stmt_6", "bogus.read", ""] {
            assert!(!PgMarketingPlanExecutor::resolves(kind), "{kind}");
        }
    }

    #[tokio::test]
    async fn execute_mount_rejects_empty_and_duplicate_targets() {
        assert_eq!(
            marketing_read_execute_all_composed_router(vec![])
                .unwrap_err()
                .code,
            "MARKETING_READ_ROUTE_CONFIG_INVALID"
        );
        let duplicate = (
            "acme.example.test".to_owned(),
            "acme".to_owned(),
            "https://acme.example.test".to_owned(),
            pool(),
        );
        assert_eq!(
            marketing_read_execute_all_composed_router(vec![duplicate.clone(), duplicate])
                .unwrap_err()
                .code,
            "MARKETING_READ_ROUTE_CONFIG_INVALID"
        );
        assert!(
            marketing_read_execute_composed_router(
                "acme.example.test",
                "acme",
                "https://acme.example.test",
                pool(),
            )
            .is_ok()
        );
        assert!(
            marketing_read_execute_all_composed_router(vec![(
                "acme.example.test".to_owned(),
                "acme".to_owned(),
                "https://acme.example.test".to_owned(),
                pool(),
            )])
            .is_ok()
        );
    }

    #[tokio::test]
    async fn execute_router_returns_rows_per_holding_and_keeps_other_kinds_planned() {
        let (router, acme_seen, north_seen) = stub_router(
            serde_json::json!([{"id": "asset-1", "company_id": "company-1"}]),
            serde_json::json!([{"id": "asset-9", "company_id": "company-9"}]),
            false,
        );
        let read_body = format!(r#"{{"kind":"marketing-asset-point","scope":{FULL_SCOPE}}}"#);
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/marketing/read-plan",
            "acme.example.test",
            "https://acme.example.test",
            &read_body,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["id"], "asset-1");
        assert!(
            payload["data"]["statement"]["sql"]
                .as_str()
                .unwrap()
                .starts_with("SELECT")
        );
        assert_eq!(
            acme_seen.lock().unwrap().as_slice(),
            &["acme.example.test|acme|marketing-asset-point".to_owned()]
        );
        assert!(north_seen.lock().unwrap().is_empty());
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/north/marketing/read-plan",
            "north.example.test",
            "https://north.example.test",
            &read_body,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["id"], "asset-9");
        assert_eq!(
            north_seen.lock().unwrap().as_slice(),
            &["north.example.test|north|marketing-asset-point".to_owned()]
        );
        let lock_body =
            format!(r#"{{"kind":"marketing-lock-form-versioned","scope":{FULL_SCOPE}}}"#);
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/marketing/read-plan",
            "acme.example.test",
            "https://acme.example.test",
            &lock_body,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert!(payload["data"]["statement"]["sql"].is_string());
        assert_eq!(payload["data"]["rows"][0]["id"], "asset-1");
        let guard_body =
            format!(r#"{{"kind":"marketing_guard_form_content_exists","scope":{FULL_SCOPE}}}"#);
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/marketing/read-plan",
            "acme.example.test",
            "https://acme.example.test",
            &guard_body,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert!(payload["data"]["condition"].is_string());
        assert_eq!(acme_seen.lock().unwrap().len(), 3);
        assert_eq!(north_seen.lock().unwrap().len(), 1);
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/unknown/marketing/read-plan",
            "acme.example.test",
            "https://acme.example.test",
            &read_body,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{payload}");
        assert_eq!(payload["error"]["code"], "NOT_FOUND");
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/marketing/read-plan",
            "acme.example.test",
            "https://other.example.test",
            &read_body,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{payload}");
        assert_eq!(payload["error"]["code"], "ORIGIN_FORBIDDEN");
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/marketing/read-plan",
            "acme.example.test",
            "https://acme.example.test",
            r#"{"kind":"bogus.read","scope":{}}"#,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{payload}");
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/marketing/read-plan",
            "acme.example.test",
            "https://acme.example.test",
            r#"{"kind":"marketing-asset-point","scope":{}}"#,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{payload}");
        assert_eq!(payload["error"]["code"], "MARKETING_READ_SCOPE_REQUIRED");
        assert_eq!(acme_seen.lock().unwrap().len(), 3);
        assert_eq!(north_seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn denying_executor_fails_closed_and_lock_still_plans() {
        let (router, acme_seen, _) = stub_router(Value::Null, Value::Null, true);
        let read_body = format!(r#"{{"kind":"marketing-asset-point","scope":{FULL_SCOPE}}}"#);
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/marketing/read-plan",
            "acme.example.test",
            "https://acme.example.test",
            &read_body,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{payload}");
        assert_eq!(payload["error"]["code"], "PLAN_DENIED");
        assert!(payload.get("data").is_none());
        assert_eq!(acme_seen.lock().unwrap().len(), 1);
        let lock_body =
            format!(r#"{{"kind":"marketing-lock-form-versioned","scope":{FULL_SCOPE}}}"#);
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/marketing/read-plan",
            "acme.example.test",
            "https://acme.example.test",
            &lock_body,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{payload}");
        assert_eq!(payload["error"]["code"], "PLAN_DENIED");
        assert!(payload.get("data").is_none());
        assert_eq!(acme_seen.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn published_form_read_stays_on_resolved_target() {
        let (router, acme_seen, north_seen) = stub_router(
            serde_json::json!([{"id": "form-1", "status": "active"}]),
            serde_json::json!([{"id": "form-9", "status": "draft"}]),
            false,
        );
        let body = format!(r#"{{"kind":"active-form-public","scope":{FULL_SCOPE}}}"#);
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/marketing/read-plan",
            "acme.example.test",
            "https://acme.example.test",
            &body,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["id"], "form-1");
        let sql = payload["data"]["statement"]["sql"].as_str().unwrap();
        assert!(sql.contains("kind='form' AND status='active'"), "{sql}");
        assert_eq!(
            acme_seen.lock().unwrap().as_slice(),
            &["acme.example.test|acme|active-form-public".to_owned()]
        );
        assert!(north_seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn missing_executor_fails_closed() {
        let north_seen = Arc::new(Mutex::new(Vec::new()));
        let mut executors: BTreeMap<(String, String), Arc<dyn MarketingPlanExecutePort>> =
            BTreeMap::new();
        executors.insert(
            ("north.example.test".to_owned(), "north".to_owned()),
            Arc::new(Stub {
                seen: north_seen.clone(),
                rows: Some(serde_json::json!([{"id": "form-9", "status": "draft"}])),
                deny: false,
            }),
        );
        let targets = vec![NativeReadPlanTarget {
            host: "acme.example.test".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example.test".to_owned(),
            backend: Arc::new(MarketingReadPlanBackend),
        }];
        let router = composed(targets, executors).unwrap();
        let body = format!(r#"{{"kind":"active-form-public","scope":{FULL_SCOPE}}}"#);
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/marketing/read-plan",
            "acme.example.test",
            "https://acme.example.test",
            &body,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{payload}");
        assert_eq!(payload["error"]["code"], "NOT_FOUND");
        assert!(payload.get("data").is_none());
        assert!(north_seen.lock().unwrap().is_empty());
    }
}
