//! PostgreSQL execution for the owner-local Assets executive metrics.
//!
//! Statements come only from the registered plans in
//! `public::native_read`; `?` placeholders are renumbered positionally
//! here and the two millisecond range binds gain an explicit `::bigint`
//! cast. The permission probe runs on the bound Holding pool. Purchased
//! history and enforcement mode are Commercial-owner facts supplied by
//! composition in [`PgAssetMetricFacts`]; they are never derived here.
use crate::adapters::native_read::{BoundPlan, ReadScope, bind};
use crate::application::asset_metric::{
    AssetMetricActor, AssetMetricFacts, AssetMetricFuture, ExecMetricPlan, MetricSource,
};
use crate::domain::asset_metric::EnforcementMode;
use crate::public::native_read::{BindField, RD_METRIC_PERMISSION};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::Row;
use std::collections::BTreeMap;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ASSETS_METRIC_UNAVAILABLE",
        "The native Assets metric read is unavailable.",
    )
}

/// One executive metric row: the grouped label and its text count.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MetricRow {
    pub label: String,
    pub value: String,
}

/// Renumber `?` placeholders outside single-quoted literals to
/// sequential `$1..$n`, appending `::bigint` to range binds. The
/// placeholder count must equal the bind count or planning fails.
fn positional(sql: &str, fields: &[BindField]) -> Result<String, BusinessError> {
    let mut out = String::with_capacity(sql.len() + 16);
    let mut chars = sql.chars().peekable();
    let mut index = 0usize;
    let mut in_literal = false;
    while let Some(ch) = chars.next() {
        match ch {
            '\'' if in_literal && chars.peek() == Some(&'\'') => {
                out.push(ch);
                out.push(chars.next().expect("peeked quote"));
            }
            '\'' => {
                in_literal = !in_literal;
                out.push(ch);
            }
            '?' if !in_literal => {
                let field = fields.get(index).ok_or_else(unavailable)?;
                index += 1;
                out.push('$');
                out.push_str(&index.to_string());
                if matches!(field, BindField::FromMs | BindField::ToMs) {
                    out.push_str("::bigint");
                }
            }
            _ => out.push(ch),
        }
    }
    if in_literal || index != fields.len() {
        return Err(unavailable());
    }
    Ok(out)
}

fn read_scope<'a>(
    actor: &'a AssetMetricActor,
    from_ms: Option<i64>,
    to_ms: Option<i64>,
) -> ReadScope<'a> {
    ReadScope {
        company_id: Some(&actor.company_id),
        assignment_id: actor.assignment_id.as_deref(),
        user_id: actor.user_id.as_deref(),
        role: actor.role.as_deref(),
        branch_id: actor.branch_id.as_deref(),
        department_id: actor.department_id.as_deref(),
        from_ms,
        to_ms,
        ..ReadScope::default()
    }
}

fn bounded(sql: String) -> String {
    format!("{sql} LIMIT {}", crate::adapters::plan_execute::MAX_ROWS + 1)
}

async fn fetch_bound(
    pool: &DatabasePool,
    bound: &BoundPlan,
) -> Result<Vec<sqlx::postgres::PgRow>, BusinessError> {
    let plan = crate::public::native_read::plan(bound.kind).ok_or_else(unavailable)?;
    if plan.binds.len() != bound.binds.len() || plan.sql != bound.sql {
        return Err(unavailable());
    }
    let sql = bounded(positional(bound.sql, plan.binds)?);
    // The statement text is a registered plan renumbered by
    // `positional`; no caller text reaches it.
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for value in &bound.binds {
        query = query.bind(value.clone());
    }
    let rows = query
        .fetch_all(pool.raw())
        .await
        .map_err(|_| unavailable())?;
    if rows.len() > crate::adapters::plan_execute::MAX_ROWS {
        return Err(unavailable());
    }
    Ok(rows)
}

/// Composition-bound facts: the Holding pool, the resolved enforcement
/// mode, the Company the purchased history was resolved for, and that
/// history map (capability -> history right) from the Commercial owner.
pub struct PgAssetMetricFacts {
    pub pool: DatabasePool,
    pub mode: EnforcementMode,
    pub company_id: String,
    pub purchased_history: BTreeMap<String, bool>,
}

impl AssetMetricFacts for PgAssetMetricFacts {
    fn enforcement_mode<'a>(&'a self) -> AssetMetricFuture<'a, EnforcementMode> {
        Box::pin(async move { Ok(self.mode) })
    }

    fn metric_permission<'a>(
        &'a self,
        actor: &'a AssetMetricActor,
    ) -> AssetMetricFuture<'a, bool> {
        Box::pin(async move {
            let bound = bind(RD_METRIC_PERMISSION, &read_scope(actor, None, None))?;
            let rows = fetch_bound(&self.pool, &bound).await?;
            let row = rows.into_iter().next().ok_or_else(unavailable)?;
            Ok(row.try_get::<bool, _>("allowed").unwrap_or(false))
        })
    }

    fn purchased_history<'a>(
        &'a self,
        actor: &'a AssetMetricActor,
    ) -> AssetMetricFuture<'a, BTreeMap<String, bool>> {
        Box::pin(async move {
            Ok(if actor.company_id == self.company_id {
                self.purchased_history.clone()
            } else {
                BTreeMap::new()
            })
        })
    }
}

/// PostgreSQL executor for gated metric sources and executive rows.
/// Planning never executes; only `exec_rows` touches the pool.
pub struct PgAssetMetricExec {
    pub pool: DatabasePool,
}

impl PgAssetMetricExec {
    /// Bind the registered source statement for a gated source. The
    /// enforced variants bind the assignment trio; open variants bind
    /// nothing, mirroring the retained planned `args` exactly.
    pub fn planned_source(
        actor: &AssetMetricActor,
        source: &MetricSource,
    ) -> Result<BoundPlan, BusinessError> {
        bind(source.kind, &read_scope(actor, None, None))
    }

    /// Bind the registered executive statement for a gated plan.
    pub fn planned_exec(
        actor: &AssetMetricActor,
        plan: &ExecMetricPlan,
    ) -> Result<BoundPlan, BusinessError> {
        bind(
            plan.kind,
            &read_scope(actor, plan.from_ms, plan.to_ms_exclusive),
        )
    }

    pub async fn source_rows(
        &self,
        actor: &AssetMetricActor,
        source: &MetricSource,
    ) -> Result<Vec<serde_json::Value>, BusinessError> {
        let bound = Self::planned_source(actor, source)?;
        let rows = fetch_bound(&self.pool, &bound).await?;
        rows.iter()
            .map(crate::adapters::plan_execute::row_to_json)
            .collect()
    }

    /// Execute the gated executive statement and map label/value rows.
    pub async fn exec_rows(
        &self,
        actor: &AssetMetricActor,
        plan: &ExecMetricPlan,
    ) -> Result<Vec<MetricRow>, BusinessError> {
        let bound = Self::planned_exec(actor, plan)?;
        let rows = fetch_bound(&self.pool, &bound).await?;
        Ok(rows
            .iter()
            .map(|row| MetricRow {
                label: row
                    .try_get::<Option<String>, _>("label")
                    .unwrap_or(None)
                    .unwrap_or_default(),
                value: row
                    .try_get::<Option<String>, _>("value")
                    .unwrap_or(None)
                    .unwrap_or_default(),
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::asset_metric::AssetMetricId;
    use crate::public::native_read::{
        RD_EXEC_METRIC_RETIREMENTS_ENFORCED_BRANCH, RD_METRIC_PERMISSION,
        RD_METRIC_SOURCE_ENFORCED_ASSETS, RD_METRIC_SOURCE_OPEN_ASSETS,
    };

    fn actor() -> AssetMetricActor {
        AssetMetricActor {
            company_id: "company-1".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            assignment_id: Some("assignment-1".into()),
            user_id: Some("user-1".into()),
            role: Some("owner".into()),
            ..AssetMetricActor::default()
        }
    }

    #[test]
    fn positional_renumbers_outside_literals_and_casts_range_binds() {
        let fields = [
            BindField::CompanyId,
            BindField::FromMs,
            BindField::TargetId,
        ];
        assert_eq!(
            positional("SELECT '?', a=? AND b=? AND c=?", &fields).unwrap(),
            "SELECT '?', a=$1 AND b=$2::bigint AND c=$3"
        );
        assert!(positional("SELECT ?", &fields).is_err());
        assert!(positional("SELECT ?,?,?,?", &fields).is_err());
        assert!(positional("SELECT 'open", &[]).is_err());
    }

    #[test]
    fn bounded_appends_limit_one_past_max_rows() {
        assert_eq!(
            bounded("SELECT * FROM operational_assets WHERE company_id=$1".into()),
            format!(
                "SELECT * FROM operational_assets WHERE company_id=$1 LIMIT {}",
                crate::adapters::plan_execute::MAX_ROWS + 1
            )
        );
    }

    #[test]
    fn planned_source_binds_enforced_trio_and_open_company() {
        let definition = AssetMetricId::ActiveAssets.definition();
        let enforced_source = MetricSource {
            metric: AssetMetricId::ActiveAssets,
            definition,
            kind: RD_METRIC_SOURCE_ENFORCED_ASSETS,
            enforced: true,
        };
        let bound = PgAssetMetricExec::planned_source(&actor(), &enforced_source).unwrap();
        assert_eq!(bound.kind, RD_METRIC_SOURCE_ENFORCED_ASSETS);
        assert_eq!(
            bound.binds,
            vec![
                Some("assignment-1".to_owned()),
                Some("user-1".to_owned()),
                Some("owner".to_owned()),
            ]
        );
        let open_source = MetricSource {
            enforced: false,
            kind: RD_METRIC_SOURCE_OPEN_ASSETS,
            ..enforced_source
        };
        let bound = PgAssetMetricExec::planned_source(&actor(), &open_source).unwrap();
        assert_eq!(bound.binds, vec![Some("company-1".to_owned())]);
    }

    #[test]
    fn planned_exec_binds_retirements_range_and_positional_casts() {
        let source = MetricSource {
            metric: AssetMetricId::AssetRetirements,
            definition: AssetMetricId::AssetRetirements.definition(),
            kind: crate::public::native_read::RD_METRIC_SOURCE_ENFORCED_ASSETS,
            enforced: true,
        };
        let plan = ExecMetricPlan {
            source,
            kind: RD_EXEC_METRIC_RETIREMENTS_ENFORCED_BRANCH,
            from_ms: Some(1_704_067_200_000),
            to_ms_exclusive: Some(1_735_689_600_000),
        };
        let bound = PgAssetMetricExec::planned_exec(&actor(), &plan).unwrap();
        assert_eq!(bound.binds.len(), 10);
        assert_eq!(bound.binds[8], Some("1704067200000".to_owned()));
        assert_eq!(bound.binds[9], Some("1735689600000".to_owned()));
        let registered = crate::public::native_read::plan(bound.kind).unwrap();
        let sql = positional(bound.sql, registered.binds).unwrap();
        assert!(sql.contains("$9::bigint"), "{sql}");
        assert!(sql.contains("$10::bigint"), "{sql}");
        assert!(!sql.contains('?'), "{sql}");
        // The permission probe plan renumbers every bind in order.
        let probe = crate::public::native_read::plan(RD_METRIC_PERMISSION).unwrap();
        let sql = positional(probe.sql, probe.binds).unwrap();
        assert!(sql.contains("$6"), "{sql}");
        assert!(!sql.contains('?'), "{sql}");
    }

    #[test]
    fn planned_source_rejects_forged_kinds_before_execution() {
        let source = MetricSource {
            metric: AssetMetricId::ActiveAssets,
            definition: AssetMetricId::ActiveAssets.definition(),
            kind: "bogus.metric-source",
            enforced: true,
        };
        assert_eq!(
            PgAssetMetricExec::planned_source(&actor(), &source)
                .unwrap_err()
                .code,
            "ASSETS_READ_PLAN_INVALID"
        );
    }
}

