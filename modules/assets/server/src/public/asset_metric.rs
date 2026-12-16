//! Public surface for the owner-local Assets executive metrics.
//!
//! Composition binds [`PgAssetMetricFacts`] (Holding pool, resolved
//! enforcement mode and Commercial purchased-history map) and
//! [`PgAssetMetricExec`], then drives [`AssetMetricHandler`]:
//! `history_access` for the catalogue gate, `source` for the planned
//! source statement, and `exec_plan` plus `exec_rows` for executive
//! rows. The retained TypeScript adapters stay until composition
//! migrates their consumers; this surface owns the same decisions.
pub use crate::adapters::asset_metric_postgres::{
    MetricRow, PgAssetMetricExec, PgAssetMetricFacts,
};
pub use crate::application::asset_metric::{
    AssetMetricActor, AssetMetricFacts, AssetMetricFuture, AssetMetricHandler, ExecMetricPlan,
    MetricSource, RETIREMENT_RANGE_PADDING_MS,
};
pub use crate::domain::asset_metric::{
    AssetMetricId, EnforcementMode, MetricDefinition, MetricTable, exec_kind, history_granted,
    invalid_request, metric_source_unavailable, metric_unsupported, read_plan_invalid,
    source_kind,
};
