use std::{collections::BTreeMap, sync::Arc};

use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::Row;

use crate::adapters::native_lane_37::application::SeatHistoryRead;
use crate::adapters::native_lane_37::domain::{
    CurrentSnapshotFact, MeterRowFact, SQL_PROJECTION_CURRENT_PG, SQL_PROJECTION_METERS_PG,
    SQL_PROJECTION_SNAPSHOTS_PG, SQL_SEAT_SUMMARY_ROWS_PG, SQL_SEAT_SUMMARY_SNAPSHOT_PG,
    SeatSnapshotFact, SeatSummaryRowFact, SnapshotHeaderFact, derive_holding_seat_intervals,
};
use crate::adapters::native_lane_37::postgres::PgSeatHistoryRead;

use super::{
    ActiveSeatSnapshot, AiUsageFact, HoldingUsageData, HoldingUsageRead, MonthlySeatSummary,
    PlatformProjectionData, PlatformUsageRead, StorageRowFact, UsageBinding, UsageNodeFact,
    UsageReportFuture, month_bounds, summarize_seats, system_now_ms, unavailable,
};

/// Holding-filtered projection statements: the lane 37 month statements with
/// one additional exact Holding bind, keeping column order byte-identical.
pub const SQL_SNAPSHOTS_BY_HOLDING_PG: &str = concat!(
    "SELECT holding_id,ai_coverage,storage_coverage,seat_coverage,seat_source_count,unreconciled_originals,\n",
    "      active_seat_count,active_seat_observed_at\n",
    "      FROM billing_usage_snapshots WHERE month=$1 AND holding_id=$2"
);
pub const SQL_METERS_BY_HOLDING_PG: &str = concat!(
    "SELECT holding_id,month,source_key,company_id,company_name,branch_id,branch_name,\n",
    "      meter_kind,funding_source,pricing_status,quantity,input_tokens,output_tokens,\n",
    "      average_daily_bytes,active_at_period_end,request_status,gateway_status,provider,model,\n",
    "      units_json::text units_json,cost_status,verified_cost_satang,cost_evidence_key,\n",
    "      cost_reconciled_at,active_from,active_until,byte_milliseconds::text byte_milliseconds\n",
    "      FROM billing_usage_meters WHERE month=$1 AND holding_id=$2"
);
pub const SQL_CURRENT_BY_HOLDING_PG: &str = concat!(
    "SELECT holding_id,active_seat_count,active_seat_observed_at\n",
    "      FROM billing_usage_snapshots WHERE month=$1 AND holding_id=$2"
);

// -- Control-DB projection reader ---------------------------------------------

fn text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get::<String, _>(column).map_err(|_| unavailable())
}
fn optional_text(
    row: &sqlx::postgres::PgRow,
    column: &str,
) -> Result<Option<String>, BusinessError> {
    row.try_get::<Option<String>, _>(column)
        .map_err(|_| unavailable())
}
fn integer(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, BusinessError> {
    // Control snapshot counters are INT4 while meter quantities are INT8;
    // sqlx refuses an i64 decode of an INT4 column, so widen INT4 on miss.
    match row.try_get::<i64, _>(column) {
        Ok(value) => Ok(value),
        Err(_) => row
            .try_get::<i32, _>(column)
            .map(i64::from)
            .map_err(|_| unavailable()),
    }
}
fn optional_integer(
    row: &sqlx::postgres::PgRow,
    column: &str,
) -> Result<Option<i64>, BusinessError> {
    match row.try_get::<Option<i64>, _>(column) {
        Ok(value) => Ok(value),
        Err(_) => row
            .try_get::<Option<i32>, _>(column)
            .map(|value| value.map(i64::from))
            .map_err(|_| unavailable()),
    }
}

fn snapshot(row: &sqlx::postgres::PgRow) -> Result<SnapshotHeaderFact, BusinessError> {
    Ok(SnapshotHeaderFact {
        holding_id: text(row, "holding_id")?,
        ai_coverage: text(row, "ai_coverage")?,
        storage_coverage: text(row, "storage_coverage")?,
        seat_coverage: text(row, "seat_coverage")?,
        seat_source_count: integer(row, "seat_source_count")?,
        unreconciled_originals: integer(row, "unreconciled_originals")?,
        active_seat_count: optional_integer(row, "active_seat_count")?,
        active_seat_observed_at: optional_integer(row, "active_seat_observed_at")?,
    })
}

fn meter(row: &sqlx::postgres::PgRow) -> Result<MeterRowFact, BusinessError> {
    Ok(MeterRowFact {
        holding_id: text(row, "holding_id")?,
        month: text(row, "month")?,
        source_key: text(row, "source_key")?,
        company_id: text(row, "company_id")?,
        company_name: text(row, "company_name")?,
        branch_id: optional_text(row, "branch_id")?,
        branch_name: optional_text(row, "branch_name")?,
        meter_kind: text(row, "meter_kind")?,
        funding_source: text(row, "funding_source")?,
        pricing_status: text(row, "pricing_status")?,
        quantity: integer(row, "quantity")?,
        input_tokens: integer(row, "input_tokens")?,
        output_tokens: integer(row, "output_tokens")?,
        average_daily_bytes: integer(row, "average_daily_bytes")?,
        active_at_period_end: row
            .try_get::<bool, _>("active_at_period_end")
            .map_err(|_| unavailable())?,
        request_status: optional_text(row, "request_status")?,
        gateway_status: optional_text(row, "gateway_status")?,
        provider: optional_text(row, "provider")?,
        model: optional_text(row, "model")?,
        units_json: optional_text(row, "units_json")?,
        cost_status: text(row, "cost_status")?,
        verified_cost_satang: optional_integer(row, "verified_cost_satang")?,
        cost_evidence_key: optional_text(row, "cost_evidence_key")?,
        cost_reconciled_at: optional_integer(row, "cost_reconciled_at")?,
        active_from: optional_integer(row, "active_from")?,
        active_until: optional_integer(row, "active_until")?,
        byte_milliseconds: optional_text(row, "byte_milliseconds")?,
    })
}

/// Owner Postgres platform reader over the injected control pool: the
/// month snapshots/meters, the current-month headers, and one seat-summary
/// pair per snapshot Holding (the TS `seatSummary(holdingId, month)` read).
pub struct PgPlatformUsageRead {
    pool: DatabasePool,
}

impl PgPlatformUsageRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl PlatformUsageRead for PgPlatformUsageRead {
    fn projection<'a>(
        &'a self,
        month: &'a str,
        current_month: &'a str,
        holding_id: Option<&'a str>,
    ) -> UsageReportFuture<'a, PlatformProjectionData> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let month = month.to_owned();
        let current_month = current_month.to_owned();
        let holding_id = holding_id.map(str::to_owned);
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let month = month.clone();
                let current_month = current_month.clone();
                let holding_id = holding_id.clone();
                Box::pin(async move {
                    let by_holding = holding_id.is_some();
                    let snapshots_sql = if by_holding {
                        SQL_SNAPSHOTS_BY_HOLDING_PG
                    } else {
                        SQL_PROJECTION_SNAPSHOTS_PG
                    };
                    let meters_sql = if by_holding {
                        SQL_METERS_BY_HOLDING_PG
                    } else {
                        SQL_PROJECTION_METERS_PG
                    };
                    let current_sql = if by_holding {
                        SQL_CURRENT_BY_HOLDING_PG
                    } else {
                        SQL_PROJECTION_CURRENT_PG
                    };
                    let mut snapshots_query = sqlx::query(snapshots_sql).bind(&month);
                    let mut meters_query = sqlx::query(meters_sql).bind(&month);
                    let mut current_query = sqlx::query(current_sql).bind(&current_month);
                    if let Some(holding) = holding_id.as_deref() {
                        snapshots_query = snapshots_query.bind(holding);
                        meters_query = meters_query.bind(holding);
                        current_query = current_query.bind(holding);
                    }
                    let snapshots = snapshots_query
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?
                        .iter()
                        .map(snapshot)
                        .collect::<Result<Vec<_>, BusinessError>>()?;
                    let meters = meters_query
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?
                        .iter()
                        .map(meter)
                        .collect::<Result<Vec<_>, BusinessError>>()?;
                    let current_snapshots = current_query
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?
                        .into_iter()
                        .map(|row| {
                            Ok(CurrentSnapshotFact {
                                holding_id: text(&row, "holding_id")?,
                                active_seat_count: optional_integer(&row, "active_seat_count")?,
                                active_seat_observed_at: optional_integer(
                                    &row,
                                    "active_seat_observed_at",
                                )?,
                            })
                        })
                        .collect::<Result<Vec<_>, BusinessError>>()?;
                    let mut seat_summaries = BTreeMap::new();
                    for header in &snapshots {
                        // The TS application only asks for the summary when a
                        // header exists; an unmeasured header never reads rows.
                        if header.seat_coverage != "measured" {
                            seat_summaries.insert(
                                header.holding_id.clone(),
                                MonthlySeatSummary::unavailable(),
                            );
                            continue;
                        }
                        let snapshot_row = sqlx::query(SQL_SEAT_SUMMARY_SNAPSHOT_PG)
                            .bind(&header.holding_id)
                            .bind(&month)
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        let summary = match snapshot_row {
                            Some(row) => {
                                let seat_snapshot = SeatSnapshotFact {
                                    snapshot_id: text(&row, "snapshot_id")?,
                                    seat_coverage: text(&row, "seat_coverage")?,
                                    seat_source_count: integer(&row, "seat_source_count")?,
                                };
                                let rows = sqlx::query(SQL_SEAT_SUMMARY_ROWS_PG)
                                    .bind(&header.holding_id)
                                    .bind(&month)
                                    .fetch_all(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable())?
                                    .iter()
                                    .map(|row| {
                                        Ok(SeatSummaryRowFact {
                                            intervals_json: text(row, "intervals_json")?,
                                            snapshot_id: text(row, "snapshot_id")?,
                                        })
                                    })
                                    .collect::<Result<Vec<_>, BusinessError>>()?;
                                summarize_seats(&month, &seat_snapshot, &rows)
                            }
                            None => MonthlySeatSummary::unavailable(),
                        };
                        seat_summaries.insert(header.holding_id.clone(), summary);
                    }
                    Ok(PlatformProjectionData {
                        snapshots,
                        meters,
                        current_snapshots,
                        seat_summaries,
                    })
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }
}

// -- Holding Postgres reader (the readHoldingUsage repository) --------------
//
// Statement texts are byte-identical to the retained owner statements; only
// `?` becomes `$n` for sqlx, in textual bind order:
// - nodes: organization `org_read_system_commercial_usage_nodes` (unbound);
// - AI: agent `ag_rd_commercial_ai_usage`, binds
//   `[start, end, holdingId, branchId, branchId]`;
// - storage trio: files lane-21 `*_PG_SQL` texts (stored binds
//   `[end, start, branchId, branchId]`, unreconciled `[end, branchId,
//   branchId]`, reconciliation unbound; a missing reconciliation row reads
//   `ready=false`, exactly as the files PG reader projects it);
// - cutoff: people-payroll `people_payroll_rd_commercial_seat_cutoff_dependency`,
//   binds `[end, start, start]` over the unclamped month bounds;
// - active seats: identity `pc_commercial_seat_candidates` binds
//   `[asOf, asOf]` on the holding pool and `pc_commercial_seat_accounts_json`
//   binds one JSON id list (500 per TS chunk) on the control pool.

pub const SQL_USAGE_NODES_PG: &str = "SELECT id,kind,display_name,company_id FROM organization_nodes WHERE kind IN ('company','branch')";
pub const SQL_AI_USAGE_PG: &str = "SELECT COALESCE(g.id,a.id) id,COALESCE(g.company_id,a.company_id) company_id,\n        CASE WHEN g.id IS NOT NULL THEN g.branch_id ELSE a.branch_id END branch_id,COALESCE(g.model,a.model) model,\n        COALESCE(g.feature,a.feature) feature,a.status,\n        COALESCE(g.input_tokens,a.input_tokens,0) input_tokens,\n        COALESCE(g.output_tokens,a.output_tokens,0) output_tokens,\n        CASE WHEN g.id IS NULL THEN COALESCE(a.funding_source,'unknown')\n             WHEN a.id IS NULL THEN g.funding_source\n             WHEN a.branch_id IS DISTINCT FROM g.branch_id\n               OR a.model IS DISTINCT FROM g.model\n               OR a.feature IS DISTINCT FROM g.feature THEN 'unknown'\n             WHEN a.funding_source=g.funding_source THEN g.funding_source\n             ELSE 'unknown' END funding_source,\n        COALESCE(g.created_at,a.created_at) created_at,\n        g.status gateway_status,g.provider,g.model gateway_model,g.units_json::text units_json,\n        e.provider_statement_id,e.thb_satang verified_cost_satang,e.verified_at,e.reconciled_at\n      FROM ai_gateway_requests g\n      FULL OUTER JOIN ai_provider_usage a ON a.id=g.usage_id AND a.company_id=g.company_id\n      LEFT JOIN ai_provider_cost_evidence e ON e.request_id=g.id\n      WHERE COALESCE(g.created_at,a.created_at)>=$1 AND COALESCE(g.created_at,a.created_at)<$2\n        AND (g.holding_id IS NULL OR g.holding_id=$3)\n        AND ($4::text IS NULL OR (CASE WHEN g.id IS NOT NULL THEN g.branch_id ELSE a.branch_id END)=$5)\n      ORDER BY COALESCE(g.created_at,a.created_at) DESC,COALESCE(g.id,a.id) DESC";
pub const SQL_STORED_ORIGINALS_PG: &str = "SELECT l.id,l.company_id,s.branch_id,l.bytes,l.created_at,l.destroyed_at\n      FROM attachment_storage_ledger l\n      JOIN attachments a ON a.id=l.attachment_id\n      LEFT JOIN upload_intents u ON u.id=a.upload_id\n      LEFT JOIN attachment_sets s ON s.id=u.attachment_set_id AND s.company_id=l.company_id\n      WHERE l.variant='original' AND l.state IN ('stored','destroyed')\n        AND l.created_at<$1 AND (l.destroyed_at IS NULL OR l.destroyed_at>$2)\n        AND ($3::text IS NULL OR s.branch_id=$4)\n      ORDER BY l.created_at DESC,l.id DESC";
pub const SQL_UNRECONCILED_ORIGINALS_PG: &str = "SELECT COUNT(*)::int AS count FROM attachments a\n      LEFT JOIN upload_intents u ON u.id=a.upload_id\n      LEFT JOIN attachment_sets s ON s.id=u.attachment_set_id AND s.company_id=a.company_id\n      WHERE a.source_state<>'destroyed' AND a.created_at<$1\n        AND NOT EXISTS(SELECT 1 FROM attachment_storage_ledger l WHERE l.attachment_id=a.id AND l.variant='original')\n        AND ($2::text IS NULL OR s.branch_id=$3)";
pub const SQL_RECONCILIATION_PG: &str =
    "SELECT ready FROM attachment_reconciliation_runs ORDER BY created_at DESC LIMIT 1";
pub const SQL_SEAT_CUTOFF_DEPENDENCY_PG: &str = "SELECT EXISTS(SELECT 1 FROM people_access_cutoffs\n      WHERE effective_at<$1 AND (restored_at IS NULL OR restored_at>$2)\n        AND (cancelled_at IS NULL OR cancelled_at>$3)) dependency";
pub const SQL_SEAT_CANDIDATES_PG: &str = "SELECT DISTINCT a.user_id FROM assignments a JOIN iam_roles r ON r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active' JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE a.scope_kind IN ('holding','branch','department') AND a.user_id !~* '^(system:|service:|platform:|bot:)' AND jsonb_array_length(v.permissions_json)>0 AND iam_assignment_active(a.id,$1) AND iam_principal_active(a.user_id,a.company_id,$2)";
pub const SQL_SEAT_ACCOUNTS_JSON_PG: &str = "SELECT u.id user_id,p.status,\n      EXISTS(SELECT 1 FROM platform_assignments x WHERE x.user_id=u.id) platform_identity\n      FROM \"user\" u LEFT JOIN principals p ON p.user_id=u.id\n      WHERE u.id IN (SELECT jsonb_array_elements_text($1::jsonb))";

fn pg_unit_error(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// One control-DB seat account fact (`SeatControlAccount` in TS).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SeatAccountFact {
    pub status: Option<String>,
    pub platform_identity: bool,
}

/// Mirror `createSeatMeterApplication.readActiveHoldingSeatCount`: no
/// candidates measure zero without an account read; any returned row with
/// a null status blocks the snapshot; otherwise count active
/// non-platform identities across the 500-id account pages. Candidate ids
/// with no account row contribute nothing, exactly as the TS loop does.
pub fn summarize_active_seats(
    as_of: i64,
    candidate_count: usize,
    pages: &[Vec<SeatAccountFact>],
) -> ActiveSeatSnapshot {
    if candidate_count == 0 {
        return ActiveSeatSnapshot::measured(0, as_of);
    }
    let mut count: i64 = 0;
    for page in pages {
        for row in page {
            if row.status.is_none() {
                return ActiveSeatSnapshot::unavailable();
            }
            if row.status.as_deref() == Some("active") && !row.platform_identity {
                count += 1;
            }
        }
    }
    ActiveSeatSnapshot::measured(count, as_of)
}

/// Owner Postgres holding reader: the retained `readHoldingUsage`
/// repository over the injected holding and control pools. Facts run on
/// the holding pool in the TS `Promise.all` set (nodes, AI, stored
/// originals, unreconciled count, reconciliation); the monthly seat
/// summary and account pages run on the control pool; active candidates
/// run on the holding pool. The seat-history permission projection rides
/// the injected `SeatHistoryRead` port (the pool-backed lane-37 reader by
/// default), behind the people-payroll cutoff read. Reads are sequential
/// where TS is concurrent; a failure anywhere fails the whole report,
/// exactly as the TS `Promise.all` rejects.
pub struct PgHoldingUsageRead {
    holding_pool: DatabasePool,
    control_pool: DatabasePool,
    seat_history: Arc<dyn SeatHistoryRead>,
}

impl PgHoldingUsageRead {
    pub fn new(holding_pool: DatabasePool, control_pool: DatabasePool) -> Self {
        let seat_history: Arc<dyn SeatHistoryRead> =
            Arc::new(PgSeatHistoryRead::new(holding_pool.clone()));
        Self {
            holding_pool,
            control_pool,
            seat_history,
        }
    }

    pub fn with_seat_history(
        holding_pool: DatabasePool,
        control_pool: DatabasePool,
        seat_history: Arc<dyn SeatHistoryRead>,
    ) -> Self {
        Self {
            holding_pool,
            control_pool,
            seat_history,
        }
    }
}

impl HoldingUsageRead for PgHoldingUsageRead {
    fn usage<'a>(
        &'a self,
        binding: &'a UsageBinding,
        month: &'a str,
        start: i64,
        end: i64,
        branch_id: Option<&'a str>,
    ) -> UsageReportFuture<'a, HoldingUsageData> {
        let holding_pool = self.holding_pool.clone();
        let control_pool = self.control_pool.clone();
        let seat_history = self.seat_history.clone();
        let binding = binding.clone();
        let month = month.to_owned();
        let branch_id = branch_id.map(str::to_owned);
        Box::pin(async move {
            let now_ms = system_now_ms();
            // Live facts on the holding pool (repository `facts`).
            let facts = {
                let unit = PgUnitOfWork::new(holding_pool.clone());
                let holding_id = binding.id.clone();
                let branch = branch_id.clone();
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let holding_id = holding_id.clone();
                    let branch = branch.clone();
                    Box::pin(async move {
                        let nodes = sqlx::query(SQL_USAGE_NODES_PG)
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?
                            .iter()
                            .map(|row| {
                                Ok(UsageNodeFact {
                                    id: text(row, "id")?,
                                    display_name: text(row, "display_name")?,
                                })
                            })
                            .collect::<Result<Vec<_>, BusinessError>>()?;
                        let ai = sqlx::query(SQL_AI_USAGE_PG)
                            .bind(start)
                            .bind(end)
                            .bind(&holding_id)
                            .bind(branch.as_deref())
                            .bind(branch.as_deref())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?
                            .iter()
                            .map(|row| {
                                Ok(AiUsageFact {
                                    id: text(row, "id")?,
                                    company_id: text(row, "company_id")?,
                                    branch_id: optional_text(row, "branch_id")?,
                                    model: text(row, "model")?,
                                    feature: text(row, "feature")?,
                                    status: optional_text(row, "status")?,
                                    input_tokens: integer(row, "input_tokens")?,
                                    output_tokens: integer(row, "output_tokens")?,
                                    funding_source: text(row, "funding_source")?,
                                    created_at: integer(row, "created_at")?,
                                    gateway_status: optional_text(row, "gateway_status")?,
                                    provider: optional_text(row, "provider")?,
                                    gateway_model: optional_text(row, "gateway_model")?,
                                    units_json: optional_text(row, "units_json")?,
                                    provider_statement_id: optional_text(
                                        row,
                                        "provider_statement_id",
                                    )?,
                                    verified_cost_satang: optional_integer(
                                        row,
                                        "verified_cost_satang",
                                    )?,
                                    verified_at: optional_integer(row, "verified_at")?,
                                    reconciled_at: optional_integer(row, "reconciled_at")?,
                                })
                            })
                            .collect::<Result<Vec<_>, BusinessError>>()?;
                        let storage = sqlx::query(SQL_STORED_ORIGINALS_PG)
                            .bind(end)
                            .bind(start)
                            .bind(branch.as_deref())
                            .bind(branch.as_deref())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?
                            .iter()
                            .map(|row| {
                                Ok(StorageRowFact {
                                    id: text(row, "id")?,
                                    company_id: text(row, "company_id")?,
                                    branch_id: optional_text(row, "branch_id")?,
                                    bytes: integer(row, "bytes")?,
                                    created_at: integer(row, "created_at")?,
                                    destroyed_at: optional_integer(row, "destroyed_at")?,
                                })
                            })
                            .collect::<Result<Vec<_>, BusinessError>>()?;
                        let unreconciled_count = sqlx::query(SQL_UNRECONCILED_ORIGINALS_PG)
                            .bind(end)
                            .bind(branch.as_deref())
                            .bind(branch.as_deref())
                            .fetch_one(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?
                            .try_get::<i32, _>("count")
                            .map_err(|_| unavailable())?
                            as i64;
                        let reconciliation_ready = sqlx::query(SQL_RECONCILIATION_PG)
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?
                            .map(|row| row.try_get::<bool, _>("ready"))
                            .transpose()
                            .map_err(|_| unavailable())?
                            .unwrap_or(false);
                        Ok((nodes, ai, storage, unreconciled_count, reconciliation_ready))
                    })
                })
                .await
                .map_err(pg_unit_error)?
            };
            let (nodes, ai, storage, unreconciled_count, reconciliation_ready) = facts;
            if branch_id.is_some() {
                // The TS repository skips every seat read for a branch scope.
                return Ok(HoldingUsageData {
                    nodes,
                    ai,
                    storage,
                    unreconciled_count: Some(unreconciled_count),
                    reconciliation_ready: Some(reconciliation_ready),
                    monthly_seats: MonthlySeatSummary::unavailable(),
                    active_seats: ActiveSeatSnapshot::unavailable(),
                });
            }
            // Monthly seat summary on the control pool.
            let monthly_seats = {
                let unit = PgUnitOfWork::new(control_pool.clone());
                let holding_id = binding.id.clone();
                let month = month.clone();
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let holding_id = holding_id.clone();
                    let month = month.clone();
                    Box::pin(async move {
                        let snapshot_row = sqlx::query(SQL_SEAT_SUMMARY_SNAPSHOT_PG)
                            .bind(&holding_id)
                            .bind(&month)
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        let Some(row) = snapshot_row else {
                            return Ok(MonthlySeatSummary::unavailable());
                        };
                        let snapshot = SeatSnapshotFact {
                            snapshot_id: text(&row, "snapshot_id")?,
                            seat_coverage: text(&row, "seat_coverage")?,
                            seat_source_count: integer(&row, "seat_source_count")?,
                        };
                        if snapshot.seat_coverage != "measured" {
                            return Ok(MonthlySeatSummary::unavailable());
                        }
                        let rows = sqlx::query(SQL_SEAT_SUMMARY_ROWS_PG)
                            .bind(&holding_id)
                            .bind(&month)
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?
                            .iter()
                            .map(|row| {
                                Ok(SeatSummaryRowFact {
                                    intervals_json: text(row, "intervals_json")?,
                                    snapshot_id: text(row, "snapshot_id")?,
                                })
                            })
                            .collect::<Result<Vec<_>, BusinessError>>()?;
                        Ok(summarize_seats(&month, &snapshot, &rows))
                    })
                })
                .await
                .map_err(pg_unit_error)?
            };
            // Active seat snapshot: candidates on the holding pool,
            // account pages (500 ids each) on the control pool.
            let active_seats = {
                let candidates = {
                    let unit = PgUnitOfWork::new(holding_pool.clone());
                    unit.run::<_, BusinessError, _>(
                        TransactionOptions::default(),
                        move |connection| {
                            Box::pin(async move {
                                let candidates = sqlx::query(SQL_SEAT_CANDIDATES_PG)
                                    .bind(now_ms)
                                    .bind(now_ms)
                                    .fetch_all(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable())?
                                    .iter()
                                    .map(|row| text(row, "user_id"))
                                    .collect::<Result<Vec<_>, BusinessError>>()?;
                                Ok(candidates)
                            })
                        },
                    )
                    .await
                    .map_err(pg_unit_error)?
                };
                if candidates.is_empty() {
                    ActiveSeatSnapshot::measured(0, now_ms)
                } else {
                    let candidate_count = candidates.len();
                    let chunks: Vec<Vec<String>> =
                        candidates.chunks(500).map(|chunk| chunk.to_vec()).collect();
                    let pages = {
                        let unit = PgUnitOfWork::new(control_pool.clone());
                        unit.run::<_, BusinessError, _>(
                            TransactionOptions::default(),
                            move |connection| {
                                let chunks = chunks.clone();
                                Box::pin(async move {
                                    let mut pages = Vec::with_capacity(chunks.len());
                                    for chunk in &chunks {
                                        let ids_json = serde_json::to_string(chunk)
                                            .map_err(|_| unavailable())?;
                                        let rows = sqlx::query(SQL_SEAT_ACCOUNTS_JSON_PG)
                                            .bind(&ids_json)
                                            .fetch_all(&mut *connection)
                                            .await
                                            .map_err(|_| unavailable())?
                                            .iter()
                                            .map(|row| {
                                                Ok(SeatAccountFact {
                                                    status: optional_text(row, "status")?,
                                                    platform_identity: row
                                                        .try_get::<bool, _>("platform_identity")
                                                        .map_err(|_| unavailable())?,
                                                })
                                            })
                                            .collect::<Result<Vec<_>, BusinessError>>()?;
                                        pages.push(rows);
                                    }
                                    Ok(pages)
                                })
                            },
                        )
                        .await
                        .map_err(pg_unit_error)?
                    };
                    summarize_active_seats(now_ms, candidate_count, &pages)
                }
            };
            // Permission projection parity read (the derived meter is
            // discarded by the route): TS reads cutoff + history only for
            // a closed month, and a failure rejects the whole call.
            let (month_start, month_end) = month_bounds(&month)?;
            if month_end <= now_ms {
                let dependency = {
                    let unit = PgUnitOfWork::new(holding_pool.clone());
                    unit.run::<_, BusinessError, _>(
                        TransactionOptions::default(),
                        move |connection| {
                            Box::pin(async move {
                                let dependency = sqlx::query(SQL_SEAT_CUTOFF_DEPENDENCY_PG)
                                    .bind(month_end)
                                    .bind(month_start)
                                    .bind(month_start)
                                    .fetch_one(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable())?
                                    .try_get::<bool, _>("dependency")
                                    .map_err(|_| unavailable())?;
                                Ok(dependency)
                            })
                        },
                    )
                    .await
                    .map_err(pg_unit_error)?
                };
                let rows = seat_history.rows(month_end).await?;
                let _meter =
                    derive_holding_seat_intervals(&rows, dependency, month_start, month_end);
            }
            Ok(HoldingUsageData {
                nodes,
                ai,
                storage,
                unreconciled_count: Some(unreconciled_count),
                reconciliation_ready: Some(reconciliation_ready),
                monthly_seats,
                active_seats,
            })
        })
    }
}
