//! PostgreSQL execution for the payroll-run writes. Reads resolve the
//! Rust-owned `people_payroll_rd_*` contracts from `native_read_sql`
//! (`?` renumbered to `$n`, wrapped in the `to_jsonb(x)` + `OFFSET 0`
//! fence), guards/locks/statements resolve the owner registries in
//! `native_guard_sql` / `native_lock_sql` / `native_command_sql`, and
//! the receipt/audit/outbox finish mirrors `payroll_run.rs`. The four
//! finance period/account reads copy their SQL verbatim from the
//! finance owner registry (`finance_rd_payroll_post_*`,
//! `finance_rd_payroll_accrual_accounts`); Thai pack/group facts reuse
//! the deferred slice's native-lane-8 statements. Values are always
//! bound, never interpolated.

use super::application::{FinishRequest, RunWriteFuture, RunWriteStore};
use super::domain::{
    AccrualItemRow, AccrualRunRow, CorrectionDetailRow, CorrectionRunRow, EditRow, ExportItemRow,
    ExportRunRow, MappingRow, PackRow, PayGroupFact, PeriodRow, PostRunRow, SourceGuardRun,
    SubmitRunRow, TimeSourceRow, ValidAccountRow, unavailable,
};
use crate::adapters::native_command_sql::statement;
use crate::adapters::native_guard_sql::guard_statement;
use crate::adapters::native_lock_sql::lock_statement;
use crate::adapters::native_r3_payroll_deferred::{SQL_THAI_COUNTRY_PACK, SQL_THAI_PAY_GROUP};
use crate::adapters::native_read_sql::read_statement;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::PgArguments;
use sqlx::query::Query;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

/// `finance_rd_payroll_post_periods` (finance owner registry, verbatim).
pub const SQL_POST_PERIODS: &str = "SELECT id,start_date FROM finance_periods WHERE company_id=$1 AND state='open' AND start_date<=$2 AND end_date>=$3 ORDER BY start_date";
/// `finance_rd_payroll_post_next` (finance owner registry, verbatim).
pub const SQL_POST_NEXT: &str = "SELECT id,start_date FROM finance_periods WHERE company_id=$1 AND state='open' AND start_date>$2 ORDER BY start_date LIMIT 1";
/// `finance_rd_payroll_post_effect` (same shape as post_periods).
pub const SQL_POST_EFFECT: &str = "SELECT id,start_date FROM finance_periods WHERE company_id=$1 AND state='open' AND start_date<=$2 AND end_date>=$3";
/// `finance_rd_payroll_accrual_accounts` (finance owner registry, verbatim).
pub const SQL_ACCRUAL_ACCOUNTS: &str = "SELECT id,category,currency FROM finance_accounts WHERE company_id=$1 AND chart_id=$2 AND status='active' AND id IN (SELECT jsonb_array_elements_text($3::jsonb))";

/// `?` → `$n` outside single-quoted literals (registry SQL shape).
pub fn renumber(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0usize;
    let mut chars = sql.chars().peekable();
    let mut in_literal = false;
    while let Some(ch) = chars.next() {
        match ch {
            '\'' => {
                out.push(ch);
                if in_literal && chars.peek() == Some(&'\'') {
                    out.push(chars.next().unwrap());
                } else {
                    in_literal = !in_literal;
                }
            }
            '?' if !in_literal => {
                index += 1;
                out.push('$');
                out.push_str(&index.to_string());
            }
            _ => out.push(ch),
        }
    }
    out
}

fn wrap_json_row(statement_sql: &str) -> String {
    format!("SELECT to_jsonb(x)::text AS image FROM ({statement_sql} OFFSET 0) x")
}

type BoundQuery<'q> = Query<'q, sqlx::Postgres, PgArguments>;

fn bind(query: BoundQuery<'_>, value: Value) -> BoundQuery<'_> {
    match value {
        Value::Null => query.bind(Option::<&str>::None),
        Value::Bool(flag) => query.bind(flag),
        Value::Number(number) => match number.as_i64() {
            Some(integer) => query.bind(integer),
            None => query.bind(number.as_f64().unwrap_or(0.0)),
        },
        Value::String(text) => query.bind(text),
        Value::Array(items) => {
            if items.iter().all(|item| matches!(item, Value::String(_))) {
                let values: Vec<String> = items
                    .into_iter()
                    .map(|item| item.as_str().unwrap_or_default().to_owned())
                    .collect();
                query.bind(values)
            } else if items.iter().all(|item| matches!(item, Value::Number(_))) {
                let values: Vec<i64> = items.into_iter().filter_map(|item| item.as_i64()).collect();
                query.bind(values)
            } else {
                query.bind(Value::Array(items).to_string())
            }
        }
        Value::Object(_) => query.bind(value),
    }
}

fn bind_all(query: BoundQuery<'_>, values: Vec<Value>) -> BoundQuery<'_> {
    let mut query = query;
    for value in values {
        query = bind(query, value);
    }
    query
}

fn db_error() -> BusinessError {
    unavailable()
}

fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key was already used with different request data.",
    )
}

fn receipt_matches(
    stored_operation: &str,
    stored_record: &str,
    stored_hash: &str,
    operation: &str,
    record_id: &str,
    request_hash: &str,
) -> bool {
    stored_operation == operation && stored_record == record_id && stored_hash == request_hash
}

fn text_of(row: &Value, field: &str) -> Result<String, BusinessError> {
    match row.get(field) {
        Some(Value::String(text)) => Ok(text.clone()),
        Some(Value::Number(number)) => Ok(number.to_string()),
        _ => Err(unavailable()),
    }
}

fn opt_text(row: &Value, field: &str) -> Option<String> {
    match row.get(field) {
        Some(Value::String(text)) => Some(text.clone()),
        Some(Value::Number(number)) => Some(number.to_string()),
        _ => None,
    }
}

fn i64_of(row: &Value, field: &str) -> Result<i64, BusinessError> {
    match row.get(field) {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|f| f as i64))
            .ok_or_else(unavailable),
        Some(Value::String(text)) => text.parse().map_err(|_| unavailable()),
        _ => Err(unavailable()),
    }
}

fn opt_i64(row: &Value, field: &str) -> Option<i64> {
    match row.get(field) {
        Some(Value::Number(number)) => {
            number.as_i64().or_else(|| number.as_f64().map(|f| f as i64))
        }
        Some(Value::String(text)) => text.parse().ok(),
        _ => None,
    }
}

fn f64_of(row: &Value, field: &str) -> Result<f64, BusinessError> {
    match row.get(field) {
        Some(Value::Number(number)) => {
            number.as_f64().ok_or_else(unavailable)
        }
        Some(Value::String(text)) => text.parse().map_err(|_| unavailable()),
        _ => Err(unavailable()),
    }
}

/// Registry kinds this slice executes (contract test surface).
pub const READ_KINDS: &[&str] = &[
    "people_payroll_rd_adj_original_run",
    "people_payroll_rd_adj_original_item",
    "people_payroll_rd_adj_original_slips",
    "people_payroll_rd_adj_time_sources",
    "people_payroll_rd_adj_edit_row",
    "people_payroll_rd_payroll_correction_run",
    "people_payroll_rd_payroll_correction_detail",
    "people_payroll_rd_payroll_submit_review_run",
    "people_payroll_rd_payroll_source_guards_run",
    "people_payroll_rd_payroll_item_source_rows",
    "people_payroll_rd_payroll_export_run",
    "people_payroll_rd_payroll_export_existing",
    "people_payroll_rd_payroll_review_items",
    "people_payroll_rd_payroll_post_run",
    "people_payroll_rd_payroll_account_mapping_approved",
    "people_payroll_rd_payroll_account_mapping_approved_id",
    "people_payroll_rd_payroll_accrual_run",
    "people_payroll_rd_payroll_accrual_items",
];

pub const GUARD_KINDS: &[&str] = &[
    "pp_guard_adjustment_original_run",
    "pp_guard_adjustment_time_approved",
    "pp_guard_adjustment_edit_version",
    "pp_guard_adjustment_revision",
    "pp_guard_adjustment_person",
    "pp_guard_adjustment_engagement",
    "pp_guard_adjustment_prior_count",
    "pp_guard_adjustment_time_claim",
    "pp_guard_approved_run_evidence",
    "pp_guard_correction_version",
    "pp_guard_run_evidence_revision",
    "pp_guard_readiness_run_preview",
    "pp_guard_readiness_employee_count",
    "pp_guard_readiness_pay_group_version",
    "pp_guard_readiness_engagement_version",
    "pp_guard_readiness_people_row",
    "pp_guard_readiness_wage_row",
    "pp_guard_readiness_time_count",
    "pp_guard_readiness_time_entry_row",
    "pp_guard_readiness_cost_count",
    "pp_guard_readiness_cost_row",
    "pp_guard_readiness_handoff_count",
    "pp_guard_readiness_handoff_row",
    "pp_guard_readiness_advance_count",
    "pp_guard_readiness_advance_repayment",
    "pp_guard_thai_pack_effective",
    "pp_guard_thai_profile_approved",
    "pp_guard_thai_retained_ytd_count",
    "pp_guard_thai_retained_ytd_item",
];

pub const LOCK_KINDS: &[&str] = &[
    "pp_lock_advisory",
    "pp_lock_adjustment_by_run",
    "pp_lock_time_entry_share",
];

pub const STATEMENT_KINDS: &[&str] = &[
    "pp_payroll_adjustments_stmt_1",
    "pp_payroll_adjustments_stmt_2",
    "pp_payroll_adjustments_stmt_3",
    "pp_payroll_adjustments_stmt_4",
    "pp_payroll_adjustments_stmt_5",
    "pp_payroll_adjustments_stmt_6",
    "pp_payroll_adjustments_stmt_7",
    "people_payroll_stmt_31",
    "people_payroll_stmt_32",
    "people_payroll_stmt_33",
    "people_payroll_stmt_34",
    "people_payroll_stmt_35",
    "people_payroll_stmt_36",
    "pp_payroll_readiness_stmt_1",
];

/// PG store bound to the caller's serializable connection.
pub struct PgRunWriteStore<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgRunWriteStore<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    async fn read_rows(
        &mut self,
        sql: &str,
        binds: Vec<Value>,
    ) -> Result<Vec<Value>, BusinessError> {
        if !self.connection.is_in_transaction() {
            return Err(db_error());
        }
        let wrapped = wrap_json_row(sql);
        let query = bind_all(sqlx::query(AssertSqlSafe(wrapped)), binds);
        let rows = query
            .fetch_all(&mut *self.connection)
            .await
            .map_err(|_| db_error())?;
        let mut out = Vec::with_capacity(rows.len());
        for row in &rows {
            let image: Option<String> = row.try_get("image").ok().flatten();
            let Some(image) = image else {
                return Err(db_error());
            };
            out.push(
                serde_json::from_str::<Value>(&image).map_err(|_| db_error())?,
            );
        }
        Ok(out)
    }

    async fn read_kind(
        &mut self,
        kind: &str,
        binds: Vec<Value>,
    ) -> Result<Vec<Value>, BusinessError> {
        let statement = read_statement(kind).ok_or_else(unavailable)?;
        if statement.bind_count != binds.len() {
            return Err(unavailable());
        }
        self.read_rows(&renumber(statement.sql), binds).await
    }

    async fn read_one(
        &mut self,
        kind: &str,
        binds: Vec<Value>,
    ) -> Result<Option<Value>, BusinessError> {
        Ok(self.read_kind(kind, binds).await?.into_iter().next())
    }

    async fn execute_sql(
        &mut self,
        sql: &str,
        binds: Vec<Value>,
    ) -> Result<u64, BusinessError> {
        if !self.connection.is_in_transaction() {
            return Err(db_error());
        }
        let query = bind_all(sqlx::query(AssertSqlSafe(sql)), binds);
        let result = query
            .execute(&mut *self.connection)
            .await
            .map_err(|_| db_error())?;
        Ok(result.rows_affected())
    }

    async fn insert_receipt(
        &mut self,
        request: &FinishRequest,
    ) -> Result<(), BusinessError> {
        let changed = sqlx::query(
            "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,\
             result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) \
             ON CONFLICT(command_id) DO NOTHING",
        )
        .bind(&request.key)
        .bind(&request.operation)
        .bind(&request.user_id)
        .bind(&request.request_hash)
        .bind(&request.record_id)
        .bind(request.result.to_string())
        .bind(request.now)
        .bind(&request.authority_json)
        .execute(&mut *self.connection)
        .await
        .map_err(|_| db_error())?
        .rows_affected();
        if changed != 1 {
            return Err(idempotency_conflict());
        }
        Ok(())
    }

    async fn insert_audit(&mut self, request: &FinishRequest) -> Result<(), BusinessError> {
        sqlx::query(
            "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,\
             record_id,record_version,purpose,created_at,authority_json) \
             VALUES($1,$2,$3,$4,$5,'hr_payroll_run',$6,$7,$8,$9,$10)",
        )
        .bind(format!("payroll-run-audit-{}", request.key))
        .bind(&request.key)
        .bind(&request.user_id)
        .bind(&request.assignment_id)
        .bind(&request.operation)
        .bind(&request.record_id)
        .bind(request.version)
        .bind(&request.operation)
        .bind(request.now)
        .bind(&request.authority_json)
        .execute(&mut *self.connection)
        .await
        .map_err(|_| db_error())?;
        Ok(())
    }

    async fn insert_outbox(&mut self, request: &FinishRequest) -> Result<(), BusinessError> {
        let authority: Value =
            serde_json::from_str(&request.authority_json).unwrap_or(Value::Null);
        let payload = serde_json::json!({
            "authority": authority,
            "id": request.record_id,
            "state": request.result.get("status").and_then(Value::as_str).unwrap_or(""),
            "companyId": request.company_id,
            "version": request.version,
        })
        .to_string();
        sqlx::query(
            "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,\
             aggregate_version,payload_json,created_at) VALUES($1,$2,$3,'hr_payroll_run',$4,$5,$6,$7)",
        )
        .bind(format!("payroll-run-outbox-{}", request.key))
        .bind(&request.key)
        .bind(&request.operation)
        .bind(&request.record_id)
        .bind(request.version)
        .bind(payload)
        .bind(request.now)
        .execute(&mut *self.connection)
        .await
        .map_err(|_| db_error())?;
        Ok(())
    }
}

impl RunWriteStore for PgRunWriteStore<'_> {
    fn connection(&mut self) -> Option<&mut PgConnection> {
        Some(&mut *self.connection)
    }

    fn replay<'a>(
        &'a mut self,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        request_hash: &'a str,
    ) -> RunWriteFuture<'a, Option<Value>> {
        Box::pin(async move {
            if !self.connection.is_in_transaction() {
                return Err(db_error());
            }
            let row = sqlx::query(
                "SELECT operation,record_id,request_hash,result_json FROM command_receipts \
                 WHERE command_id=$1",
            )
            .bind(key)
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(|_| db_error())?;
            let Some(row) = row else {
                return Ok(None);
            };
            let stored_operation: String = row.try_get("operation").map_err(|_| db_error())?;
            let stored_record: String = row.try_get("record_id").map_err(|_| db_error())?;
            let stored_hash: String = row.try_get("request_hash").map_err(|_| db_error())?;
            if !receipt_matches(
                &stored_operation,
                &stored_record,
                &stored_hash,
                operation,
                record_id,
                request_hash,
            ) {
                return Err(idempotency_conflict());
            }
            let result_json: Option<String> =
                row.try_get("result_json").map_err(|_| db_error())?;
            let result_json = result_json.ok_or_else(db_error)?;
            Ok(Some(
                serde_json::from_str(&result_json).map_err(|_| db_error())?,
            ))
        })
    }

    fn finish<'a>(&'a mut self, request: &'a FinishRequest) -> RunWriteFuture<'a, ()> {
        Box::pin(async move {
            self.insert_receipt(request).await?;
            self.insert_audit(request).await?;
            self.insert_outbox(request).await?;
            Ok(())
        })
    }

    fn guard<'a>(
        &'a mut self,
        kind: &'a str,
        binds: Vec<Value>,
        fail: BusinessError,
    ) -> RunWriteFuture<'a, ()> {
        Box::pin(async move {
            let statement = guard_statement(kind).ok_or_else(unavailable)?;
            if statement.bind_count != binds.len() {
                return Err(unavailable());
            }
            if !self.connection.is_in_transaction() {
                return Err(db_error());
            }
            let sql = format!("SELECT {}", renumber(statement.condition));
            let query = bind_all(sqlx::query(AssertSqlSafe(sql)), binds);
            let held: bool = query
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| db_error())?
                .try_get(0)
                .map_err(|_| db_error())?;
            if held {
                Ok(())
            } else {
                Err(fail)
            }
        })
    }

    fn lock<'a>(&'a mut self, kind: &'a str, binds: Vec<Value>) -> RunWriteFuture<'a, ()> {
        Box::pin(async move {
            let statement = lock_statement(kind).ok_or_else(unavailable)?;
            if statement.bind_count != binds.len() {
                return Err(unavailable());
            }
            if !self.connection.is_in_transaction() {
                return Err(db_error());
            }
            let sql = renumber(statement.sql);
            let query = bind_all(sqlx::query(AssertSqlSafe(sql)), binds);
            query
                .fetch_all(&mut *self.connection)
                .await
                .map_err(|_| db_error())?;
            Ok(())
        })
    }

    fn statement<'a>(
        &'a mut self,
        kind: &'a str,
        binds: Vec<Value>,
    ) -> RunWriteFuture<'a, ()> {
        Box::pin(async move {
            let statement = statement(kind).ok_or_else(unavailable)?;
            if statement.bind_count != binds.len() {
                return Err(unavailable());
            }
            self.execute_sql(statement.sql, binds).await?;
            Ok(())
        })
    }

    fn adj_original_run<'a>(
        &'a mut self,
        run_id: &'a str,
        company_id: &'a str,
    ) -> RunWriteFuture<'a, Option<Value>> {
        Box::pin(async move {
            let row = self
                .read_one(
                    "people_payroll_rd_adj_original_run",
                    vec![Value::String(run_id.into()), Value::String(company_id.into())],
                )
                .await?;
            match row {
                None => Ok(None),
                Some(row) => {
                    let source = text_of(&row, "source")?;
                    Ok(Some(
                        serde_json::from_str(&source).map_err(|_| db_error())?,
                    ))
                }
            }
        })
    }

    fn adj_original_item<'a>(
        &'a mut self,
        item_id: &'a str,
        run_id: &'a str,
    ) -> RunWriteFuture<'a, Option<Value>> {
        Box::pin(async move {
            let row = self
                .read_one(
                    "people_payroll_rd_adj_original_item",
                    vec![Value::String(item_id.into()), Value::String(run_id.into())],
                )
                .await?;
            match row {
                None => Ok(None),
                Some(row) => {
                    let source = text_of(&row, "source")?;
                    Ok(Some(
                        serde_json::from_str(&source).map_err(|_| db_error())?,
                    ))
                }
            }
        })
    }

    fn adj_original_slips<'a>(
        &'a mut self,
        run_id: &'a str,
        item_id: &'a str,
    ) -> RunWriteFuture<'a, Vec<Value>> {
        Box::pin(async move {
            self.read_kind(
                "people_payroll_rd_adj_original_slips",
                vec![Value::String(run_id.into()), Value::String(item_id.into())],
            )
            .await
        })
    }

    fn adj_time_sources<'a>(
        &'a mut self,
        engagement_id: &'a str,
        company_id: &'a str,
        ids: &'a [String],
    ) -> RunWriteFuture<'a, Vec<TimeSourceRow>> {
        Box::pin(async move {
            let binds = vec![
                Value::String(engagement_id.into()),
                Value::String(company_id.into()),
                Value::Array(
                    ids.iter().map(|id| Value::String(id.clone())).collect(),
                ),
            ];
            let rows = self
                .read_kind("people_payroll_rd_adj_time_sources", binds)
                .await?;
            let mut out = Vec::with_capacity(rows.len());
            for row in &rows {
                out.push(TimeSourceRow {
                    id: text_of(row, "id")?,
                    version: i64_of(row, "version")?,
                    work_date: text_of(row, "work_date")?,
                    regular_hours: f64_of(row, "regular_hours")?,
                    overtime_hours: f64_of(row, "overtime_hours")?,
                    cost_assignment_id: opt_text(row, "cost_assignment_id"),
                    cost_branch_id: opt_text(row, "cost_branch_id"),
                    cost_department_id: opt_text(row, "cost_department_id"),
                });
            }
            Ok(out)
        })
    }

    fn adj_edit_row<'a>(
        &'a mut self,
        run_id: &'a str,
        company_id: &'a str,
    ) -> RunWriteFuture<'a, Option<EditRow>> {
        Box::pin(async move {
            let row = self
                .read_one(
                    "people_payroll_rd_adj_edit_row",
                    vec![Value::String(run_id.into()), Value::String(company_id.into())],
                )
                .await?;
            row.map(|row| {
                Ok(EditRow {
                    version: i64_of(&row, "version")?,
                    status: text_of(&row, "status")?,
                    submitted_by: opt_text(&row, "submitted_by"),
                    preparer: text_of(&row, "preparer")?,
                    source_snapshot_json: text_of(&row, "source_snapshot_json")?,
                    source_revision: i64_of(&row, "source_revision")?,
                    pay_date: text_of(&row, "pay_date")?,
                })
            })
            .transpose()
        })
    }

    fn country_pack<'a>(&'a mut self, pack_id: &'a str) -> RunWriteFuture<'a, Option<PackRow>> {
        Box::pin(async move {
            let rows = self
                .read_rows(
                    SQL_THAI_COUNTRY_PACK,
                    vec![Value::String(pack_id.into())],
                )
                .await?;
            rows.into_iter()
                .next()
                .map(|row| {
                    Ok(PackRow {
                        id: text_of(&row, "id")?,
                        status: text_of(&row, "status")?,
                        rules_json: text_of(&row, "rules_json")?,
                        country_code: text_of(&row, "country_code")?,
                        version: text_of(&row, "version")?,
                        adapter_id: text_of(&row, "adapter_id")?,
                        source_digest: text_of(&row, "source_digest")?,
                        record_version: i64_of(&row, "record_version")?,
                    })
                })
                .transpose()
        })
    }

    fn pay_group<'a>(
        &'a mut self,
        pay_group_id: &'a str,
        company_id: &'a str,
    ) -> RunWriteFuture<'a, Option<PayGroupFact>> {
        Box::pin(async move {
            let rows = self
                .read_rows(
                    SQL_THAI_PAY_GROUP,
                    vec![
                        Value::String(pay_group_id.into()),
                        Value::String(company_id.into()),
                    ],
                )
                .await?;
            rows.into_iter()
                .next()
                .map(|row| {
                    Ok(PayGroupFact {
                        country_code: text_of(&row, "country_code")?,
                        currency: text_of(&row, "currency")?,
                        frequency: text_of(&row, "frequency")?,
                    })
                })
                .transpose()
        })
    }

    fn correction_run<'a>(
        &'a mut self,
        run_id: &'a str,
        company_id: &'a str,
    ) -> RunWriteFuture<'a, Option<CorrectionRunRow>> {
        Box::pin(async move {
            let row = self
                .read_one(
                    "people_payroll_rd_payroll_correction_run",
                    vec![Value::String(run_id.into()), Value::String(company_id.into())],
                )
                .await?;
            row.map(|row| {
                Ok(CorrectionRunRow {
                    status: text_of(&row, "status")?,
                    version: i64_of(&row, "version")?,
                    revision: i64_of(&row, "revision")?,
                    input_digest: opt_text(&row, "input_digest"),
                    totals_json: text_of(&row, "totals_json")?,
                })
            })
            .transpose()
        })
    }

    fn correction_detail<'a>(
        &'a mut self,
        correction_id: &'a str,
        company_id: &'a str,
    ) -> RunWriteFuture<'a, Option<CorrectionDetailRow>> {
        Box::pin(async move {
            let row = self
                .read_one(
                    "people_payroll_rd_payroll_correction_detail",
                    vec![
                        Value::String(correction_id.into()),
                        Value::String(company_id.into()),
                    ],
                )
                .await?;
            row.map(|row| {
                Ok(CorrectionDetailRow {
                    status: text_of(&row, "status")?,
                    version: i64_of(&row, "version")?,
                    requested_by: opt_text(&row, "requested_by"),
                    run_id: opt_text(&row, "run_id"),
                    run_version: opt_i64(&row, "run_version"),
                    run_revision: opt_i64(&row, "run_revision"),
                    input_digest: opt_text(&row, "input_digest"),
                    run_status: opt_text(&row, "run_status"),
                    current_run_version: opt_i64(&row, "current_run_version"),
                    current_run_revision: opt_i64(&row, "current_run_revision"),
                    current_input_digest: opt_text(&row, "current_input_digest"),
                })
            })
            .transpose()
        })
    }

    fn submit_run<'a>(
        &'a mut self,
        run_id: &'a str,
        company_id: &'a str,
    ) -> RunWriteFuture<'a, Option<SubmitRunRow>> {
        Box::pin(async move {
            let row = self
                .read_one(
                    "people_payroll_rd_payroll_submit_review_run",
                    vec![Value::String(run_id.into()), Value::String(company_id.into())],
                )
                .await?;
            row.map(|row| {
                Ok(SubmitRunRow {
                    status: text_of(&row, "status")?,
                    version: i64_of(&row, "version")?,
                    input_digest: opt_text(&row, "input_digest"),
                })
            })
            .transpose()
        })
    }

    fn source_guards_run<'a>(
        &'a mut self,
        run_id: &'a str,
    ) -> RunWriteFuture<'a, Option<SourceGuardRun>> {
        Box::pin(async move {
            let row = self
                .read_one(
                    "people_payroll_rd_payroll_source_guards_run",
                    vec![Value::String(run_id.into())],
                )
                .await?;
            row.map(|row| {
                Ok(SourceGuardRun {
                    company_id: text_of(&row, "company_id")?,
                    pay_group_id: text_of(&row, "pay_group_id")?,
                    country_pack_id: opt_text(&row, "country_pack_id"),
                    pay_date: text_of(&row, "pay_date")?,
                    mode: text_of(&row, "mode")?,
                    period_start: text_of(&row, "period_start")?,
                    period_end: text_of(&row, "period_end")?,
                    currency: text_of(&row, "currency")?,
                    scope_engagement_id: opt_text(&row, "scope_engagement_id"),
                    adjustment_of_run_id: opt_text(&row, "adjustment_of_run_id"),
                })
            })
            .transpose()
        })
    }

    fn source_rows<'a>(&'a mut self, run_id: &'a str) -> RunWriteFuture<'a, Vec<Value>> {
        Box::pin(async move {
            self.read_kind(
                "people_payroll_rd_payroll_item_source_rows",
                vec![Value::String(run_id.into())],
            )
            .await
        })
    }

    fn export_run<'a>(
        &'a mut self,
        run_id: &'a str,
        company_id: &'a str,
    ) -> RunWriteFuture<'a, Option<ExportRunRow>> {
        Box::pin(async move {
            let row = self
                .read_one(
                    "people_payroll_rd_payroll_export_run",
                    vec![Value::String(run_id.into()), Value::String(company_id.into())],
                )
                .await?;
            row.map(|row| {
                Ok(ExportRunRow {
                    status: text_of(&row, "status")?,
                    revision: i64_of(&row, "revision")?,
                    input_digest: opt_text(&row, "input_digest"),
                    currency: text_of(&row, "currency")?,
                    period_start: text_of(&row, "period_start")?,
                    period_end: text_of(&row, "period_end")?,
                })
            })
            .transpose()
        })
    }

    fn export_existing<'a>(
        &'a mut self,
        run_id: &'a str,
        revision: i64,
    ) -> RunWriteFuture<'a, Option<String>> {
        Box::pin(async move {
            let row = self
                .read_one(
                    "people_payroll_rd_payroll_export_existing",
                    vec![Value::String(run_id.into()), Value::Number(revision.into())],
                )
                .await?;
            row.map(|row| text_of(&row, "checksum_sha256")).transpose()
        })
    }

    fn export_items<'a>(
        &'a mut self,
        run_id: &'a str,
    ) -> RunWriteFuture<'a, Vec<ExportItemRow>> {
        Box::pin(async move {
            let rows = self
                .read_kind(
                    "people_payroll_rd_payroll_review_items",
                    vec![Value::String(run_id.into())],
                )
                .await?;
            let mut out = Vec::with_capacity(rows.len());
            for row in &rows {
                out.push(ExportItemRow {
                    legal_name: text_of(row, "legal_name")?,
                    worker_type: text_of(row, "worker_type")?,
                    gross_minor: i64_of(row, "gross_minor")?,
                    deductions_minor: i64_of(row, "deductions_minor")?,
                    employer_cost_minor: i64_of(row, "employer_cost_minor")?,
                    net_minor: i64_of(row, "net_minor")?,
                    currency: text_of(row, "currency")?,
                    input_snapshot_json: text_of(row, "input_snapshot_json")?,
                });
            }
            Ok(out)
        })
    }

    fn post_run<'a>(
        &'a mut self,
        run_id: &'a str,
        company_id: &'a str,
    ) -> RunWriteFuture<'a, Option<PostRunRow>> {
        Box::pin(async move {
            let row = self
                .read_one(
                    "people_payroll_rd_payroll_post_run",
                    vec![Value::String(run_id.into()), Value::String(company_id.into())],
                )
                .await?;
            row.map(|row| {
                Ok(PostRunRow {
                    pay_group_id: text_of(&row, "pay_group_id")?,
                    period_end: text_of(&row, "period_end")?,
                })
            })
            .transpose()
        })
    }

    fn approved_mapping<'a>(
        &'a mut self,
        company_id: &'a str,
        pay_group_id: &'a str,
        mapping_id: Option<&'a str>,
    ) -> RunWriteFuture<'a, Option<MappingRow>> {
        Box::pin(async move {
            let row = match mapping_id {
                Some(id) => {
                    self.read_one(
                        "people_payroll_rd_payroll_account_mapping_approved_id",
                        vec![
                            Value::String(company_id.into()),
                            Value::String(pay_group_id.into()),
                            Value::String(id.into()),
                        ],
                    )
                    .await?
                }
                None => {
                    self.read_one(
                        "people_payroll_rd_payroll_account_mapping_approved",
                        vec![
                            Value::String(company_id.into()),
                            Value::String(pay_group_id.into()),
                        ],
                    )
                    .await?
                }
            };
            row.map(|row| {
                Ok(MappingRow {
                    id: text_of(&row, "id")?,
                    chart_id: text_of(&row, "chart_id")?,
                    accounts_json: text_of(&row, "accounts_json")?,
                    version: i64_of(&row, "version")?,
                })
            })
            .transpose()
        })
    }

    fn periods<'a>(
        &'a mut self,
        company_id: &'a str,
        date: &'a str,
        date2: &'a str,
    ) -> RunWriteFuture<'a, Vec<PeriodRow>> {
        Box::pin(async move {
            let rows = self
                .read_rows(
                    SQL_POST_PERIODS,
                    vec![
                        Value::String(company_id.into()),
                        Value::String(date.into()),
                        Value::String(date2.into()),
                    ],
                )
                .await?;
            let mut out = Vec::with_capacity(rows.len());
            for row in &rows {
                out.push(PeriodRow {
                    id: text_of(row, "id")?,
                    start_date: text_of(row, "start_date")?,
                });
            }
            Ok(out)
        })
    }

    fn next_periods<'a>(
        &'a mut self,
        company_id: &'a str,
        from_date: &'a str,
    ) -> RunWriteFuture<'a, Vec<PeriodRow>> {
        Box::pin(async move {
            let rows = self
                .read_rows(
                    SQL_POST_NEXT,
                    vec![
                        Value::String(company_id.into()),
                        Value::String(from_date.into()),
                    ],
                )
                .await?;
            let mut out = Vec::with_capacity(rows.len());
            for row in &rows {
                out.push(PeriodRow {
                    id: text_of(row, "id")?,
                    start_date: text_of(row, "start_date")?,
                });
            }
            Ok(out)
        })
    }

    fn accrual_run<'a>(
        &'a mut self,
        run_id: &'a str,
        company_id: &'a str,
    ) -> RunWriteFuture<'a, Option<AccrualRunRow>> {
        Box::pin(async move {
            let row = self
                .read_one(
                    "people_payroll_rd_payroll_accrual_run",
                    vec![Value::String(run_id.into()), Value::String(company_id.into())],
                )
                .await?;
            row.map(|row| {
                Ok(AccrualRunRow {
                    status: text_of(&row, "status")?,
                    version: i64_of(&row, "version")?,
                    item_count: i64_of(&row, "item_count")?,
                    invalid_items: i64_of(&row, "invalid_items")?,
                    period_start: text_of(&row, "period_start")?,
                    period_end: text_of(&row, "period_end")?,
                    currency: text_of(&row, "currency")?,
                    totals_json: text_of(&row, "totals_json")?,
                })
            })
            .transpose()
        })
    }

    fn accrual_items<'a>(
        &'a mut self,
        run_id: &'a str,
    ) -> RunWriteFuture<'a, Vec<AccrualItemRow>> {
        Box::pin(async move {
            let rows = self
                .read_kind(
                    "people_payroll_rd_payroll_accrual_items",
                    vec![Value::String(run_id.into())],
                )
                .await?;
            let mut out = Vec::with_capacity(rows.len());
            for row in rows {
                let worker_type = text_of(&row, "worker_type")?;
                out.push(AccrualItemRow {
                    worker_type,
                    document: row,
                });
            }
            Ok(out)
        })
    }

    fn accrual_valid<'a>(
        &'a mut self,
        company_id: &'a str,
        chart_id: &'a str,
        ids_json: &'a str,
    ) -> RunWriteFuture<'a, Vec<ValidAccountRow>> {
        Box::pin(async move {
            let rows = self
                .read_rows(
                    SQL_ACCRUAL_ACCOUNTS,
                    vec![
                        Value::String(company_id.into()),
                        Value::String(chart_id.into()),
                        Value::String(ids_json.into()),
                    ],
                )
                .await?;
            let mut out = Vec::with_capacity(rows.len());
            for row in &rows {
                out.push(ValidAccountRow {
                    id: text_of(row, "id")?,
                    category: text_of(row, "category")?,
                    currency: text_of(row, "currency")?,
                });
            }
            Ok(out)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_kinds_resolve_with_binds() {
        for kind in READ_KINDS {
            let statement = read_statement(kind).expect("read kind");
            assert_eq!(statement.kind, *kind);
        }
        for kind in GUARD_KINDS {
            assert!(guard_statement(kind).is_some(), "{kind}");
        }
        for kind in LOCK_KINDS {
            assert!(lock_statement(kind).is_some(), "{kind}");
        }
        for kind in STATEMENT_KINDS {
            assert!(statement(kind).is_some(), "{kind}");
        }
    }

    #[test]
    fn replay_requires_bound_operation_record_and_hash() {
        let generated = "payrun-adjustment-replay-key-01";
        assert!(receipt_matches(
            "people.payroll.adjustment.create",
            generated,
            "hash-a",
            "people.payroll.adjustment.create",
            generated,
            "hash-a",
        ));
        assert!(!receipt_matches(
            "people.payroll.adjustment.create",
            generated,
            "hash-a",
            "people.payroll.correction.request",
            generated,
            "hash-a",
        ));
        assert!(!receipt_matches(
            "people.payroll.adjustment.create",
            generated,
            "hash-a",
            "people.payroll.adjustment.create",
            "payrun-adjustment-other-key-02",
            "hash-a",
        ));
        assert!(!receipt_matches(
            "people.payroll.submit-review",
            "run-1",
            "hash-a",
            "people.payroll.submit-review",
            "run-1",
            "hash-b",
        ));
        assert_eq!(idempotency_conflict().code, "IDEMPOTENCY_CONFLICT");
    }

    #[test]
    fn renumber_skips_literals() {
        assert_eq!(
            renumber("SELECT * FROM t WHERE a=? AND b='?' AND c=?::date"),
            "SELECT * FROM t WHERE a=$1 AND b='?' AND c=$2::date"
        );
    }
}
