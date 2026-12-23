//! Composition for the native Manufacturing read-plan route.
//! Standalone module; the lead mounts the router and injects this backend.
use erpx_manufacturing_server::public::native_command::invalid;
use erpx_manufacturing_server::public::native_command_http::{
    NativePlanExecuteFuture, NativeReadPlanBackend, NativeReadPlanFuture, NativeReadPlanRequest,
    NativeReadPlanTarget, PgNativePlanExecutor, native_manufacturing_read_router, plan,
};
use erpx_platform_runtime_server::public::http_support::Router;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::sync::Arc;

/// Pure owner backend: a closed `RD_*` kind and bounded caller scope resolve to
/// one exact static statement from the frozen plan registry. No database
/// access, no caller SQL and no TypeScript fallback. The caller executes the
/// returned statement on its own unit with its own snapshot.
pub struct ManufacturingReadPlanBackend;

impl NativeReadPlanBackend for ManufacturingReadPlanBackend {
    fn plan<'a>(&'a self, request: NativeReadPlanRequest<'a>) -> NativeReadPlanFuture<'a> {
        let result = plan(request.kind, request.scope);
        Box::pin(async move { result })
    }
}

pub fn manufacturing_read_composed_router(
    host: impl Into<String>,
    holding_slug: impl Into<String>,
    origin: impl Into<String>,
) -> Result<Router, BusinessError> {
    native_manufacturing_read_router(vec![NativeReadPlanTarget {
        host: host.into(),
        holding_slug: holding_slug.into(),
        origin: origin.into(),
        backend: Arc::new(ManufacturingReadPlanBackend),
    }])
}

/// Mount every registered Holding target on one router. The caller supplies
/// only exact registered host/slug/origin triples; the owner backend is fixed.
pub fn manufacturing_read_all_composed_router(
    targets: Vec<(String, String, String)>,
) -> Result<Router, BusinessError> {
    native_manufacturing_read_router(
        targets
            .into_iter()
            .map(|(host, holding_slug, origin)| NativeReadPlanTarget {
                host,
                holding_slug,
                origin,
                backend: Arc::new(ManufacturingReadPlanBackend),
            })
            .collect(),
    )
}

fn with_statement(data: Value, planned: &Value) -> Result<Value, BusinessError> {
    let mut object = data.as_object().cloned().ok_or_else(invalid)?;
    let statement = planned.get("statement").cloned().ok_or_else(invalid)?;
    if !statement.is_object() {
        return Err(invalid());
    }
    object.insert("statement".to_owned(), statement);
    Ok(Value::Object(object))
}

pub struct ManufacturingReadExecuteBackend {
    executor: PgNativePlanExecutor,
}

impl ManufacturingReadExecuteBackend {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            executor: PgNativePlanExecutor::new(pool),
        }
    }
}

impl NativeReadPlanBackend for ManufacturingReadExecuteBackend {
    fn plan<'a>(&'a self, request: NativeReadPlanRequest<'a>) -> NativeReadPlanFuture<'a> {
        self.executor.plan(request)
    }

    fn execute_plan<'a>(
        &'a self,
        request: NativeReadPlanRequest<'a>,
    ) -> NativePlanExecuteFuture<'a> {
        Box::pin(async move {
            let kind = request.kind;
            let scope = request.scope;
            let Some(data) = self.executor.execute_plan(request).await? else {
                return Ok(None);
            };
            let planned = plan(kind, scope)?;
            Ok(Some(with_statement(data, &planned)?))
        })
    }
}

pub fn manufacturing_read_execute_composed_router(
    host: impl Into<String>,
    holding_slug: impl Into<String>,
    origin: impl Into<String>,
    pool: DatabasePool,
) -> Result<Router, BusinessError> {
    native_manufacturing_read_router(vec![NativeReadPlanTarget {
        host: host.into(),
        holding_slug: holding_slug.into(),
        origin: origin.into(),
        backend: Arc::new(ManufacturingReadExecuteBackend::new(pool)),
    }])
}

pub fn manufacturing_read_execute_all_composed_router(
    targets: Vec<(String, String, String, DatabasePool)>,
) -> Result<Router, BusinessError> {
    native_manufacturing_read_router(
        targets
            .into_iter()
            .map(|(host, holding_slug, origin, pool)| NativeReadPlanTarget {
                host,
                holding_slug,
                origin,
                backend: Arc::new(ManufacturingReadExecuteBackend::new(pool)),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{
        Body, Request, StatusCode, body::to_bytes,
    };
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PoolLimits, connect_pool_lazy,
    };
    use serde_json::Value as JsonValue;
    use std::time::Duration;
    use tower::ServiceExt;

    fn pool() -> DatabasePool {
        let config = DatabaseConfig::from_url("postgres://unused.invalid/erpx").unwrap();
        connect_pool_lazy(
            &config,
            PoolLimits {
                max_connections: 1,
                acquire_timeout: Duration::from_secs(1),
            },
        )
        .unwrap()
    }

    async fn post(router: &Router, path: &str, origin: &str, body: &str) -> (StatusCode, JsonValue) {
        let request = Request::builder()
            .method("POST")
            .uri(path)
            .header("host", "acme.example.test")
            .header("origin", origin)
            .header("content-type", "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap();
        let response = router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 16384).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(JsonValue::Null),
        )
    }

    #[test]
    fn execute_rows_keep_empty_and_gain_statement() {
        let planned = serde_json::json!({
            "kind": "order-detail",
            "caller": "caller-1",
            "statement": {
                "sql": "SELECT id FROM manufacturing_orders WHERE id=?",
                "values": ["order-1"]
            }
        });
        let data = serde_json::json!({
            "kind": "order-detail",
            "caller": "caller-1",
            "rows": []
        });
        let merged = with_statement(data, &planned).unwrap();
        assert_eq!(merged["rows"], serde_json::json!([]));
        assert_eq!(merged["statement"]["sql"], planned["statement"]["sql"]);
        assert_eq!(merged["statement"]["values"], serde_json::json!(["order-1"]));
        assert_eq!(merged["kind"], "order-detail");
        assert_eq!(merged["caller"], "caller-1");
        let data = serde_json::json!({
            "kind": "order-detail",
            "caller": "caller-1",
            "rows": [{"id": "order-1"}]
        });
        let merged = with_statement(data, &planned).unwrap();
        assert_eq!(merged["rows"][0]["id"], "order-1");
        assert_eq!(merged["statement"]["values"], serde_json::json!(["order-1"]));
        let error = with_statement(serde_json::json!([]), &planned).unwrap_err();
        assert_eq!(error.code, "MANUFACTURING_READ_PLAN_INVALID");
        let error = with_statement(
            serde_json::json!({"kind": "order-detail", "rows": []}),
            &serde_json::json!({"kind": "order-detail"}),
        )
        .unwrap_err();
        assert_eq!(error.code, "MANUFACTURING_READ_PLAN_INVALID");
        let error = with_statement(
            serde_json::json!({"kind": "order-detail", "rows": []}),
            &serde_json::json!({"statement": "SELECT 1"}),
        )
        .unwrap_err();
        assert_eq!(error.code, "MANUFACTURING_READ_PLAN_INVALID");
    }

    #[tokio::test]
    async fn execute_mount_rejects_empty_and_duplicate_targets() {
        assert_eq!(
            manufacturing_read_execute_all_composed_router(vec![])
                .unwrap_err()
                .code,
            "MANUFACTURING_READ_ROUTE_CONFIG_INVALID"
        );
        let duplicate = (
            "acme.example.test".to_owned(),
            "acme".to_owned(),
            "https://acme.example.test".to_owned(),
            pool(),
        );
        assert_eq!(
            manufacturing_read_execute_all_composed_router(vec![duplicate.clone(), duplicate])
                .unwrap_err()
                .code,
            "MANUFACTURING_READ_ROUTE_CONFIG_INVALID"
        );
        assert!(
            manufacturing_read_execute_composed_router(
                "acme.example.test",
                "acme",
                "https://acme.example.test",
                pool(),
            )
            .is_ok()
        );
        assert!(
            manufacturing_read_execute_all_composed_router(vec![(
                "acme.example.test".to_owned(),
                "acme".to_owned(),
                "https://acme.example.test".to_owned(),
                pool(),
            )])
            .is_ok()
        );
    }

    #[tokio::test]
    async fn plan_only_router_unchanged_and_execute_guard_and_write_stay_planned() {
        let plan_router =
            manufacturing_read_composed_router("acme.example.test", "acme", "https://acme.example.test")
                .unwrap();
        let (status, payload) = post(
            &plan_router,
            "/api/v1/holdings/acme/manufacturing/read-plan",
            "https://acme.example.test",
            r#"{"kind":"order-detail","scope":{"id":"order-1","companyId":"company-1","branchId":"branch-1"}}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"]["kind"], "order-detail");
        assert!(payload["data"]["statement"]["sql"].as_str().unwrap().starts_with("SELECT"));
        assert!(payload["data"].get("rows").is_none());
        let execute_router = manufacturing_read_execute_composed_router(
            "acme.example.test",
            "acme",
            "https://acme.example.test",
            pool(),
        )
        .unwrap();
        let (status, payload) = post(
            &execute_router,
            "/api/v1/holdings/acme/manufacturing/read-plan",
            "https://acme.example.test",
            r#"{"kind":"guard-approved-specification","scope":{"id":"spec-1","companyId":"company-1","version":3}}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"]["kind"], "guard-approved-specification");
        assert!(payload["data"]["statement"]["sql"].as_str().unwrap().starts_with("EXISTS"));
        assert!(payload["data"].get("rows").is_none());
        let (status, payload) = post(
            &execute_router,
            "/api/v1/holdings/acme/manufacturing/write-plan",
            "https://acme.example.test",
            r#"{"kind":"manufacturing_write_order_version_step","values":[1798761600000,"order-1",3]}"#,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert!(
            payload["data"]["statements"][0]["sql"]
                .as_str()
                .unwrap()
                .starts_with("UPDATE manufacturing_orders"),
            "{payload}"
        );
        let values = payload["data"]["statements"][0]["values"].as_array().unwrap();
        assert_eq!(values.len(), 3);
        assert_eq!(values[0].as_i64(), Some(1798761600000));
        assert_eq!(values[1], "order-1");
        assert_eq!(values[2].as_i64(), Some(3));
        assert!(payload["data"].get("executed").is_none());
        assert!(payload["data"].get("rows").is_none());
        let (status, payload) = post(
            &execute_router,
            "/api/v1/holdings/unknown/manufacturing/read-plan",
            "https://acme.example.test",
            r#"{"kind":"order-detail","scope":{"id":"order-1","companyId":"company-1","branchId":"branch-1"}}"#,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{payload}");
        assert_eq!(payload["error"]["code"], "NOT_FOUND");
        assert!(payload.get("data").is_none());
        let (status, payload) = post(
            &plan_router,
            "/api/v1/holdings/acme/manufacturing/read-plan",
            "https://evil.example.test",
            r#"{"kind":"order-detail","scope":{"id":"order-1","companyId":"company-1","branchId":"branch-1"}}"#,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{payload}");
        assert_eq!(payload["error"]["code"], "ORIGIN_FORBIDDEN");
        assert!(payload.get("data").is_none());
    }
}
