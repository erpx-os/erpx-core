use crate::adapters::native_read_http::{
    AssetsPlanExecuteFuture, AssetsPlanExecutePort, AssetsPlanExecuteRequest,
    NativeReadActorPort, NativeReadPlanBackend, NativeReadPlanFuture, NativeReadPlanRequest,
    NativeReadPlanTarget, native_assets_read_router_with_plan_executor, plan,
};
use crate::adapters::plan_execute::{
    PgAssetsPlanExecutor, execute_plan_statement, resolve_plan, unavailable,
};
use crate::public::native_read::{invalid, is_owner_guard, is_owner_lock, is_owner_read, plan as registry_plan};
use erpx_platform_runtime_server::public::http_support::Router;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use std::sync::Arc;

pub struct PgAssetsReadBackend {
    pool: DatabasePool,
}

impl PgAssetsReadBackend {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    pub fn executes_read(kind: &str) -> bool {
        is_owner_read(kind)
    }

    pub fn executes_plan(kind: &str) -> bool {
        is_owner_read(kind) || is_owner_guard(kind) || is_owner_lock(kind)
    }
}

impl NativeReadPlanBackend for PgAssetsReadBackend {
    fn plan<'a>(&'a self, request: NativeReadPlanRequest<'a>) -> NativeReadPlanFuture<'a> {
        Box::pin(async move {
            if registry_plan(request.kind).is_none() {
                return Err(invalid());
            }
            if !Self::executes_read(request.kind) {
                return Err(unavailable());
            }
            let planned = plan(request.kind, request.scope, request.actor)?;
            let caller = planned
                .get("caller")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(invalid)?
                .to_owned();
            let scope = request.scope.as_scope(request.actor);
            let resolved = resolve_plan(request.kind, &scope)?;
            let kind = resolved.kind.clone();
            let unit = PgUnitOfWork::new(self.pool.clone());
            let executed = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let resolved = resolved.clone();
                    Box::pin(async move {
                        execute_plan_statement(
                            connection,
                            &resolved.sql,
                            &resolved.fields,
                            &resolved.binds,
                            resolved.guard,
                        )
                        .await
                        .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => unavailable(),
                })?;
            let rows = executed.get("rows").cloned().ok_or_else(unavailable)?;
            Ok(serde_json::json!({"kind": kind, "caller": caller, "rows": rows}))
        })
    }
}

impl AssetsPlanExecutePort for PgAssetsReadBackend {
    fn execute_plan<'a>(
        &'a self,
        request: AssetsPlanExecuteRequest<'a>,
    ) -> AssetsPlanExecuteFuture<'a> {
        Box::pin(async move {
            let executor = PgAssetsPlanExecutor::new(self.pool.clone());
            executor.execute_plan(request).await
        })
    }
}

struct RoutedAssetsPlanExecutor {
    targets: std::collections::BTreeMap<(String, String), Arc<PgAssetsReadBackend>>,
}

impl AssetsPlanExecutePort for RoutedAssetsPlanExecutor {
    fn execute_plan<'a>(
        &'a self,
        request: AssetsPlanExecuteRequest<'a>,
    ) -> AssetsPlanExecuteFuture<'a> {
        Box::pin(async move {
            let backend = self
                .targets
                .get(&(request.host.to_owned(), request.holding_slug.to_owned()))
                .ok_or_else(unavailable)?;
            backend.execute_plan(request).await
        })
    }
}

pub fn assets_read_postgres_router(
    host: impl Into<String>,
    holding_slug: impl Into<String>,
    origin: impl Into<String>,
    pool: DatabasePool,
    actor: Arc<dyn NativeReadActorPort>,
) -> Result<Router, BusinessError> {
    assets_read_postgres_all_router(
        vec![(host.into(), holding_slug.into(), origin.into(), pool)],
        actor,
    )
}

pub fn assets_read_postgres_all_router(
    targets: Vec<(String, String, String, DatabasePool)>,
    actor: Arc<dyn NativeReadActorPort>,
) -> Result<Router, BusinessError> {
    let mut configured = Vec::with_capacity(targets.len());
    let mut executors = std::collections::BTreeMap::new();
    for (host, holding_slug, origin, pool) in targets {
        let backend = Arc::new(PgAssetsReadBackend::new(pool));
        executors.insert((host.clone(), holding_slug.clone()), backend.clone());
        let plan_backend: Arc<dyn NativeReadPlanBackend> = backend;
        configured.push(NativeReadPlanTarget {
            host,
            holding_slug,
            origin,
            backend: plan_backend,
            actor: Some(actor.clone()),
        });
    }
    let executor: Arc<dyn AssetsPlanExecutePort> = Arc::new(RoutedAssetsPlanExecutor {
        targets: executors,
    });
    native_assets_read_router_with_plan_executor(configured, Some(executor))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_read_http::{
        NativeReadActorFuture, NativeReadActorPort, NativeReadPlanScope, ValidatedActor,
    };
    use crate::public::native_read as kinds;
    use erpx_platform_runtime_server::public::http_support::{
        HeaderMap, StatusCode, body::Body, header,
    };
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PoolLimits, connect_pool_lazy,
    };
    use std::time::Duration;
    use tower::ServiceExt;

    fn lazy_pool() -> DatabasePool {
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

    fn backend() -> PgAssetsReadBackend {
        PgAssetsReadBackend::new(lazy_pool())
    }

    fn full_scope() -> NativeReadPlanScope {
        NativeReadPlanScope {
            asset_id: Some("asset-1".into()),
            is_base: Some(true),
            target_id: Some("target-1".into()),
            finance_asset_id: Some("finance-1".into()),
            witness: Some("witness-1".into()),
            from_ms: Some(1_704_067_200_000),
            to_ms: Some(1_735_689_600_000),
        }
    }

    fn actor() -> ValidatedActor {
        ValidatedActor {
            company_id: "company-1".into(),
            assignment_id: Some("assignment-1".into()),
            user_id: Some("user-1".into()),
            role: Some("owner".into()),
            branch_id: None,
            department_id: Some("department-1".into()),
            assignment_version: Some(7),
            role_revision: Some(3),
            session_id: Some("session-1".into()),
            identity_version: Some(2),
            emergency_until: Some(9_999_999_999_999),
            revision: Some(5),
            hr_appointment_version: Some(11),
        }
    }

    struct StubActor;

    impl NativeReadActorPort for StubActor {
        fn actor<'a>(
            &'a self,
            _host: &'a str,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> NativeReadActorFuture<'a> {
            Box::pin(async move { Ok(actor()) })
        }
    }

    fn stub_actor() -> Arc<dyn NativeReadActorPort> {
        Arc::new(StubActor)
    }

    fn request<'a>(
        headers: &'a HeaderMap,
        scope: &'a NativeReadPlanScope,
        actor: &'a ValidatedActor,
        kind: &'a str,
    ) -> NativeReadPlanRequest<'a> {
        NativeReadPlanRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers,
            kind,
            scope,
            actor,
        }
    }

    #[test]
    fn only_owner_reads_execute_every_other_kind_plans() {
        for kind in kinds::kinds() {
            assert!(PgAssetsReadBackend::executes_read(kind), "{kind}");
        }
        for kind in kinds::guard_kinds()
            .chain(kinds::lock_kinds())
            .chain(kinds::predicate_kinds())
        {
            assert!(!PgAssetsReadBackend::executes_read(kind), "{kind}");
        }
        for kind in ["bogus.read", "", "SELECT * FROM operational_assets"] {
            assert!(!PgAssetsReadBackend::executes_read(kind), "{kind}");
        }
    }

    #[tokio::test]
    async fn guards_locks_and_predicates_fail_closed_without_execution() {
        let backend = backend();
        let headers = HeaderMap::new();
        let scope = full_scope();
        let actor = actor();
        for kind in [
            kinds::GD_FILE_AUTHORITY,
            kinds::GD_OWNER_SOURCE,
            kinds::LK_ASSIGNMENT,
            kinds::LK_FINANCE_ASSET,
            kinds::PD_S_OPEN,
            kinds::PD_NATIVE_ASSET,
        ] {
            let error = backend
                .plan(request(&headers, &scope, &actor, kind))
                .await
                .unwrap_err();
            assert_eq!(error.code, "ASSETS_READ_PLAN_UNAVAILABLE", "{kind}");
        }
        let empty = NativeReadPlanScope::default();
        for kind in [kinds::GD_FILE_AUTHORITY, kinds::LK_ASSIGNMENT, kinds::PD_S_OPEN] {
            let error = backend
                .plan(request(&headers, &empty, &actor, kind))
                .await
                .unwrap_err();
            assert_eq!(error.code, "ASSETS_READ_PLAN_UNAVAILABLE", "{kind}");
        }
    }

    #[tokio::test]
    async fn forged_kinds_fail_invalid_before_the_pool() {
        let backend = backend();
        let headers = HeaderMap::new();
        let scope = full_scope();
        let actor = actor();
        for kind in ["bogus.read", "", "asset-metric-permission "] {
            let error = backend
                .plan(request(&headers, &scope, &actor, kind))
                .await
                .unwrap_err();
            assert_eq!(error.code, "ASSETS_READ_PLAN_INVALID", "{kind}");
        }
    }

    #[tokio::test]
    async fn company_and_assignment_bound_reads_require_scope_before_execution() {
        let backend = backend();
        let headers = HeaderMap::new();
        let mut scope = NativeReadPlanScope::default();
        scope.asset_id = Some("asset-1".into());
        let mut no_company = actor();
        no_company.company_id = String::new();
        let error = backend
            .plan(request(
                &headers,
                &scope,
                &no_company,
                kinds::RD_FS_ASSET_ATTACHMENT_IMAGE,
            ))
            .await
            .unwrap_err();
        assert_eq!(error.code, "UNAUTHENTICATED");
        let company_only = ValidatedActor {
            company_id: "company-1".into(),
            ..ValidatedActor::default()
        };
        let error = backend
            .plan(request(
                &headers,
                &scope,
                &company_only,
                kinds::RD_METRIC_SOURCE_ENFORCED_ASSETS,
            ))
            .await
            .unwrap_err();
        assert_eq!(error.code, "ASSETS_READ_SCOPE_REQUIRED");
    }

    #[test]
    fn executes_plan_covers_reads_guards_and_locks_only() {
        for kind in kinds::kinds()
            .chain(kinds::guard_kinds())
            .chain(kinds::lock_kinds())
        {
            assert!(PgAssetsReadBackend::executes_plan(kind), "{kind}");
        }
        for kind in kinds::predicate_kinds() {
            assert!(!PgAssetsReadBackend::executes_plan(kind), "{kind}");
        }
        for kind in ["bogus.read", "", "SELECT * FROM operational_assets"] {
            assert!(!PgAssetsReadBackend::executes_plan(kind), "{kind}");
        }
    }

    #[tokio::test]
    async fn executor_rejects_forged_predicate_and_unscoped_kinds_before_pool() {
        let backend = backend();
        let headers = HeaderMap::new();
        let scope = full_scope();
        let empty = NativeReadPlanScope::default();
        let actor = actor();
        for (kind, bound_scope, code) in [
            ("bogus.read", &scope, "ASSETS_READ_PLAN_INVALID"),
            (kinds::PD_NATIVE_ASSET, &scope, "ASSETS_READ_PLAN_INVALID"),
            (
                kinds::RD_FS_ASSET_ATTACHMENT_IMAGE,
                &empty,
                "ASSETS_READ_SCOPE_REQUIRED",
            ),
        ] {
            let error = backend
                .execute_plan(AssetsPlanExecuteRequest {
                    host: "acme.example.test",
                    holding_slug: "acme",
                    headers: &headers,
                    kind,
                    scope: bound_scope,
                    actor: &actor,
                })
                .await
                .unwrap_err();
            assert_eq!(error.code, code, "{kind}");
        }
        let company_only = ValidatedActor {
            company_id: "company-1".into(),
            ..ValidatedActor::default()
        };
        let error = backend
            .execute_plan(AssetsPlanExecuteRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                kind: kinds::RD_METRIC_SOURCE_ENFORCED_ASSETS,
                scope: &empty,
                actor: &company_only,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "ASSETS_READ_SCOPE_REQUIRED");
    }

    #[tokio::test]
    async fn router_helpers_build_and_reject_invalid_targets() {
        assert!(assets_read_postgres_router(
            "acme.example.test",
            "acme",
            "https://acme.example.test",
            lazy_pool(),
            stub_actor(),
        )
        .is_ok());
        assert!(assets_read_postgres_all_router(
            vec![(
                "acme.example.test".to_owned(),
                "acme".to_owned(),
                "https://acme.example.test".to_owned(),
                lazy_pool(),
            )],
            stub_actor(),
        )
        .is_ok());
        assert!(assets_read_postgres_all_router(Vec::new(), stub_actor()).is_err());
        assert!(assets_read_postgres_all_router(
            vec![
                (
                    "acme.example.test".to_owned(),
                    "acme".to_owned(),
                    "https://acme.example.test".to_owned(),
                    lazy_pool(),
                ),
                (
                    "acme.example.test".to_owned(),
                    "acme".to_owned(),
                    "https://acme.example.test".to_owned(),
                    lazy_pool(),
                ),
            ],
            stub_actor(),
        )
        .is_err());
        assert!(assets_read_postgres_router(
            "acme.example.test",
            "acme",
            "http://acme.example.test",
            lazy_pool(),
            stub_actor(),
        )
        .is_err());
    }

    fn scope_json() -> serde_json::Value {
        serde_json::json!({
            "assetId": "asset-1",
            "isBase": true,
            "targetId": "target-1",
            "financeAssetId": "finance-1",
            "witness": "witness-1",
            "fromMs": 1704067200000_i64,
            "toMs": 1735689600000_i64
        })
    }

    #[tokio::test]
    async fn predicate_route_fails_closed_without_statement_disclosure() {
        let router = assets_read_postgres_router(
            "acme.example.test",
            "acme",
            "https://acme.example.test",
            lazy_pool(),
            stub_actor(),
        )
        .unwrap();
        let body = serde_json::json!({"kind": kinds::PD_NATIVE_ASSET, "scope": scope_json()});
        let request = axum::http::Request::builder()
            .method(axum::http::Method::POST)
            .uri("/api/v1/holdings/acme/assets/predicate-plan")
            .header(header::HOST, "acme.example.test")
            .header(header::ORIGIN, "https://acme.example.test")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let response = router.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let bytes = erpx_platform_runtime_server::public::http_support::body::to_bytes(
            response.into_body(),
            usize::MAX,
        )
        .await
        .unwrap();
        let parsed: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(parsed["error"]["code"], "ASSETS_READ_PLAN_UNAVAILABLE");
        assert!(!String::from_utf8_lossy(&bytes).contains("statement"));
    }

    #[tokio::test]
    async fn forged_read_route_fails_invalid_without_touching_the_pool() {
        let router = assets_read_postgres_router(
            "acme.example.test",
            "acme",
            "https://acme.example.test",
            lazy_pool(),
            stub_actor(),
        )
        .unwrap();
        let body = serde_json::json!({"kind": "bogus.read", "scope": {}});
        let request = axum::http::Request::builder()
            .method(axum::http::Method::POST)
            .uri("/api/v1/holdings/acme/assets/read-plan")
            .header(header::HOST, "acme.example.test")
            .header(header::ORIGIN, "https://acme.example.test")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let response = router.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let bytes = erpx_platform_runtime_server::public::http_support::body::to_bytes(
            response.into_body(),
            usize::MAX,
        )
        .await
        .unwrap();
        let parsed: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(parsed["error"]["code"], "ASSETS_READ_PLAN_INVALID");
    }
}
