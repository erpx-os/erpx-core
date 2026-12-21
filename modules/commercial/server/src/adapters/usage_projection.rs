use crate::adapters::native_lane_37::application::{ReadRequest, handler as seat_history_handler};
use crate::adapters::native_lane_37::domain::SeatCoverage;
use crate::adapters::native_lane_37::{PgSeatHistoryRead, SeatHistoryRead};
use crate::adapters::owner_write_execute::unavailable;
use crate::adapters::owner_write_postgres::PgOwnerWrite;
use crate::adapters::usage_report::{
    HoldingUsageRead, PgHoldingUsageRead, SQL_SEAT_ACCOUNTS_JSON_PG,
    SQL_SEAT_CUTOFF_DEPENDENCY_PG, UsageBinding as UsageReportBinding, holding_report_value,
    usage_window,
};
use crate::application::owner_write::execute_owner_write;
use crate::application::usage_projection::{
    ProjectionHistory, ProjectionHistoryPort, ProjectionSnapshot, ProjectionSnapshotPort,
    ProjectionSyncPort, ProjectionTransaction, SeatMeterFact, SeatMeterUserFact,
    sync_holding_usage_projection,
};
use crate::domain::owner_read::{PROJECTION_PRINCIPAL_EVENTS_EVAL, plan_dynamic};
use crate::domain::usage_projection::{
    MeterRow, PrincipalAccount, PrincipalEvent, ProjectedSeat, ProjectedSeats, ProjectionPlan,
    UsageBinding, month_bounds,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, TimestampMillis};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub const SQL_EARLIEST_AI: &str = "SELECT MIN(created_at) earliest FROM ai_provider_usage";
pub const SQL_EARLIEST_ORIGINAL: &str =
    "SELECT MIN(created_at) earliest FROM attachment_storage_ledger WHERE variant='original'";

pub fn projection_hash(value: &str) -> String {
    hex::encode(Sha256::digest(value.as_bytes()))
}

fn projection_unavailable() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Unavailable,
        "USAGE_PROJECTION_UNAVAILABLE",
        "The native Commercial usage projection is unavailable.",
    )
}

fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn text_or_null(value: &Option<String>) -> Value {
    match value {
        Some(text) => Value::String(text.clone()),
        None => Value::Null,
    }
}

fn int_or_null(value: Option<i64>) -> Value {
    match value {
        Some(number) => Value::from(number),
        None => Value::Null,
    }
}

pub fn ensure_values(plan: &ProjectionPlan) -> Vec<Value> {
    vec![
        Value::String(plan.binding.id.clone()),
        Value::String(plan.month.clone()),
        Value::String(plan.snapshot_id.clone()),
        Value::from(plan.observed_at),
        Value::String(plan.coverage.ai.clone()),
        Value::String(plan.coverage.storage.clone()),
        Value::from(plan.coverage.unreconciled_originals),
        int_or_null(plan.active_seat.map(|active| active.count)),
        int_or_null(plan.active_seat.map(|active| active.as_of)),
    ]
}

pub fn meter_values(plan: &ProjectionPlan, row: &MeterRow) -> Vec<Value> {
    vec![
        Value::String(row.holding_id.clone()),
        Value::String(row.month.clone()),
        Value::String(row.source_key.clone()),
        Value::String(row.company_id.clone()),
        Value::String(row.company_name.clone()),
        text_or_null(&row.branch_id),
        text_or_null(&row.branch_name),
        Value::String(row.meter_kind.clone()),
        Value::String(row.funding_source.clone()),
        Value::String(row.pricing_status.clone()),
        Value::from(row.quantity),
        Value::from(row.input_tokens),
        Value::from(row.output_tokens),
        Value::from(row.average_daily_bytes),
        Value::Bool(row.active_at_period_end),
        Value::String(plan.snapshot_id.clone()),
        text_or_null(&row.request_status),
        text_or_null(&row.gateway_status),
        text_or_null(&row.provider),
        text_or_null(&row.model),
        text_or_null(&row.units_json),
        Value::String(row.cost_status.clone()),
        int_or_null(row.verified_cost_satang),
        text_or_null(&row.cost_evidence_key),
        int_or_null(row.cost_reconciled_at),
        int_or_null(row.active_from),
        int_or_null(row.active_until),
        text_or_null(&row.byte_milliseconds),
    ]
}

pub fn finish_values(
    plan: &ProjectionPlan,
    source_count: i64,
    seats: &ProjectedSeats,
) -> Vec<Value> {
    vec![
        Value::String(plan.snapshot_id.clone()),
        Value::from(plan.observed_at),
        Value::from(source_count),
        Value::String(plan.coverage.ai.clone()),
        Value::String(plan.coverage.storage.clone()),
        Value::String(seats.coverage().to_owned()),
        Value::from(seats.rows.len() as i64),
        Value::from(plan.coverage.unreconciled_originals),
        int_or_null(plan.active_seat.map(|active| active.count)),
        int_or_null(plan.active_seat.map(|active| active.as_of)),
        Value::String(plan.binding.id.clone()),
        Value::String(plan.month.clone()),
    ]
}

pub fn seat_values(plan: &ProjectionPlan, seat: &ProjectedSeat) -> Vec<Value> {
    vec![
        Value::String(plan.binding.id.clone()),
        Value::String(plan.month.clone()),
        Value::String(seat.user_key.clone()),
        Value::String(
            serde_json::to_string(&seat.intervals).unwrap_or_else(|_| "[]".to_owned()),
        ),
        Value::String(plan.snapshot_id.clone()),
    ]
}

pub struct PgProjectionTransaction<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgProjectionTransaction<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    async fn write(
        &mut self,
        plan: &ProjectionPlan,
        kind: &str,
        values: Vec<Value>,
        record_id: &str,
        key: String,
    ) -> Result<(), BusinessError> {
        let body = json!({
            "kind": kind,
            "recordId": record_id,
            "values": values,
        });
        let key = CommandKey::new(key)?;
        let mut repository = PgOwnerWrite::new(&mut *self.connection, &plan.binding.id);
        execute_owner_write(
            "system",
            &body,
            Some(&key),
            &mut repository,
            TimestampMillis::new(plan.observed_at),
        )
        .await
        .map(|_| ())
        .map_err(persistence)
    }
}

impl ProjectionTransaction for PgProjectionTransaction<'_> {
    type Error = BusinessError;

    fn principal_coverage(
        &mut self,
    ) -> impl std::future::Future<Output = Result<Option<i64>, Self::Error>> + Send {
        async move {
            let plan = crate::public::native_read::plan(
                crate::public::native_read::RD_PRINCIPAL_COVERAGE,
            )
            .ok_or_else(projection_unavailable)?;
            let sql = crate::adapters::owner_read_execute::pg_sql(plan.sql);
            let row = sqlx::query(sqlx::AssertSqlSafe(sql))
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| projection_unavailable())?;
            match row {
                Some(row) => row
                    .try_get::<i64, _>("since_at")
                    .map(Some)
                    .map_err(|_| projection_unavailable()),
                None => Ok(None),
            }
        }
    }

    fn principal_accounts(
        &mut self,
        ids: &[String],
    ) -> impl std::future::Future<Output = Result<Vec<PrincipalAccount>, Self::Error>> + Send {
        async move {
            let ids_json = serde_json::to_string(ids).map_err(|_| projection_unavailable())?;
            let rows = sqlx::query(SQL_SEAT_ACCOUNTS_JSON_PG)
                .bind(&ids_json)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(|_| projection_unavailable())?;
            let mut accounts = Vec::with_capacity(rows.len());
            for row in &rows {
                accounts.push(PrincipalAccount {
                    user_id: row
                        .try_get::<String, _>("user_id")
                        .map_err(|_| projection_unavailable())?,
                    status: row
                        .try_get::<Option<String>, _>("status")
                        .map_err(|_| projection_unavailable())?,
                    platform_identity: row
                        .try_get::<bool, _>("platform_identity")
                        .map_err(|_| projection_unavailable())?,
                });
            }
            Ok(accounts)
        }
    }

    fn principal_events(
        &mut self,
        end: i64,
        ids: &[String],
    ) -> impl std::future::Future<Output = Result<Vec<PrincipalEvent>, Self::Error>> + Send {
        async move {
            let mut events: Vec<PrincipalEvent> = Vec::new();
            for chunk in ids.chunks(63) {
                let mut values = vec![Value::from(end)];
                values.extend(chunk.iter().map(|id| Value::String(id.clone())));
                let (sql, binds) =
                    plan_dynamic(PROJECTION_PRINCIPAL_EVENTS_EVAL, &values)
                        .ok_or_else(projection_unavailable)?;
                let sql = crate::adapters::owner_read_execute::pg_sql(&sql);
                let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
                for bind in &binds {
                    query = match bind {
                        Value::String(text) => query.bind(text.as_str()),
                        Value::Number(number) => match number.as_i64() {
                            Some(int) => query.bind(int),
                            None => return Err(projection_unavailable()),
                        },
                        _ => return Err(projection_unavailable()),
                    };
                }
                let rows = query
                    .fetch_all(&mut *self.connection)
                    .await
                    .map_err(|_| projection_unavailable())?;
                for row in &rows {
                    events.push(PrincipalEvent {
                        id: row
                            .try_get::<i64, _>("id")
                            .map_err(|_| projection_unavailable())?,
                        user_id: row
                            .try_get::<String, _>("user_id")
                            .map_err(|_| projection_unavailable())?,
                        status: row
                            .try_get::<String, _>("status")
                            .map_err(|_| projection_unavailable())?,
                        effective_at: row
                            .try_get::<i64, _>("effective_at")
                            .map_err(|_| projection_unavailable())?,
                    });
                }
            }
            events.sort_by(|left, right| {
                left.user_id
                    .cmp(&right.user_id)
                    .then(left.effective_at.cmp(&right.effective_at))
                    .then(left.id.cmp(&right.id))
            });
            Ok(events)
        }
    }

    fn ensure_header(
        &mut self,
        plan: &ProjectionPlan,
    ) -> impl std::future::Future<Output = Result<(), Self::Error>> + Send {
        async move {
            let key = format!("usage:{}:ensure", plan.snapshot_id);
            self.write(
                plan,
                "usage.snapshot-ensure",
                ensure_values(plan),
                &plan.binding.id.clone(),
                key,
            )
            .await
        }
    }

    fn lock_header(
        &mut self,
        holding_id: &str,
        month: &str,
    ) -> impl std::future::Future<Output = Result<Option<i64>, Self::Error>> + Send {
        async move {
            let plan = crate::public::native_read::plan(
                crate::public::native_read::RD_SNAPSHOT_HEADER_LOCK,
            )
            .ok_or_else(projection_unavailable)?;
            let sql = crate::adapters::owner_read_execute::pg_sql(plan.sql);
            let row = sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(holding_id)
                .bind(month)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| projection_unavailable())?;
            match row {
                Some(row) => row
                    .try_get::<i64, _>("refreshed_at")
                    .map(Some)
                    .map_err(|_| projection_unavailable()),
                None => Ok(None),
            }
        }
    }

    fn meter(
        &mut self,
        plan: &ProjectionPlan,
        row: &MeterRow,
    ) -> impl std::future::Future<Output = Result<(), Self::Error>> + Send {
        async move {
            let key = format!("usage:{}:meter:{}", plan.snapshot_id, row.source_key);
            let record_id = row.holding_id.clone();
            self.write(
                plan,
                "usage.meter",
                meter_values(plan, row),
                &record_id,
                key,
            )
            .await
        }
    }

    fn prune_meters(
        &mut self,
        plan: &ProjectionPlan,
    ) -> impl std::future::Future<Output = Result<(), Self::Error>> + Send {
        async move {
            let key = format!("usage:{}:meter-prune", plan.snapshot_id);
            let values = vec![
                Value::String(plan.binding.id.clone()),
                Value::String(plan.month.clone()),
                Value::String(plan.snapshot_id.clone()),
            ];
            self.write(
                plan,
                "usage.meter-prune",
                values,
                &plan.binding.id.clone(),
                key,
            )
            .await
        }
    }

    fn seat(
        &mut self,
        plan: &ProjectionPlan,
        seat: &ProjectedSeat,
    ) -> impl std::future::Future<Output = Result<(), Self::Error>> + Send {
        async move {
            let key = format!("usage:{}:seat:{}", plan.snapshot_id, seat.user_key);
            self.write(
                plan,
                "usage.seat",
                seat_values(plan, seat),
                &plan.binding.id.clone(),
                key,
            )
            .await
        }
    }

    fn prune_seats(
        &mut self,
        plan: &ProjectionPlan,
    ) -> impl std::future::Future<Output = Result<(), Self::Error>> + Send {
        async move {
            let key = format!("usage:{}:seat-prune", plan.snapshot_id);
            let values = vec![
                Value::String(plan.binding.id.clone()),
                Value::String(plan.month.clone()),
                Value::String(plan.snapshot_id.clone()),
            ];
            self.write(
                plan,
                "usage.seat-prune",
                values,
                &plan.binding.id.clone(),
                key,
            )
            .await
        }
    }

    fn finish(
        &mut self,
        plan: &ProjectionPlan,
        source_count: i64,
        seats: &ProjectedSeats,
    ) -> impl std::future::Future<Output = Result<(), Self::Error>> + Send {
        async move {
            let key = format!("usage:{}:finish", plan.snapshot_id);
            self.write(
                plan,
                "usage.snapshot-finish",
                finish_values(plan, source_count, seats),
                &plan.binding.id.clone(),
                key,
            )
            .await
        }
    }
}

pub struct PgUsageProjectionSync {
    pool: DatabasePool,
}

impl PgUsageProjectionSync {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl ProjectionSyncPort for PgUsageProjectionSync {
    type Error = BusinessError;

    fn sync(
        &mut self,
        binding: &UsageBinding,
        month: &str,
        snapshot: &ProjectionSnapshot,
        observed_at: i64,
        snapshot_id: String,
        hash: Arc<dyn Fn(&str) -> String + Send + Sync>,
    ) -> impl std::future::Future<Output = Result<(), Self::Error>> + Send {
        let binding = binding.clone();
        let month = month.to_owned();
        let snapshot = snapshot.clone();
        let pool = self.pool.clone();
        async move {
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let binding = binding.clone();
                    let month = month.clone();
                    let snapshot = snapshot.clone();
                    let snapshot_id = snapshot_id.clone();
                    let hash = hash.clone();
                    Box::pin(async move {
                        let mut tx = PgProjectionTransaction::new(connection);
                        sync_holding_usage_projection(
                            &mut tx,
                            &binding,
                            &month,
                            &snapshot,
                            observed_at,
                            &snapshot_id,
                            &*hash,
                        )
                        .await
                        .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(persistence)
        }
    }
}

fn system_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn required_text(value: &Value, key: &str) -> Result<String, BusinessError> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(projection_unavailable)
}

fn optional_text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn optional_int(value: &Value, key: &str) -> Option<i64> {
    value.get(key).and_then(Value::as_i64)
}

fn parse_item(value: &Value) -> Result<crate::domain::usage_projection::ProjectionItem, BusinessError> {
    Ok(crate::domain::usage_projection::ProjectionItem {
        id: required_text(value, "id")?,
        holding_id: required_text(value, "holdingId")?,
        company_id: required_text(value, "companyId")?,
        company_name: required_text(value, "companyName")?,
        branch_id: optional_text(value, "branchId"),
        branch_name: optional_text(value, "branchName"),
        meter_kind: required_text(value, "type")?,
        period: required_text(value, "period")?,
        funding_source: optional_text(value, "fundingSource"),
        pricing_status: required_text(value, "pricingStatus")?,
        quantity: optional_int(value, "quantity"),
        input_tokens: optional_int(value, "inputTokens"),
        output_tokens: optional_int(value, "outputTokens"),
        average_daily_bytes: optional_int(value, "averageDailyBytes"),
        active_at_period_end: value
            .get("activeAtPeriodEnd")
            .and_then(Value::as_bool),
        request_status: optional_text(value, "requestStatus"),
        gateway_status: optional_text(value, "gatewayStatus"),
        provider: optional_text(value, "provider"),
        units_json: optional_text(value, "unitsJson"),
        cost_status: optional_text(value, "costStatus"),
        verified_cost_satang: optional_int(value, "verifiedCostSatang"),
        cost_evidence_key: optional_text(value, "costEvidenceKey"),
        cost_reconciled_at: optional_int(value, "costReconciledAt"),
        active_from: optional_int(value, "activeFrom"),
        active_until: optional_int(value, "activeUntil"),
        byte_milliseconds: optional_text(value, "byteMilliseconds"),
    })
}

pub struct PgHoldingProjectionSource {
    control_pool: DatabasePool,
    holding_pools: BTreeMap<String, DatabasePool>,
}

impl PgHoldingProjectionSource {
    pub fn new(
        control_pool: DatabasePool,
        holding_pools: BTreeMap<String, DatabasePool>,
    ) -> Self {
        Self {
            control_pool,
            holding_pools,
        }
    }
}

impl ProjectionSnapshotPort for PgHoldingProjectionSource {
    type Error = BusinessError;

    fn snapshot(
        &mut self,
        binding: &UsageBinding,
        month: &str,
    ) -> impl std::future::Future<Output = Result<ProjectionSnapshot, Self::Error>> + Send {
        let binding = binding.clone();
        let month = month.to_owned();
        let control_pool = self.control_pool.clone();
        let holding_pool = self.holding_pools.get(&binding.id).cloned();
        async move {
            let holding_pool = holding_pool.ok_or_else(projection_unavailable)?;
            let now_ms = system_now_ms();
            let (start, end) = usage_window(&month, now_ms)?;
            let report_binding = UsageReportBinding {
                id: binding.id.clone(),
                slug: binding.slug.clone(),
                display_name: binding.display_name.clone(),
            };
            let reader = PgHoldingUsageRead::new(holding_pool.clone(), control_pool.clone());
            let data = reader
                .usage(&report_binding, &month, start, end, None)
                .await?;
            let value = holding_report_value(
                &report_binding,
                &month,
                start,
                end,
                None,
                true,
                &data,
            )?;
            let body = value.get("data").ok_or_else(projection_unavailable)?;
            let holding = body
                .get("holdings")
                .and_then(Value::as_array)
                .and_then(|holdings| holdings.first())
                .ok_or_else(projection_unavailable)?;
            let coverage_json = holding
                .get("meterCoverage")
                .ok_or_else(projection_unavailable)?;
            let coverage = crate::domain::usage_projection::Coverage {
                ai: required_text(coverage_json, "ai")?,
                storage: required_text(coverage_json, "storage")?,
                seat: required_text(coverage_json, "seat")?,
                unreconciled_originals: coverage_json
                    .get("unreconciledOriginals")
                    .and_then(Value::as_i64)
                    .ok_or_else(projection_unavailable)?,
            };
            let active_now = holding
                .pointer("/seatUsage/activeNow")
                .filter(|active| active.get("status").and_then(Value::as_str) == Some("measured"))
                .map(|active| {
                    Ok(crate::domain::usage_projection::ActiveSeat {
                        count: active
                            .get("count")
                            .and_then(Value::as_i64)
                            .ok_or_else(projection_unavailable)?,
                        as_of: active
                            .get("asOf")
                            .and_then(Value::as_i64)
                            .ok_or_else(projection_unavailable)?,
                    })
                })
                .transpose()?;
            let mut items = Vec::new();
            for entry in body
                .get("items")
                .and_then(Value::as_array)
                .ok_or_else(projection_unavailable)?
            {
                items.push(parse_item(entry)?);
            }
            let (month_start, month_end) = month_bounds(&month)?;
            let seats = if month_end > now_ms {
                SeatMeterFact::unavailable()
            } else {
                let dependency = {
                    let unit = PgUnitOfWork::new(holding_pool.clone());
                    unit.run::<_, BusinessError, _>(
                        TransactionOptions::default(),
                        move |connection| {
                            Box::pin(async move {
                                sqlx::query(SQL_SEAT_CUTOFF_DEPENDENCY_PG)
                                    .bind(month_end)
                                    .bind(month_start)
                                    .bind(month_start)
                                    .fetch_one(&mut *connection)
                                    .await
                                    .map_err(|_| projection_unavailable())?
                                    .try_get::<bool, _>("dependency")
                                    .map_err(|_| {
                                        PgTransactionError::Business(projection_unavailable())
                                    })
                            })
                        },
                    )
                    .await
                    .map_err(persistence)?
                };
                let reader: Arc<dyn SeatHistoryRead> =
                    Arc::new(PgSeatHistoryRead::new(holding_pool.clone()));
                let response = seat_history_handler(
                    reader,
                    ReadRequest {
                        start: month_start,
                        end: month_end,
                        has_cutoff_dependency: dependency,
                    },
                )
                .await?;
                SeatMeterFact {
                    measured: response.meter.coverage == SeatCoverage::Measured,
                    users: response
                        .meter
                        .users
                        .iter()
                        .map(|user| SeatMeterUserFact {
                            user_id: user.user_id.clone(),
                            intervals: user.intervals.clone(),
                        })
                        .collect(),
                }
            };
            Ok(ProjectionSnapshot {
                holding_id: binding.id.clone(),
                coverage: Some(coverage),
                active_now,
                items,
                seats: Some(seats),
            })
        }
    }
}

pub struct PgProjectionHistorySource {
    control_pool: DatabasePool,
    holding_pools: BTreeMap<String, DatabasePool>,
}

impl PgProjectionHistorySource {
    pub fn new(
        control_pool: DatabasePool,
        holding_pools: BTreeMap<String, DatabasePool>,
    ) -> Self {
        Self {
            control_pool,
            holding_pools,
        }
    }
}

async fn earliest(pool: DatabasePool, sql: &'static str) -> Result<Option<i64>, BusinessError> {
    PgUnitOfWork::new(pool)
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            Box::pin(async move {
                let row = sqlx::query(sql)
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(|_| PgTransactionError::Business(projection_unavailable()))?;
                match row {
                    Some(row) => row
                        .try_get::<Option<i64>, _>("earliest")
                        .map_err(|_| PgTransactionError::Business(projection_unavailable())),
                    None => Ok(None),
                }
            })
        })
        .await
        .map_err(persistence)
}

impl ProjectionHistoryPort for PgProjectionHistorySource {
    type Error = BusinessError;

    fn history(
        &mut self,
        binding: &UsageBinding,
    ) -> impl std::future::Future<Output = Result<ProjectionHistory, Self::Error>> + Send {
        let holding_id = binding.id.clone();
        let control_pool = self.control_pool.clone();
        let holding_pool = self.holding_pools.get(&binding.id).cloned();
        async move {
            let holding_pool = holding_pool.ok_or_else(projection_unavailable)?;
            let ai_earliest = earliest(holding_pool.clone(), SQL_EARLIEST_AI).await?;
            let storage_earliest = earliest(holding_pool, SQL_EARLIEST_ORIGINAL).await?;
            let plan = crate::public::native_read::plan(
                crate::public::native_read::RD_HISTORY_MONTHS,
            )
            .ok_or_else(projection_unavailable)?;
            let sql = crate::adapters::owner_read_execute::pg_sql(plan.sql);
            let existing_months = PgUnitOfWork::new(control_pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), {
                    let holding_id = holding_id.clone();
                    move |connection| {
                        let sql = sql.clone();
                        let holding_id = holding_id.clone();
                        Box::pin(async move {
                            let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
                                .bind(&holding_id)
                                .fetch_all(&mut *connection)
                                .await
                                .map_err(|_| projection_unavailable())?;
                            let mut months = Vec::with_capacity(rows.len());
                            for row in &rows {
                                months.push(
                                    row.try_get::<String, _>("month")
                                        .map_err(|_| projection_unavailable())?,
                                );
                            }
                            Ok(months)
                        })
                    }
                })
                .await
                .map_err(persistence)?;
            Ok(ProjectionHistory {
                ai_earliest,
                storage_earliest,
                existing_months,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::owner_write::parse_owner_write;
    use crate::domain::usage_projection::{
        ActiveSeat, Coverage, MeterRow, ProjectedSeat, ProjectedSeats, UsageBinding,
    };
    use serde_json::json;

    fn plan() -> ProjectionPlan {
        ProjectionPlan {
            binding: UsageBinding {
                id: "h1".to_owned(),
                slug: "h1".to_owned(),
                display_name: "H1".to_owned(),
            },
            month: "2026-09".to_owned(),
            snapshot_id: "snap-1".to_owned(),
            observed_at: 100,
            coverage: Coverage {
                ai: "measured".to_owned(),
                storage: "partial".to_owned(),
                seat: "measured".to_owned(),
                unreconciled_originals: 2,
            },
            active_seat: Some(ActiveSeat {
                count: 7,
                as_of: 90,
            }),
        }
    }

    fn meter_row() -> MeterRow {
        MeterRow {
            holding_id: "h1".to_owned(),
            month: "2026-09".to_owned(),
            source_key: "src-1".to_owned(),
            company_id: "c1".to_owned(),
            company_name: "Acme".to_owned(),
            branch_id: None,
            branch_name: None,
            meter_kind: "ai".to_owned(),
            funding_source: "erpx".to_owned(),
            pricing_status: "unpriced".to_owned(),
            quantity: 10,
            input_tokens: 3,
            output_tokens: 4,
            average_daily_bytes: 0,
            active_at_period_end: false,
            request_status: Some("succeeded".to_owned()),
            gateway_status: Some("succeeded".to_owned()),
            provider: Some("p".to_owned()),
            model: None,
            units_json: None,
            cost_status: "unavailable".to_owned(),
            verified_cost_satang: None,
            cost_evidence_key: None,
            cost_reconciled_at: None,
            active_from: None,
            active_until: None,
            byte_milliseconds: None,
        }
    }

    fn parses(kind: &str, values: Vec<Value>) {
        let body = json!({"kind": kind, "recordId": "h1", "values": values});
        assert!(parse_owner_write(&body).is_ok(), "{kind}");
    }

    #[test]
    fn write_values_match_the_registered_owner_kinds() {
        let plan = plan();
        let ensure = ensure_values(&plan);
        assert_eq!(ensure.len(), 9);
        parses("usage.snapshot-ensure", ensure);
        let meter = meter_values(&plan, &meter_row());
        assert_eq!(meter.len(), 28);
        assert_eq!(meter[15], json!("snap-1"));
        parses("usage.meter", meter);
        let seats = ProjectedSeats::measured(vec![ProjectedSeat {
            user_key: "uk".to_owned(),
            intervals: vec![[1, 2]],
        }]);
        let finish = finish_values(&plan, 3, &seats);
        assert_eq!(finish.len(), 12);
        assert_eq!(finish[5], json!("measured"));
        assert_eq!(finish[6], json!(1));
        parses("usage.snapshot-finish", finish);
        let seat = seat_values(
            &plan,
            &ProjectedSeat {
                user_key: "uk".to_owned(),
                intervals: vec![[1, 2], [3, 4]],
            },
        );
        assert_eq!(seat.len(), 5);
        assert_eq!(seat[3], json!("[[1,2],[3,4]]"));
        parses("usage.seat", seat);
        let prune = vec![json!("h1"), json!("2026-09"), json!("snap-1")];
        parses("usage.meter-prune", prune.clone());
        parses("usage.seat-prune", prune);
    }

    #[test]
    fn earliest_sql_matches_the_owner_plans() {
        assert_eq!(
            SQL_EARLIEST_AI,
            "SELECT MIN(created_at) earliest FROM ai_provider_usage"
        );
        assert_eq!(
            SQL_EARLIEST_ORIGINAL,
            "SELECT MIN(created_at) earliest FROM attachment_storage_ledger WHERE variant='original'"
        );
    }

    #[test]
    fn seat_accounts_pg_sql_matches_the_identity_plan() {
        let oracle = "SELECT u.id user_id,p.status,\n      EXISTS(SELECT 1 FROM platform_assignments x WHERE x.user_id=u.id) platform_identity\n      FROM \"user\" u LEFT JOIN principals p ON p.user_id=u.id\n      WHERE u.id IN (SELECT jsonb_array_elements_text(?::jsonb))";
        assert_eq!(SQL_SEAT_ACCOUNTS_JSON_PG.replace("$1", "?"), oracle);
    }

    #[test]
    fn projection_hash_is_sha256_hex() {
        assert_eq!(
            projection_hash(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn parse_item_reads_the_holding_report_shape() {
        let ai = json!({
            "id": "r1", "holdingId": "h1", "companyId": "c1", "companyName": "Acme",
            "branchId": null, "branchName": null, "type": "ai", "quantity": 7,
            "period": "2026-09", "pricingStatus": "unpriced", "fundingSource": "byok",
            "inputTokens": 3, "outputTokens": 4, "gatewayStatus": "succeeded",
            "provider": "p", "costStatus": "verified", "verifiedCostSatang": 5
        });
        let parsed = parse_item(&ai).expect("ai item");
        assert_eq!(parsed.meter_kind, "ai");
        assert_eq!(parsed.input_tokens, Some(3));
        assert_eq!(parsed.funding_source.as_deref(), Some("byok"));
        assert_eq!(parsed.active_at_period_end, None);
        let storage = json!({
            "id": "r2", "holdingId": "h1", "companyId": "c1", "companyName": "Acme",
            "branchId": "b1", "branchName": "Main", "type": "storage", "quantity": 9,
            "period": "2026-09", "pricingStatus": "unpriced", "averageDailyBytes": 2,
            "activeAtPeriodEnd": true, "costStatus": "not_applicable",
            "byteMilliseconds": "42"
        });
        let parsed = parse_item(&storage).expect("storage item");
        assert_eq!(parsed.branch_name.as_deref(), Some("Main"));
        assert_eq!(parsed.active_at_period_end, Some(true));
        assert_eq!(parsed.byte_milliseconds.as_deref(), Some("42"));
        assert!(parse_item(&json!({"id": "x"})).is_err());
    }

    #[test]
    fn parse_item_reads_the_local_ai_holding_report_shape() {
        let local = json!({
            "id": "r-local", "holdingId": "h1", "companyId": "c1", "companyName": "Acme",
            "branchId": null, "branchName": null, "type": "ai", "quantity": 18,
            "period": "2026-09", "pricingStatus": "local", "fundingSource": "local",
            "inputTokens": 11, "outputTokens": 7, "gatewayStatus": "succeeded",
            "requestStatus": "succeeded", "provider": null, "costStatus": "not_applicable",
            "verifiedCostSatang": null
        });
        let parsed = parse_item(&local).expect("local ai item");
        assert_eq!(parsed.meter_kind, "ai");
        assert_eq!(parsed.funding_source.as_deref(), Some("local"));
        assert_eq!(parsed.pricing_status, "local");
        assert_eq!(parsed.request_status.as_deref(), Some("succeeded"));
        assert_eq!(parsed.gateway_status.as_deref(), Some("succeeded"));
        assert_eq!(parsed.provider, None);
        assert_eq!(parsed.cost_status.as_deref(), Some("not_applicable"));
        assert_eq!(parsed.verified_cost_satang, None);
        let erpx = json!({
            "id": "r-erpx", "holdingId": "h1", "companyId": "c1", "companyName": "Acme",
            "branchId": null, "branchName": null, "type": "ai", "quantity": 18,
            "period": "2026-09", "pricingStatus": "unpriced", "fundingSource": "erpx",
            "inputTokens": 11, "outputTokens": 7, "gatewayStatus": "succeeded",
            "requestStatus": "succeeded", "provider": "p1", "costStatus": "reconciled",
            "verifiedCostSatang": 1000, "costEvidenceKey": "ev-1", "costReconciledAt": 50
        });
        let parsed = parse_item(&erpx).expect("erpx ai item");
        assert_eq!(parsed.funding_source.as_deref(), Some("erpx"));
        assert_eq!(parsed.pricing_status, "unpriced");
        assert_eq!(parsed.provider.as_deref(), Some("p1"));
        assert_eq!(parsed.cost_status.as_deref(), Some("reconciled"));
        assert_eq!(parsed.verified_cost_satang, Some(1000));
        assert_eq!(parsed.cost_evidence_key.as_deref(), Some("ev-1"));
        assert_eq!(parsed.cost_reconciled_at, Some(50));
    }
}



