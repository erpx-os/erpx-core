use crate::adapters::native_read_http::{
    NativeReadPlanBackend, NativeReadPlanFuture, NativeReadPlanRequest, plan,
};
use crate::adapters::plan_execute::{execute_plan_statement, resolve_plan, unavailable};
use crate::public::native_read::{invalid, is_owner_read};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;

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
}

impl NativeReadPlanBackend for PgAssetsReadBackend {
    fn plan<'a>(&'a self, request: NativeReadPlanRequest<'a>) -> NativeReadPlanFuture<'a> {
        Box::pin(async move {
            if !Self::executes_read(request.kind) {
                return plan(request.kind, request.scope);
            }
            let planned = plan(request.kind, request.scope)?;
            let caller = planned
                .get("caller")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(invalid)?
                .to_owned();
            let scope = request.scope.as_scope();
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_read_http::NativeReadPlanScope;
    use crate::public::native_read as kinds;
    use erpx_platform_runtime_server::public::http_support::HeaderMap;
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PoolLimits, connect_pool_lazy,
    };
    use std::time::Duration;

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
            company_id: Some("company-1".into()),
            is_base: Some(true),
            target_id: Some("target-1".into()),
            assignment_id: Some("assignment-1".into()),
            user_id: Some("user-1".into()),
            role: Some("owner".into()),
            branch_id: None,
            department_id: Some("department-1".into()),
            finance_asset_id: Some("finance-1".into()),
            witness: Some("witness-1".into()),
            from_ms: Some(1_704_067_200_000),
            to_ms: Some(1_735_689_600_000),
            assignment_version: Some(7),
            role_revision: Some(3),
            session_id: Some("session-1".into()),
            identity_version: Some(2),
            emergency_until: Some(9_999_999_999_999),
            revision: Some(5),
            hr_appointment_version: Some(11),
        }
    }

    fn request<'a>(
        headers: &'a HeaderMap,
        scope: &'a NativeReadPlanScope,
        kind: &'a str,
    ) -> NativeReadPlanRequest<'a> {
        NativeReadPlanRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers,
            kind,
            scope,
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
    async fn guards_locks_and_predicates_return_exact_plans_without_execution() {
        let backend = backend();
        let headers = HeaderMap::new();
        let scope = full_scope();
        for kind in [
            kinds::GD_FILE_AUTHORITY,
            kinds::GD_OWNER_SOURCE,
            kinds::LK_ASSIGNMENT,
            kinds::LK_FINANCE_ASSET,
            kinds::PD_S_OPEN,
            kinds::PD_NATIVE_ASSET,
        ] {
            let value = backend
                .plan(request(&headers, &scope, kind))
                .await
                .unwrap_or_else(|e| panic!("{kind}: {e:?}"));
            let entry = kinds::plan(kind).unwrap();
            assert_eq!(value["kind"], kind, "{kind}");
            assert_eq!(value["statement"]["sql"], entry.sql, "{kind}");
            let values = value["statement"]["values"].as_array().unwrap();
            assert_eq!(values.len(), entry.binds.len(), "{kind}");
            assert!(value.get("rows").is_none(), "{kind}");
        }
    }

    #[tokio::test]
    async fn forged_kinds_fail_invalid_before_the_pool() {
        let backend = backend();
        let headers = HeaderMap::new();
        let scope = full_scope();
        for kind in ["bogus.read", "", "asset-metric-permission "] {
            let error = backend
                .plan(request(&headers, &scope, kind))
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
        let error = backend
            .plan(request(
                &headers,
                &scope,
                kinds::RD_FS_ASSET_ATTACHMENT_IMAGE,
            ))
            .await
            .unwrap_err();
        assert_eq!(error.code, "ASSETS_READ_SCOPE_REQUIRED");
        let mut scope = NativeReadPlanScope::default();
        scope.company_id = Some("company-1".into());
        let error = backend
            .plan(request(
                &headers,
                &scope,
                kinds::RD_METRIC_SOURCE_ENFORCED_ASSETS,
            ))
            .await
            .unwrap_err();
        assert_eq!(error.code, "ASSETS_READ_SCOPE_REQUIRED");
    }
}
