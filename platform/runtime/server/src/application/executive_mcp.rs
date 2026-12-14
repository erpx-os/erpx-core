//! Native Executive MCP tool execution.
//!
//! Mirrors `application/executive/mcp.ts` (`createExecutiveTools`): the five
//! read-only tools run over composition ports (dashboard ids, report access,
//! dashboard data, metric catalogue, metric reads). This layer owns the
//! retained shaping and recheck-after-read rules; it resolves no principal,
//! opens no transaction and executes no SQL. `McpActor.work` is the opaque
//! WorkContext JSON the composition backend built during principal
//! resolution; only the scope ids are read here.
use crate::domain::executive_mcp::{
    Filters, ToolArguments, bounded_executive_result, default_filters, metric_projection,
    parse_cursor_offset,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::future::Future;
use std::pin::Pin;

pub type McpToolFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// The token principal's scope echo plus the composition-owned WorkContext.
#[derive(Clone, Debug)]
pub struct McpActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub work: Value,
}

impl McpActor {
    pub fn scope(&self) -> Value {
        json!({
            "companyId": self.company_id,
            "branchId": self.branch_id,
            "departmentId": self.department_id,
        })
    }
}

/// One report-access read, projected to the fields the tools expose. The
/// composition backend derives it from the same access rules as
/// `reportAccess` (owner/share, definition, filters, versions).
#[derive(Clone, Debug)]
pub struct McpAccessView {
    pub title: String,
    pub description: String,
    pub widgets: Value,
    pub filters: Filters,
    pub version: i64,
    pub updated_at: i64,
    pub share_version: Option<i64>,
    pub share_mode: Option<String>,
    pub owner: bool,
}

/// Composition-owned Executive reads behind the five tools.
pub trait ExecutiveMcpTools: Send + Sync {
    fn dashboard_ids<'a>(
        &'a self,
        actor: &'a McpActor,
        cursor: &'a str,
        now: i64,
        limit: i64,
    ) -> McpToolFuture<'a, Vec<String>>;
    fn access<'a>(
        &'a self,
        actor: &'a McpActor,
        dashboard_id: &'a str,
    ) -> McpToolFuture<'a, McpAccessView>;
    /// Dashboard data in the retained `reportData` shape:
    /// `{metrics, comparisons, updatedAt, version, shareVersion, mode}`.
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

fn report_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "REPORT_CHANGED",
        "The dashboard or its share changed while reading. Retry with current access.",
    )
}

async fn recheck_dashboard(
    tools: &dyn ExecutiveMcpTools,
    actor: &McpActor,
    dashboard_id: &str,
    version: i64,
    share_version: Option<i64>,
) -> Result<(), BusinessError> {
    let fresh = tools.access(actor, dashboard_id).await?;
    if fresh.version != version || fresh.share_version != share_version {
        return Err(report_changed());
    }
    Ok(())
}

fn widget_projection(widget: &Value) -> Value {
    let text = |key: &str| widget.get(key).cloned().unwrap_or(Value::Null);
    json!({
        "id": text("id"),
        "title": text("title"),
        "description": text("description"),
        "metric": text("metric"),
        "kind": text("kind"),
        "breakdown": widget.get("breakdown").cloned().filter(|v| !v.is_null()).unwrap_or_else(|| json!("default")),
        "comparePeriod": widget.get("comparePeriod").cloned().unwrap_or(Value::Null),
    })
}

fn within_share(requested: &Filters, approved: &Filters) -> bool {
    requested.currency == approved.currency
        && requested.from >= approved.from
        && requested.to <= approved.to
}

/// Execute one validated tool call and bound the result to 128 KiB.
/// Dashboard/share version rechecks bracket the reads that expose them.
pub async fn execute_tool(
    tools: &dyn ExecutiveMcpTools,
    actor: &McpActor,
    arguments: &ToolArguments,
    now: i64,
) -> Result<Value, BusinessError> {
    let result = match arguments {
        ToolArguments::ListDashboards { limit, cursor } => {
            let ids = tools
                .dashboard_ids(actor, cursor.as_deref().unwrap_or(""), now, limit + 1)
                .await?;
            let mut dashboards = Vec::new();
            let mut snapshots: Vec<(String, i64, Option<i64>)> = Vec::new();
            for id in ids.iter().take((*limit).max(0) as usize) {
                let view = match tools.access(actor, id).await {
                    Ok(view) => view,
                    // Withdrawn between listing and reading: skip, never leak.
                    Err(error)
                        if matches!(
                            error.kind,
                            FailureKind::Forbidden | FailureKind::NotFound
                        ) =>
                    {
                        continue;
                    }
                    Err(error) => return Err(error),
                };
                dashboards.push(json!({
                    "id": id,
                    "title": view.title,
                    "description": view.description,
                    "version": view.version,
                    "shareVersion": view.share_version.unwrap_or(0),
                    "owner": view.owner,
                    "shared": view.share_version.is_some(),
                    "widgets": view.widgets.as_array().map_or(0, Vec::len),
                    "updatedAt": view.updated_at,
                }));
                snapshots.push((id.clone(), view.version, view.share_version));
            }
            for (id, version, share_version) in &snapshots {
                recheck_dashboard(tools, actor, id, *version, *share_version).await?;
            }
            let truncated = ids.len() as i64 > *limit;
            json!({
                "dashboards": dashboards,
                "scope": actor.scope(),
                "truncated": truncated,
                "nextCursor": if truncated && *limit > 0 {
                    json!(ids[(*limit - 1) as usize])
                } else {
                    Value::Null
                },
            })
        }
        ToolArguments::GetDashboard { dashboard_id } => {
            let view = tools.access(actor, dashboard_id).await?;
            let widgets: Vec<Value> = view
                .widgets
                .as_array()
                .map(|items| items.iter().map(widget_projection).collect())
                .unwrap_or_default();
            let result = json!({
                "id": dashboard_id,
                "title": view.title,
                "description": view.description,
                "filters": view.filters,
                "lockedFilters": view.share_version.is_some(),
                "version": view.version,
                "shareVersion": view.share_version.unwrap_or(0),
                "mode": view.share_mode.as_deref().unwrap_or("owner"),
                "widgets": widgets,
                "updatedAt": view.updated_at,
            });
            recheck_dashboard(tools, actor, dashboard_id, view.version, view.share_version)
                .await?;
            result
        }
        ToolArguments::GetDashboardData {
            dashboard_id,
            filters,
            row_limit,
        } => {
            let view = tools.access(actor, dashboard_id).await?;
            // Shared dates can only narrow the approved interval (TS parity:
            // the data port still receives the caller's original filters).
            let effective: Filters = if view.share_version.is_some() {
                match filters {
                    Some(requested) if within_share(requested, &view.filters) => {
                        requested.clone()
                    }
                    _ => view.filters.clone(),
                }
            } else {
                filters.clone().unwrap_or_else(|| view.filters.clone())
            };
            let data = tools.data(actor, dashboard_id, filters.as_ref()).await?;
            let project = |key: &str| -> Value {
                let empty = json!({});
                let map = data.get(key).unwrap_or(&empty);
                let Some(entries) = map.as_object() else {
                    return json!({});
                };
                let mut projected = serde_json::Map::new();
                for (id, value) in entries {
                    projected.insert(
                        id.clone(),
                        metric_projection(value, (*row_limit).max(0) as usize, 0),
                    );
                }
                Value::Object(projected)
            };
            let result = json!({
                "id": dashboard_id,
                "filters": effective,
                "metrics": project("metrics"),
                "comparisons": project("comparisons"),
                "updatedAt": data.get("updatedAt").cloned().unwrap_or(Value::Null),
                "version": data.get("version").cloned().unwrap_or(Value::Null),
                "shareVersion": data.get("shareVersion").cloned().unwrap_or(Value::Null),
                "mode": data.get("mode").cloned().unwrap_or(Value::Null),
            });
            recheck_dashboard(tools, actor, dashboard_id, view.version, view.share_version)
                .await?;
            result
        }
        ToolArguments::ListMetrics => json!({
            "metrics": tools.catalog(actor).await?,
            "defaultFilters": default_filters(now),
            "scope": actor.scope(),
        }),
        ToolArguments::QueryMetric {
            metric,
            filters,
            breakdown,
            limit,
            cursor,
        } => {
            let offset = parse_cursor_offset(cursor.as_deref())?;
            let data = tools.metric(actor, metric, filters, breakdown).await?;
            json!({
                "filters": filters,
                "breakdown": breakdown,
                "data": metric_projection(&data, (*limit).max(0) as usize, offset),
            })
        }
    };
    bounded_executive_result(result)
}
