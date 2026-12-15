//! PostgreSQL backend for the Executive MCP endpoint (`/api/mcp/executive`).
//!
//! Implements the retained `handleExecutiveMcp` authentication chain over the
//! Runtime-owned stores: bearer hash lookup and the live-token re-read on the
//! Control pool (`executiveTokenByHash` / `executiveTokenActive` from
//! `read-tail-sources.json`, renumbered), the active holding-binding check,
//! the native assignment re-read (`PgExecutiveConnections::access_current`),
//! the shared 60/minute budget (`consume_rate`, the same authority as the
//! mounted `POST /api/v1/executive/mcp/rate-limit` route), and the final
//! touch/audit writes delegated to [`PgExecutiveMcpControl`]. The dashboard
//! list and report-access projection run on the Runtime-owned
//! `executive_reports` / `executive_report_shares` tables.
//!
//! Three seams stay composition-owned because their facts live in other
//! owner crates: the Holding pool registry (one pool per `holding_id`, keyed
//! from the Control binding), the principal gate that builds the opaque
//! WorkContext JSON (IAM authority, modules, beta facts), and the metric
//! engine behind `data` / `catalog` / `metric` (`reportData`,
//! `metricCatalogFor`, `queryMetric`). All three ship fail-closed defaults;
//! the lead supplies real ports in composition.
//!
//! Work JSON contract consumed here: `holdingId` (required, selects the
//! Holding pool) and `permissions` (optional string array; when present, an
//! owner report requires `executive.access` + `executive.report.create`,
//! mirroring TS `requireAuthor` inside `reportAccess`).
use crate::adapters::executive_connection_secret::hash_secret;
use crate::adapters::executive_connections_postgres::{
    PgExecutiveConnections, active_executive_engagement, consume_rate,
};
use crate::adapters::executive_mcp::{
    ExecutiveMcpAudit, ExecutiveMcpBackend, ExecutiveMcpFuture, ExecutiveMcpPrincipal,
    PgExecutiveMcpControl,
};
use crate::application::executive_connections::ExecutiveConnectionsStore;
use crate::application::executive_mcp::{
    ExecutiveMcpTools, McpAccessView, McpActor, McpToolFuture,
};
use crate::domain::executive_connections::{TokenRow, token_secret};
use crate::domain::executive_mcp::{Filters, parse_filters_value};
use crate::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;
use std::sync::Arc;

/// `executiveTokenByHash` (bind: secret hash), renumbered.
pub const TOKEN_BY_HASH_SQL: &str = "SELECT id,name,user_id,holding_id,company_id,assignment_id,assignment_version,role,\
     assignment_scope_kind,assignment_scope_node_id,branch_id,department_id,scope_label,\
     created_at,expires_at,revoked_at,last_used_at FROM executive_external_tokens WHERE secret_hash=$1";
/// `executiveTokenActive` (binds: token id, now), renumbered.
pub const TOKEN_ACTIVE_SQL: &str = "SELECT id,name,user_id,holding_id,company_id,assignment_id,assignment_version,role,\
     assignment_scope_kind,assignment_scope_node_id,branch_id,department_id,scope_label,\
     created_at,expires_at,revoked_at,last_used_at FROM executive_external_tokens \
     WHERE id=$1 AND revoked_at IS NULL AND expires_at>$2";
/// `executiveConnectionHoldingBinding` (bind: holding id), renumbered.
pub const HOLDING_BINDING_SQL: &str =
    "SELECT slug FROM holding_bindings WHERE holding_id=$1 AND status='active'";
/// Dashboard list: `executiveReportsSql('r.id', mcpDashboardHead +
/// executiveReportSharesSql('1', reportShareForReportAlias) + mcpDashboardTail)`
/// with PostgreSQL binds. The retained D1 text splices the share probe after
/// `OR` without `EXISTS`; PostgreSQL needs the `EXISTS(...)` form, which is
/// semantically identical. Binds: company, cursor, user, user, now, limit.
pub const DASHBOARD_IDS_SQL: &str = "SELECT r.id FROM executive_reports r WHERE r.company_id=$1 AND r.id>$2 \
     AND (r.owner_id=$3 OR EXISTS(SELECT 1 FROM executive_report_shares s \
     WHERE s.report_id=r.id AND s.company_id=r.company_id AND s.recipient_id=$4 \
     AND s.revoked_at IS NULL AND (s.expires_at IS NULL OR s.expires_at>$5))) \
     ORDER BY r.id LIMIT $6";
/// Report row for the access projection (same shape as `REPORT_ACCESS_SQL`).
pub const REPORT_ROW_SQL: &str = "SELECT id,company_id,owner_id,definition_json,filters_json,version,updated_at \
     FROM executive_reports WHERE id=$1 AND company_id=$2";
/// Share row for the access projection (`reportShareByRecipient`, full row).
pub const SHARE_ROW_SQL: &str = "SELECT id,report_id,company_id,recipient_id,recipient_name,role,mode,widget_ids_json,\
     definition_json,filters_json,publisher_json,expires_at,revoked_at,version \
     FROM executive_report_shares WHERE report_id=$1 AND company_id=$2 AND recipient_id=$3 \
     AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at>$4)";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXECUTIVE_UNAVAILABLE",
        "Executive MCP is temporarily unavailable. Retry later.",
    )
}

fn invalid_token() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "INVALID_TOKEN",
        "This Executive token is invalid, expired or revoked.",
    )
}

fn access_changed_resolve() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "EXECUTIVE_ACCESS_CHANGED",
        "The token's work assignment has changed or is no longer active. Create a new connection with an active role.",
    )
}

fn access_changed_recheck() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "EXECUTIVE_ACCESS_CHANGED",
        "Executive access changed during this request. Retry with current access.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "REPORT_NOT_FOUND",
        "This report is unavailable or has not been shared with you.",
    )
}

fn author_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "EXECUTIVE_AUTHOR_REQUIRED",
        "Executive authoring requires an active Level 1 or Level 2 engagement and a reviewed Executive access grant. Holding owners are also eligible.",
    )
}

/// Holding pool registry keyed by the Control `holding_id`. Composition owns
/// the map (one pool per registered Holding); unknown ids fail closed.
pub trait ExecutiveMcpHoldingPools: Send + Sync {
    fn holding_pool(&self, holding_id: &str) -> Option<DatabasePool>;
}

/// Static registry over a fixed Holding-id to pool map.
#[derive(Clone, Default)]
pub struct StaticMcpHoldingPools {
    pools: BTreeMap<String, DatabasePool>,
}

impl StaticMcpHoldingPools {
    pub fn new(pools: BTreeMap<String, DatabasePool>) -> Self {
        Self { pools }
    }
}

impl ExecutiveMcpHoldingPools for StaticMcpHoldingPools {
    fn holding_pool(&self, holding_id: &str) -> Option<DatabasePool> {
        self.pools.get(holding_id).cloned()
    }
}

/// Composition-owned principal construction: re-reads the active grant, IAM
/// authority, organization scopes, modules and beta facts for the live token
/// on the Holding connection and returns the opaque WorkContext JSON the
/// metric engine consumes. Must include `holdingId` (and `permissions` when
/// the owner-author check should apply). Failures mirror TS
/// `resolveExecutivePrincipal` (`401 INVALID_TOKEN` /
/// `403 EXECUTIVE_ACCESS_CHANGED`).
pub trait ExecutiveMcpPrincipalGate: Send + Sync {
    fn build_work<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        token: &'a TokenRow,
        now: i64,
    ) -> ExecutiveMcpFuture<'a, Value>;
}

/// Fail-closed gate: principal resolution is unavailable until composition
/// supplies the IAM-backed builder.
pub struct FailClosedMcpPrincipalGate;

impl ExecutiveMcpPrincipalGate for FailClosedMcpPrincipalGate {
    fn build_work<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _token: &'a TokenRow,
        _now: i64,
    ) -> ExecutiveMcpFuture<'a, Value> {
        Box::pin(async { Err(unavailable()) })
    }
}

/// Composition-owned metric engine behind the three data-bearing tools:
/// retained `reportData`, `metricCatalogFor` and `queryMetric`.
pub trait ExecutiveMcpMetricEngine: Send + Sync {
    fn data<'a>(
        &'a self,
        actor: &'a McpActor,
        dashboard_id: &'a str,
        filters: Option<&'a Filters>,
    ) -> McpToolFuture<'a, Value>;
    fn catalog<'a>(&'a self, actor: &'a McpActor) -> McpToolFuture<'a, Value>;
    fn metric<'a>(
        &'a self,
        actor: &'a McpActor,
        metric: &'a str,
        filters: &'a Filters,
        breakdown: &'a str,
    ) -> McpToolFuture<'a, Value>;
}

/// Fail-closed engine: data/catalog/metric are unavailable until composition
/// supplies the metric stack.
pub struct FailClosedMcpMetricEngine;

impl ExecutiveMcpMetricEngine for FailClosedMcpMetricEngine {
    fn data<'a>(
        &'a self,
        _actor: &'a McpActor,
        _dashboard_id: &'a str,
        _filters: Option<&'a Filters>,
    ) -> McpToolFuture<'a, Value> {
        Box::pin(async { Err(unavailable()) })
    }

    fn catalog<'a>(&'a self, _actor: &'a McpActor) -> McpToolFuture<'a, Value> {
        Box::pin(async { Err(unavailable()) })
    }

    fn metric<'a>(
        &'a self,
        _actor: &'a McpActor,
        _metric: &'a str,
        _filters: &'a Filters,
        _breakdown: &'a str,
    ) -> McpToolFuture<'a, Value> {
        Box::pin(async { Err(unavailable()) })
    }
}

fn token_row(row: sqlx::postgres::PgRow) -> TokenRow {
    TokenRow {
        id: row.get("id"),
        name: row.get("name"),
        user_id: row.get("user_id"),
        holding_id: row.get("holding_id"),
        company_id: row.get("company_id"),
        assignment_id: row.get("assignment_id"),
        assignment_version: i64::from(row.get::<i32, _>("assignment_version")),
        role: row.get("role"),
        assignment_scope_kind: row.get("assignment_scope_kind"),
        assignment_scope_node_id: row.get("assignment_scope_node_id"),
        branch_id: row.get("branch_id"),
        department_id: row.get("department_id"),
        scope_label: row.get("scope_label"),
        created_at: row.get("created_at"),
        expires_at: row.get("expires_at"),
        revoked_at: row.get("revoked_at"),
        last_used_at: row.get("last_used_at"),
    }
}

fn secret_hash(authorization: Option<&str>) -> Result<String, BusinessError> {
    let secret = authorization
        .and_then(token_secret)
        .ok_or_else(invalid_token)?;
    Ok(hash_secret(secret))
}

fn work_permissions(work: &Value) -> Option<&Vec<Value>> {
    work.get("permissions").and_then(Value::as_array)
}

fn has_work_permission(work: &Value, permission: &str) -> Option<bool> {
    work_permissions(work).map(|items| items.iter().any(|item| item.as_str() == Some(permission)))
}

/// Pg-backed MCP backend. `control` owns tokens/audit/rate rows; `pools`
/// resolves each token's Holding write pool; `gate` builds the WorkContext;
/// `engine` serves dashboard data, the metric catalogue and metric reads.
pub struct PgExecutiveMcpBackend {
    control: DatabasePool,
    pools: Arc<dyn ExecutiveMcpHoldingPools>,
    gate: Arc<dyn ExecutiveMcpPrincipalGate>,
    engine: Arc<dyn ExecutiveMcpMetricEngine>,
    writer: PgExecutiveMcpControl,
}

impl PgExecutiveMcpBackend {
    pub fn new(
        control: DatabasePool,
        pools: Arc<dyn ExecutiveMcpHoldingPools>,
        gate: Arc<dyn ExecutiveMcpPrincipalGate>,
        engine: Arc<dyn ExecutiveMcpMetricEngine>,
    ) -> Self {
        let writer = PgExecutiveMcpControl::new(control.clone());
        Self {
            control,
            pools,
            gate,
            engine,
            writer,
        }
    }

    /// Backend with gate and engine fail-closed. Token lookup, the shared
    /// rate budget, touch/audit, dashboard ids and the access projection are
    /// fully Pg-backed; principal WorkContext building and the three
    /// data-bearing tools report `EXECUTIVE_UNAVAILABLE` until composition
    /// supplies those ports.
    pub fn with_fail_closed_ports(
        control: DatabasePool,
        pools: Arc<dyn ExecutiveMcpHoldingPools>,
    ) -> Self {
        Self::new(
            control,
            pools,
            Arc::new(FailClosedMcpPrincipalGate),
            Arc::new(FailClosedMcpMetricEngine),
        )
    }

    fn holding_for(&self, actor: &McpActor) -> Result<DatabasePool, BusinessError> {
        let holding_id = actor
            .work
            .get("holdingId")
            .and_then(Value::as_str)
            .ok_or_else(unavailable)?;
        self.pools.holding_pool(holding_id).ok_or_else(unavailable)
    }

    async fn resolve_inner(
        &self,
        found: &TokenRow,
        now: i64,
    ) -> Result<ExecutiveMcpPrincipal, BusinessError> {
        let live_row = sqlx::query(TOKEN_ACTIVE_SQL)
            .bind(&found.id)
            .bind(now)
            .fetch_optional(self.control.raw())
            .await
            .map_err(|_| unavailable())?
            .ok_or_else(invalid_token)?;
        let live = token_row(live_row);
        let binding: Option<String> = sqlx::query_scalar(HOLDING_BINDING_SQL)
            .bind(&live.holding_id)
            .fetch_optional(self.control.raw())
            .await
            .map_err(|_| unavailable())?;
        if binding.is_none() {
            return Err(invalid_token());
        }
        let holding = self
            .pools
            .holding_pool(&live.holding_id)
            .ok_or_else(invalid_token)?;
        let connections = PgExecutiveConnections::new(self.control.clone(), holding.clone());
        if !connections.access_current(&live, now).await? {
            return Err(access_changed_resolve());
        }
        let mut connection = holding.raw().acquire().await.map_err(|_| unavailable())?;
        let work = self.gate.build_work(&mut connection, &live, now).await?;
        Ok(ExecutiveMcpPrincipal {
            actor: McpActor {
                user_id: live.user_id.clone(),
                company_id: live.company_id.clone(),
                branch_id: live.branch_id.clone(),
                department_id: live.department_id.clone(),
                work,
            },
            token: live,
        })
    }
}

impl ExecutiveMcpBackend for PgExecutiveMcpBackend {
    fn find_token<'a>(
        &'a self,
        authorization: Option<&'a str>,
        _now: i64,
    ) -> ExecutiveMcpFuture<'a, TokenRow> {
        Box::pin(async move {
            let hash = secret_hash(authorization)?;
            let row = sqlx::query(TOKEN_BY_HASH_SQL)
                .bind(hash)
                .fetch_optional(self.control.raw())
                .await
                .map_err(|_| unavailable())?
                .ok_or_else(invalid_token)?;
            Ok(token_row(row))
        })
    }

    fn resolve_principal<'a>(
        &'a self,
        token: &'a TokenRow,
        now: i64,
    ) -> ExecutiveMcpFuture<'a, ExecutiveMcpPrincipal> {
        Box::pin(async move { self.resolve_inner(token, now).await })
    }

    fn recheck_principal<'a>(
        &'a self,
        principal: &'a ExecutiveMcpPrincipal,
        now: i64,
    ) -> ExecutiveMcpFuture<'a, ()> {
        Box::pin(async move {
            let fresh = self.resolve_inner(&principal.token, now).await?;
            let same_scope = fresh.actor.user_id == principal.actor.user_id
                && fresh.actor.company_id == principal.actor.company_id
                && fresh.actor.branch_id == principal.actor.branch_id
                && fresh.actor.department_id == principal.actor.department_id;
            if !same_scope || fresh.actor.work != principal.actor.work {
                return Err(access_changed_recheck());
            }
            Ok(())
        })
    }

    fn consume_rate_limit<'a>(
        &'a self,
        authorization: Option<&'a str>,
        now: i64,
    ) -> ExecutiveMcpFuture<'a, ()> {
        Box::pin(async move {
            let hash = secret_hash(authorization)?;
            consume_rate(&self.control, &hash, now).await?;
            Ok(())
        })
    }

    fn touch_token<'a>(&'a self, token_id: &'a str, now: i64) -> ExecutiveMcpFuture<'a, ()> {
        Box::pin(async move { self.writer.touch_token(token_id, now).await })
    }

    fn audit<'a>(&'a self, entry: &'a ExecutiveMcpAudit) -> ExecutiveMcpFuture<'a, ()> {
        Box::pin(async move { self.writer.audit(entry).await })
    }
}

impl ExecutiveMcpTools for PgExecutiveMcpBackend {
    fn dashboard_ids<'a>(
        &'a self,
        actor: &'a McpActor,
        cursor: &'a str,
        now: i64,
        limit: i64,
    ) -> McpToolFuture<'a, Vec<String>> {
        Box::pin(async move {
            let holding = self.holding_for(actor)?;
            let rows = sqlx::query_scalar::<_, String>(DASHBOARD_IDS_SQL)
                .bind(&actor.company_id)
                .bind(cursor)
                .bind(&actor.user_id)
                .bind(&actor.user_id)
                .bind(now)
                .bind(limit)
                .fetch_all(holding.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(rows)
        })
    }

    fn access<'a>(
        &'a self,
        actor: &'a McpActor,
        dashboard_id: &'a str,
    ) -> McpToolFuture<'a, McpAccessView> {
        Box::pin(async move {
            let holding = self.holding_for(actor)?;
            let mut connection = holding.raw().acquire().await.map_err(|_| unavailable())?;
            let report = sqlx::query(REPORT_ROW_SQL)
                .bind(dashboard_id)
                .bind(&actor.company_id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| unavailable())?
                .ok_or_else(not_found)?;
            let owner_id: String = report.get("owner_id");
            if owner_id == actor.user_id {
                if has_work_permission(&actor.work, "executive.access").is_some() {
                    let granted = has_work_permission(&actor.work, "executive.access")
                        .unwrap_or(false)
                        && has_work_permission(&actor.work, "executive.report.create")
                            .unwrap_or(false);
                    let eligible = active_executive_engagement(
                        &mut *connection,
                        &actor.company_id,
                        &actor.user_id,
                    )
                    .await
                    .map_err(|error| match error {
                        crate::public::postgres::PgTransactionError::Business(error) => error,
                        crate::public::postgres::PgTransactionError::Persistence(_) => {
                            unavailable()
                        }
                    })?;
                    if !(granted && eligible) {
                        return Err(author_required());
                    }
                }
                return access_view(&report, None, true);
            }
            let share = sqlx::query(SHARE_ROW_SQL)
                .bind(dashboard_id)
                .bind(&actor.company_id)
                .bind(&actor.user_id)
                .bind(now_ms())
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| unavailable())?
                .ok_or_else(not_found)?;
            let active: Option<i32> = sqlx::query_scalar(
                crate::adapters::executive_evidence_read_postgres::SHARE_RECIPIENT_EFFECT_SQL,
            )
            .bind(&actor.company_id)
            .bind(&actor.user_id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
            if active.is_none() {
                return Err(not_found());
            }
            access_view(&report, Some(&share), false)
        })
    }

    fn data<'a>(
        &'a self,
        actor: &'a McpActor,
        dashboard_id: &'a str,
        filters: Option<&'a Filters>,
    ) -> McpToolFuture<'a, Value> {
        Box::pin(async move { self.engine.data(actor, dashboard_id, filters).await })
    }

    fn catalog<'a>(&'a self, actor: &'a McpActor) -> McpToolFuture<'a, Value> {
        Box::pin(async move { self.engine.catalog(actor).await })
    }

    fn metric<'a>(
        &'a self,
        actor: &'a McpActor,
        metric: &'a str,
        filters: &'a Filters,
        breakdown: &'a str,
    ) -> McpToolFuture<'a, Value> {
        Box::pin(async move { self.engine.metric(actor, metric, filters, breakdown).await })
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis().min(i64::MAX as u128) as i64)
}

fn int64(row: &sqlx::postgres::PgRow, name: &str) -> Result<i64, BusinessError> {
    if let Ok(value) = row.try_get::<i64, _>(name) {
        return Ok(value);
    }
    row.try_get::<i32, _>(name)
        .map(i64::from)
        .map_err(|_| unavailable())
}

/// Project report/share rows to `McpAccessView` exactly as TS `reportAccess`
/// exposes them: shared readers see the share's definition/filters snapshot.
fn access_view(
    report: &sqlx::postgres::PgRow,
    share: Option<&sqlx::postgres::PgRow>,
    owner: bool,
) -> Result<McpAccessView, BusinessError> {
    let definition_raw: String = match share {
        Some(row) => row.get("definition_json"),
        None => report.get("definition_json"),
    };
    let filters_raw: String = match share {
        Some(row) => row.get("filters_json"),
        None => report.get("filters_json"),
    };
    let definition: Value = serde_json::from_str(&definition_raw).map_err(|_| unavailable())?;
    let filters_value: Value = serde_json::from_str(&filters_raw).map_err(|_| unavailable())?;
    Ok(McpAccessView {
        title: definition
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        description: definition
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        widgets: definition
            .get("widgets")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new())),
        filters: parse_filters_value(&filters_value).map_err(|_| unavailable())?,
        version: int64(report, "version")?,
        updated_at: int64(report, "updated_at")?,
        share_version: share.map(|row| int64(row, "version")).transpose()?,
        share_mode: share.map(|row| row.get::<String, _>("mode")),
        owner,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::postgres::{DatabaseConfig, PoolLimits, connect_pool_lazy};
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

    #[tokio::test]
    async fn bearer_parsing_fails_closed_without_a_database_hit() {
        let backend = PgExecutiveMcpBackend::with_fail_closed_ports(
            lazy_pool(),
            Arc::new(StaticMcpHoldingPools::default()),
        );
        for bad in [None, Some("Bearer [REDACTED]"), Some("Basic abc")] {
            let error = backend
                .find_token(bad, 1_700_000_000_000)
                .await
                .unwrap_err();
            assert_eq!(error.code, "INVALID_TOKEN", "accepted {bad:?}");
            let error = backend
                .consume_rate_limit(bad, 1_700_000_000_000)
                .await
                .unwrap_err();
            assert_eq!(error.code, "INVALID_TOKEN", "accepted {bad:?}");
        }
    }

    #[tokio::test]
    async fn fail_closed_engine_reports_unavailable() {
        let actor = McpActor {
            user_id: "u1".into(),
            company_id: "c1".into(),
            branch_id: None,
            department_id: None,
            work: serde_json::json!({"holdingId": "h001"}),
        };
        let error = FailClosedMcpMetricEngine.catalog(&actor).await.unwrap_err();
        assert_eq!(error.code, "EXECUTIVE_UNAVAILABLE");
    }

    #[test]
    fn retained_sql_shapes_survive_renumbering() {
        assert!(TOKEN_BY_HASH_SQL.contains("WHERE secret_hash=$1"));
        assert!(TOKEN_ACTIVE_SQL.contains("revoked_at IS NULL AND expires_at>$2"));
        assert!(DASHBOARD_IDS_SQL.contains("ORDER BY r.id LIMIT $6"));
        assert!(SHARE_ROW_SQL.contains("expires_at>$4"));
    }
}
