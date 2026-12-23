//! sqlx execution for the payroll recovery writes: owner reads
//! (recovery row, posted original run/item/slips, request
//! employee/paid, consent name, recognize mapping, THB chart,
//! IAM current-grant read) and one-transaction staged commits
//! (feature steps, current-grant guard, advisory/row locks,
//! source-bound/first-period/own-consent/review/recognition/
//! mapping guards, recovery/event/money/journal/advance writes),
//! each closing with the workflow ledger like the landed
//! lifecycle-writes slice. Guard failures roll the unit back and
//! surface the mapped domain error (see lane report).

use super::application::{
    ConsentCommit, RecognizeCommit, RecoveryFuture, RecoveryReads, RecoveryUnit, RequestPlan,
    ReviewCommit,
};
use super::domain::{
    Bind, ConsentResult, EmployeeRow, MappingRow, OP_CONSENT, OP_RECOGNIZE, OP_REQUEST, OP_REVIEW,
    OriginRow, POLICY_JSON, PaidRow, RecognizeResult, RecoveryActor, RecoveryRow, RequestInput,
    RequestResult, ReviewResult, SlipRow,
    Stmt, consent_input_json, grant_revoked, invalid, period_offset, recognize_input_json,
    recovery_changed, request_event_json, request_hash, review_input_json, sha256_hex, unavailable,
    valid_commit_key, valid_id,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::Row;

/// `people_payroll_rd_recovery_row` (retained `SELECT *`; consumed
/// columns projected, json-ish columns cast to text).
pub const SQL_RECOVERY_ROW: &str = "SELECT status,version,employee_user_id,person_id,engagement_id,requested_by,reviewed_by,amount_minor,installment_count,first_deduction_period,reason,source_ref,original_run_id,original_item_id,source_snapshot_json::text source_snapshot_json,source_digest,policy_json::text policy_json,policy_digest,consent_at,consent_sha256,journal_id,legal_basis_ref FROM hr_payroll_recoveries WHERE id=$1 AND company_id=$2";
/// `people_payroll_rd_adj_original_run`.
pub const SQL_ORIGINAL_RUN: &str = "SELECT to_jsonb(r)::text source FROM hr_payroll_runs r WHERE id=$1 AND company_id=$2 AND status='posted' AND mode='production' AND adjustment_of_run_id IS NULL";
/// `people_payroll_rd_adj_original_item`.
pub const SQL_ORIGINAL_ITEM: &str = "SELECT to_jsonb(i)::text source FROM hr_payroll_items i WHERE id=$1 AND run_id=$2 AND status='posted'";
/// `people_payroll_rd_adj_original_slips`.
pub const SQL_ORIGINAL_SLIPS: &str = "SELECT id,source_digest,export_sha256 FROM hr_issued_payslips WHERE run_id=$1 AND item_id=$2 ORDER BY id";
/// `people_payroll_rd_recovery_request_employee`.
pub const SQL_REQUEST_EMPLOYEE: &str = "SELECT e.person_id,p.user_id,p.legal_name FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id WHERE e.id=$1 AND e.company_id=$2 AND e.status='active' AND p.status='active' AND p.user_id IS NOT NULL";
/// `people_payroll_rd_recovery_request_paid` (settled_at as text).
pub const SQL_REQUEST_PAID: &str = "SELECT b.id batch_id,s.id settlement_id,s.journal_id,i.reference,i.amount_minor,i.settled_at::text settled_at FROM hr_payment_batches b JOIN hr_payment_batch_items i ON i.batch_id=b.id JOIN hr_payroll_payment_settlements s ON s.batch_id=b.id AND s.batch_item_id=i.id WHERE b.company_id=$1 AND b.source_type='payroll' AND b.source_id=$2 AND b.status='settled' AND i.person_id=$3 AND i.status='settled' ORDER BY s.id";
/// `people_payroll_rd_recovery_consent_name`.
pub const SQL_CONSENT_NAME: &str = "SELECT legal_name FROM hr_people WHERE id=$1 AND company_id=$2 AND user_id=$3 AND status='active' AND merged_into_id IS NULL";
/// `people_payroll_rd_recovery_recognize_mapping`.
pub const SQL_RECOGNIZE_MAPPING: &str = "SELECT id,version,chart_id,accounts_json::text accounts_json FROM hr_payroll_account_mappings WHERE company_id=$1 AND pay_group_id=$2 AND status='approved' ORDER BY created_at DESC LIMIT 1";
/// `finance_rd_payroll_recovery_chart`.
pub const SQL_CHART: &str =
    "SELECT base_currency FROM finance_charts WHERE id=$1 AND company_id=$2 AND status='active'";
/// IAM `pc_payroll_recovery_grant` read.
pub const SQL_GRANT_READ: &str = "SELECT 1 WHERE EXISTS(SELECT 1 FROM assignments a WHERE a.id=$1 AND a.company_id=$2 AND a.user_id=$3 AND a.role=$4 AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,$5))";
/// IAM `pc_payroll_recovery_grant_guard` condition.
pub const GUARD_GRANT: &str = "EXISTS(SELECT 1 FROM assignments a WHERE a.id=$1 AND a.company_id=$2 AND a.user_id=$3 AND a.role=$4 AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,$5))";
pub const SQL_REPLAY: &str =
    "SELECT operation,actor_id,record_id,authority_json::text authority_json,request_hash,result_json FROM command_receipts WHERE command_id=$1";
/// Guard `pp_guard_recovery_source_bound`.
pub const GUARD_SOURCE_BOUND: &str = "$1+(SELECT COALESCE(SUM(amount_minor),0) FROM hr_payroll_recoveries WHERE original_item_id=$2 AND status NOT IN ('declined','rejected','cancelled'))<=(SELECT net_minor FROM hr_payroll_items WHERE id=$3 AND status='posted')";
/// Guard `pp_guard_recovery_first_period`.
pub const GUARD_FIRST_PERIOD: &str = "NOT EXISTS(SELECT 1 FROM hr_payroll_runs WHERE company_id=$1 AND pay_group_id=$2 AND adjustment_of_run_id IS NULL AND status='posted' AND period_start<=$3 AND period_end>=$4)";
/// Guard `pp_guard_recovery_own_consent`.
pub const GUARD_OWN_CONSENT: &str = "EXISTS(SELECT 1 FROM hr_payroll_recoveries WHERE id=$1 AND company_id=$2 AND version=$3 AND status='consent_pending' AND employee_user_id=$4)";
/// Guard `pp_guard_recovery_review_version`.
pub const GUARD_REVIEW_VERSION: &str = "EXISTS(SELECT 1 FROM hr_payroll_recoveries WHERE id=$1 AND company_id=$2 AND version=$3 AND status=$4)";
/// Guard `pp_guard_recovery_recognition_version`.
pub const GUARD_RECOGNITION_VERSION: &str = "EXISTS(SELECT 1 FROM hr_payroll_recoveries WHERE id=$1 AND company_id=$2 AND version=$3 AND status='approved' AND consent_sha256=$4)";
/// Guard `pp_guard_recovery_current_mapping`.
pub const GUARD_CURRENT_MAPPING: &str = "EXISTS(SELECT 1 FROM hr_payroll_account_mappings WHERE id=$1 AND company_id=$2 AND version=$3 AND status='approved')";
/// Lock `pp_lock_advisory`.
pub const SQL_LOCK_ADVISORY: &str = "SELECT pg_advisory_xact_lock(hashtextextended($1,0))";
/// Lock `pp_lock_recovery_row`.
pub const SQL_LOCK_ROW: &str = "SELECT id FROM hr_payroll_recoveries WHERE id=$1 FOR UPDATE";
/// `pp_payroll_recoveries_stmt_1` event insert (9 binds).
pub const SQL_EVENT: &str = "INSERT INTO hr_payroll_recovery_events(id,recovery_id,company_id,action,actor_id,recovery_version,evidence_json,command_id,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)";
/// `pp_payroll_recoveries_stmt_2` recovery insert (20 binds).
pub const SQL_INSERT: &str = "INSERT INTO hr_payroll_recoveries(id,company_id,original_run_id,original_item_id,engagement_id,person_id,employee_user_id,source_ref,source_snapshot_json,source_digest,policy_json,policy_digest,amount_minor,currency,installment_count,first_deduction_period,reason,evidence_ref,requested_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,'THB',$14,$15,$16,$17,$18,$19,$20)";
/// `pp_payroll_recoveries_stmt_3` consent update (7 binds).
pub const SQL_CONSENT_UPDATE: &str = "UPDATE hr_payroll_recoveries SET status=$1,version=version+1,consent_by=$2,consent_at=$3,consent_html=$4,consent_sha256=$5,updated_at=$6 WHERE id=$7";
/// `pp_payroll_recoveries_stmt_4` review update (5 binds).
pub const SQL_REVIEW_UPDATE: &str = "UPDATE hr_payroll_recoveries SET status=$1,version=version+1,reviewed_by=$2,legal_basis_ref=$3,updated_at=$4 WHERE id=$5";
/// `pp_payroll_recoveries_stmt_5` advance insert (15 binds).
pub const SQL_ADVANCE_INSERT: &str = "INSERT INTO hr_payroll_advances(id,company_id,engagement_id,person_id,status,version,amount_minor,installment_count,first_deduction_period,currency,reason,requested_by,approved_by,review_reason,created_at,reviewed_at,updated_at,recovery_id) VALUES($1,$2,$3,$4,'approved',2,$5,$6,$7,'THB',$8,$9,$10,$11,$12,$13,$14,$15)";
/// `pp_payroll_recoveries_stmt_6` recognize update (5 binds).
pub const SQL_RECOGNIZE_UPDATE: &str = "UPDATE hr_payroll_recoveries SET status='recognized',version=version+1,journal_id=$1,advance_id=$2,recognized_by=$3,updated_at=$4 WHERE id=$5";
/// `pp_payroll_recoveries_stmt_7` installment insert (8 binds).
pub const SQL_INSTALLMENT: &str = "INSERT INTO hr_payroll_advance_repayments(id,advance_id,company_id,sequence,due_period_start,due_period_end,amount_minor,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)";
/// Finance `money_snapshot_insert` (12 binds).
pub const SQL_MONEY_INSERT: &str = "INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)";

pub const ALL_STATEMENTS: [&str; 24] = [
    SQL_RECOVERY_ROW,
    SQL_ORIGINAL_RUN,
    SQL_ORIGINAL_ITEM,
    SQL_ORIGINAL_SLIPS,
    SQL_REQUEST_EMPLOYEE,
    SQL_REQUEST_PAID,
    SQL_CONSENT_NAME,
    SQL_RECOGNIZE_MAPPING,
    SQL_CHART,
    SQL_GRANT_READ,
    GUARD_GRANT,
    SQL_REPLAY,
    GUARD_SOURCE_BOUND,
    GUARD_FIRST_PERIOD,
    GUARD_OWN_CONSENT,
    GUARD_REVIEW_VERSION,
    GUARD_RECOGNITION_VERSION,
    GUARD_CURRENT_MAPPING,
    SQL_LOCK_ADVISORY,
    SQL_LOCK_ROW,
    SQL_EVENT,
    SQL_INSERT,
    SQL_CONSENT_UPDATE,
    SQL_REVIEW_UPDATE,
];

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
    row.try_get::<i64, _>(column).map_err(|_| unavailable())
}

fn optional_integer(
    row: &sqlx::postgres::PgRow,
    column: &str,
) -> Result<Option<i64>, BusinessError> {
    row.try_get::<Option<i64>, _>(column)
        .map_err(|_| unavailable())
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

fn conflict() -> BusinessError {
    err(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

fn prior_result<T: serde::de::DeserializeOwned>(
    stored_hash: &str,
    raw: Option<String>,
    expected: &str,
) -> Result<T, BusinessError> {
    if stored_hash != expected {
        return Err(conflict());
    }
    let text = raw.ok_or_else(unavailable)?;
    serde_json::from_str(&text).map_err(|_| unavailable())
}

fn recovery_row(row: &sqlx::postgres::PgRow) -> Result<RecoveryRow, BusinessError> {
    Ok(RecoveryRow {
        status: text(row, "status")?,
        version: integer(row, "version")?,
        employee_user_id: text(row, "employee_user_id")?,
        person_id: text(row, "person_id")?,
        engagement_id: text(row, "engagement_id")?,
        requested_by: text(row, "requested_by")?,
        reviewed_by: optional_text(row, "reviewed_by")?,
        amount_minor: integer(row, "amount_minor")?,
        installment_count: integer(row, "installment_count")?,
        first_deduction_period: text(row, "first_deduction_period")?,
        reason: text(row, "reason")?,
        source_ref: text(row, "source_ref")?,
        original_run_id: text(row, "original_run_id")?,
        original_item_id: text(row, "original_item_id")?,
        source_snapshot_json: text(row, "source_snapshot_json")?,
        source_digest: text(row, "source_digest")?,
        policy_json: text(row, "policy_json")?,
        policy_digest: text(row, "policy_digest")?,
        consent_at: optional_integer(row, "consent_at")?,
        consent_sha256: optional_text(row, "consent_sha256")?,
        journal_id: optional_text(row, "journal_id")?,
        legal_basis_ref: optional_text(row, "legal_basis_ref")?,
    })
}

fn json_field<'a>(value: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    value.get(key)
}

/// One Pg store implementing the recovery reads and write units.
pub struct PgRecoveries {
    pool: DatabasePool,
}

impl PgRecoveries {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    fn unit(&self) -> PgUnitOfWork {
        PgUnitOfWork::new(self.pool.clone())
    }
}

impl RecoveryReads for PgRecoveries {
    fn recovery_row<'a>(
        &'a self,
        actor: &'a RecoveryActor,
        id: &'a str,
    ) -> RecoveryFuture<'a, Option<RecoveryRow>> {
        let company_id = actor.company_id.clone();
        let id = id.to_owned();
        Box::pin(async move {
            if !valid_id(&id) {
                return Ok(None);
            }
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_RECOVERY_ROW))
                .bind(&id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.as_ref().map(recovery_row).transpose()
        })
    }

    fn original_source<'a>(
        &'a self,
        actor: &'a RecoveryActor,
        run_id: &'a str,
        item_id: &'a str,
    ) -> RecoveryFuture<'a, OriginRow> {
        let company_id = actor.company_id.clone();
        let run_id = run_id.to_owned();
        let item_id = item_id.to_owned();
        Box::pin(async move {
            let source_not_found = || {
                err(
                    FailureKind::NotFound,
                    "PAYROLL_ADJUSTMENT_SOURCE_NOT_FOUND",
                    "Select a posted statutory employee item in this Company.",
                )
            };
            let run_row = sqlx::query(sqlx::AssertSqlSafe(SQL_ORIGINAL_RUN))
                .bind(&run_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?
                .ok_or_else(source_not_found)?;
            let item_row = sqlx::query(sqlx::AssertSqlSafe(SQL_ORIGINAL_ITEM))
                .bind(&item_id)
                .bind(&run_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?
                .ok_or_else(source_not_found)?;
            let run_json = text(&run_row, "source")?;
            let item_json = text(&item_row, "source")?;
            let slip_rows = sqlx::query(sqlx::AssertSqlSafe(SQL_ORIGINAL_SLIPS))
                .bind(&run_id)
                .bind(&item_id)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            if slip_rows.len() != 1 {
                return Err(err(
                    FailureKind::Conflict,
                    "PAYROLL_ADJUSTMENT_SLIP_REQUIRED",
                    "The original posted employee payslip must be retained before correction.",
                ));
            }
            let mut slips = Vec::with_capacity(slip_rows.len());
            for row in &slip_rows {
                slips.push(SlipRow {
                    id: text(row, "id")?,
                    source_digest: optional_text(row, "source_digest")?,
                    export_sha256: optional_text(row, "export_sha256")?,
                });
            }
            let run_value: serde_json::Value =
                serde_json::from_str(&run_json).map_err(|_| unavailable())?;
            let item_value: serde_json::Value =
                serde_json::from_str(&item_json).map_err(|_| unavailable())?;
            let str_field =
                |value: &serde_json::Value, key: &str| -> Result<String, BusinessError> {
                    json_field(value, key)
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned)
                        .ok_or_else(unavailable)
                };
            let i64_field = |value: &serde_json::Value, key: &str| -> Result<i64, BusinessError> {
                json_field(value, key)
                    .and_then(serde_json::Value::as_i64)
                    .ok_or_else(unavailable)
            };
            Ok(OriginRow {
                run_version: i64_field(&run_value, "version")?,
                run_period_end: str_field(&run_value, "period_end")?,
                run_pay_group_id: str_field(&run_value, "pay_group_id")?,
                run_json,
                item_json,
                item_engagement_id: str_field(&item_value, "engagement_id")?,
                item_net_minor: i64_field(&item_value, "net_minor")?,
                slips,
            })
        })
    }

    fn request_employee<'a>(
        &'a self,
        actor: &'a RecoveryActor,
        engagement_id: &'a str,
    ) -> RecoveryFuture<'a, Option<EmployeeRow>> {
        let company_id = actor.company_id.clone();
        let engagement_id = engagement_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_REQUEST_EMPLOYEE))
                .bind(&engagement_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(EmployeeRow {
                    person_id: text(row, "person_id")?,
                    user_id: text(row, "user_id")?,
                    legal_name: text(row, "legal_name")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn request_paid<'a>(
        &'a self,
        actor: &'a RecoveryActor,
        run_id: &'a str,
        person_id: &'a str,
    ) -> RecoveryFuture<'a, Vec<PaidRow>> {
        let company_id = actor.company_id.clone();
        let run_id = run_id.to_owned();
        let person_id = person_id.to_owned();
        Box::pin(async move {
            let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_REQUEST_PAID))
                .bind(&company_id)
                .bind(&run_id)
                .bind(&person_id)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let mut paid = Vec::with_capacity(rows.len());
            for row in &rows {
                paid.push(PaidRow {
                    batch_id: text(row, "batch_id")?,
                    settlement_id: text(row, "settlement_id")?,
                    journal_id: optional_text(row, "journal_id")?,
                    reference: optional_text(row, "reference")?,
                    amount_minor: integer(row, "amount_minor")?,
                    settled_at: optional_text(row, "settled_at")?,
                });
            }
            Ok(paid)
        })
    }

    fn consent_name<'a>(
        &'a self,
        actor: &'a RecoveryActor,
        person_id: &'a str,
    ) -> RecoveryFuture<'a, Option<String>> {
        let company_id = actor.company_id.clone();
        let user_id = actor.user_id.clone();
        let person_id = person_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_CONSENT_NAME))
                .bind(&person_id)
                .bind(&company_id)
                .bind(&user_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(text(row, "legal_name")?)),
                None => Ok(None),
            }
        })
    }

    fn recognize_mapping<'a>(
        &'a self,
        actor: &'a RecoveryActor,
        pay_group_id: &'a str,
    ) -> RecoveryFuture<'a, Option<MappingRow>> {
        let company_id = actor.company_id.clone();
        let pay_group_id = pay_group_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_RECOGNIZE_MAPPING))
                .bind(&company_id)
                .bind(&pay_group_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(MappingRow {
                    id: text(row, "id")?,
                    version: integer(row, "version")?,
                    chart_id: text(row, "chart_id")?,
                    accounts_json: text(row, "accounts_json")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn chart_currency<'a>(
        &'a self,
        actor: &'a RecoveryActor,
        chart_id: &'a str,
    ) -> RecoveryFuture<'a, Option<String>> {
        let company_id = actor.company_id.clone();
        let chart_id = chart_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_CHART))
                .bind(&chart_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.as_ref()
                .map(|row| text(row, "base_currency"))
                .transpose()
        })
    }

    fn current_permission<'a>(
        &'a self,
        actor: &'a RecoveryActor,
        permission: &'a str,
    ) -> RecoveryFuture<'a, bool> {
        let actor = actor.clone();
        let permission = permission.to_owned();
        Box::pin(async move {
            let found: Option<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(SQL_GRANT_READ))
                .bind(&actor.assignment_id)
                .bind(&actor.company_id)
                .bind(&actor.user_id)
                .bind(&actor.role)
                .bind(&permission)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(found.is_some())
        })
    }
}

async fn pg_date(
    connection: &mut sqlx::PgConnection,
    text: &str,
) -> Result<sqlx::types::time::Date, BusinessError> {
    let row = sqlx::query("SELECT $1::date AS d")
        .bind(text)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    row.try_get::<sqlx::types::time::Date, _>("d")
        .map_err(|_| unavailable())
}

type TxError = PgTransactionError<BusinessError>;

fn biz(error: BusinessError) -> TxError {
    PgTransactionError::Business(error)
}

fn map_tx(error: TxError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn key_gate(key: &str) -> Result<(), BusinessError> {
    if !valid_commit_key(key) {
        return Err(invalid(
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key for this action.",
        ));
    }
    Ok(())
}

fn receipt_context_ok(
    operation: Option<&str>,
    actor_id: Option<&str>,
    record_id: Option<&str>,
    authority_json: Option<&str>,
    expected_operation: &str,
    actor: &RecoveryActor,
    expected_record_id: &str,
) -> bool {
    if operation != Some(expected_operation)
        || actor_id != Some(actor.user_id.as_str())
        || record_id != Some(expected_record_id)
    {
        return false;
    }
    let Some(raw) = authority_json else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) else {
        return false;
    };
    value.get("companyId").and_then(serde_json::Value::as_str) == Some(actor.company_id.as_str())
        && value.get("userId").and_then(serde_json::Value::as_str)
            == Some(actor.user_id.as_str())
        && value.get("assignmentId").and_then(serde_json::Value::as_str)
            == Some(actor.assignment_id.as_str())
}

fn receipt_shape_ok(
    operation: Option<&str>,
    actor_id: Option<&str>,
    record_id: Option<&str>,
    authority_json: Option<&str>,
    expected_operation: &str,
    expected_record_id: Option<&str>,
) -> bool {
    let Some(actor) = actor_id.filter(|value| !value.is_empty()) else {
        return false;
    };
    let Some(record) = record_id.filter(|value| !value.is_empty()) else {
        return false;
    };
    if operation != Some(expected_operation) {
        return false;
    }
    if let Some(expected) = expected_record_id {
        if record != expected {
            return false;
        }
    }
    let Some(raw) = authority_json else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) else {
        return false;
    };
    let field = |key: &str| value.get(key).and_then(serde_json::Value::as_str);
    field("companyId").is_some_and(|item| !item.is_empty())
        && field("userId") == Some(actor)
        && field("assignmentId").is_some_and(|item| !item.is_empty())
}

async fn replay_in_tx<T: serde::de::DeserializeOwned>(
    connection: &mut sqlx::PgConnection,
    actor: &RecoveryActor,
    operation: &str,
    record_id: &str,
    key: &str,
    hash: &str,
) -> Result<Option<T>, TxError> {
    let prior = sqlx::query(sqlx::AssertSqlSafe(SQL_REPLAY))
        .bind(key)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    match &prior {
        Some(row) => {
            let stored_operation: Option<String> =
                row.try_get("operation").map_err(|_| biz(unavailable()))?;
            let stored_actor: Option<String> =
                row.try_get("actor_id").map_err(|_| biz(unavailable()))?;
            let stored_record: Option<String> =
                row.try_get("record_id").map_err(|_| biz(unavailable()))?;
            let stored_authority: Option<String> =
                row.try_get("authority_json").map_err(|_| biz(unavailable()))?;
            if !receipt_context_ok(
                stored_operation.as_deref(),
                stored_actor.as_deref(),
                stored_record.as_deref(),
                stored_authority.as_deref(),
                operation,
                actor,
                record_id,
            ) {
                return Err(biz(conflict()));
            }
            let stored: String = row
                .try_get("request_hash")
                .map_err(|_| biz(unavailable()))?;
            let raw: Option<String> = row.try_get("result_json").map_err(|_| biz(unavailable()))?;
            Ok(Some(prior_result(&stored, raw, hash).map_err(biz)?))
        }
        None => Ok(None),
    }
}

async fn replay_pool<T: serde::de::DeserializeOwned>(
    pool: &DatabasePool,
    key: &str,
    operation: &str,
    expected_record_id: Option<&str>,
    hash: &str,
) -> Result<Option<T>, BusinessError> {
    let row = sqlx::query(sqlx::AssertSqlSafe(SQL_REPLAY))
        .bind(key)
        .fetch_optional(pool.raw())
        .await
        .map_err(|_| unavailable())?;
    match &row {
        Some(row) => {
            let stored_operation: Option<String> =
                row.try_get("operation").map_err(|_| unavailable())?;
            let stored_actor: Option<String> =
                row.try_get("actor_id").map_err(|_| unavailable())?;
            let stored_record: Option<String> =
                row.try_get("record_id").map_err(|_| unavailable())?;
            let stored_authority: Option<String> =
                row.try_get("authority_json").map_err(|_| unavailable())?;
            if !receipt_shape_ok(
                stored_operation.as_deref(),
                stored_actor.as_deref(),
                stored_record.as_deref(),
                stored_authority.as_deref(),
                operation,
                expected_record_id,
            ) {
                return Err(conflict());
            }
            let stored: String = row.try_get("request_hash").map_err(|_| unavailable())?;
            let raw: Option<String> = row.try_get("result_json").map_err(|_| unavailable())?;
            Ok(Some(prior_result(&stored, raw, hash)?))
        }
        None => Ok(None),
    }
}

async fn exec_stmt(connection: &mut sqlx::PgConnection, stmt: &Stmt) -> Result<(), TxError> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(stmt.sql.as_str()));
    for bind in &stmt.binds {
        query = match bind {
            Bind::Text(value) => query.bind(value),
            Bind::OptText(value) => query.bind(value),
            Bind::I64(value) => query.bind(value),
            Bind::F64(value) => query.bind(value),
            Bind::Bool(value) => query.bind(value),
            Bind::Null => query.bind(Option::<String>::None),
        };
    }
    query
        .execute(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    Ok(())
}

async fn grant_guard(
    connection: &mut sqlx::PgConnection,
    actor: &RecoveryActor,
    permission: &str,
) -> Result<(), TxError> {
    let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT ({GUARD_GRANT})")))
        .bind(&actor.assignment_id)
        .bind(&actor.company_id)
        .bind(&actor.user_id)
        .bind(&actor.role)
        .bind(permission)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    if !ok {
        return Err(biz(grant_revoked()));
    }
    Ok(())
}

async fn advisory_lock(connection: &mut sqlx::PgConnection, name: &str) -> Result<(), TxError> {
    sqlx::query(sqlx::AssertSqlSafe(SQL_LOCK_ADVISORY))
        .bind(name)
        .execute(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    Ok(())
}

struct EventStmt<'a> {
    key: &'a str,
    recovery_id: &'a str,
    version: i64,
    action: &'a str,
    evidence_json: &'a str,
    now_ms: i64,
}

async fn event_stmt(
    connection: &mut sqlx::PgConnection,
    actor: &RecoveryActor,
    event: &EventStmt<'_>,
) -> Result<(), TxError> {
    let &EventStmt {
        key,
        recovery_id,
        version,
        action,
        evidence_json,
        now_ms,
    } = event;
    sqlx::query(sqlx::AssertSqlSafe(SQL_EVENT))
        .bind(format!("payroll-recovery-event-{key}"))
        .bind(recovery_id)
        .bind(&actor.company_id)
        .bind(action)
        .bind(&actor.user_id)
        .bind(version)
        .bind(evidence_json)
        .bind(key)
        .bind(now_ms)
        .execute(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    Ok(())
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn request_command_json(run_id: &str, input: &RequestInput) -> String {
    format!(
        "{{\"runId\":{},\"expectedVersion\":{},\"originalItemId\":{},\"sourceRef\":{},\"amountMinor\":{},\"installmentCount\":{},\"firstDeductionPeriod\":{},\"reason\":{},\"evidenceRef\":{}}}",
        json_string(run_id),
        input.expected_version,
        json_string(&input.original_item_id),
        json_string(&input.source_ref),
        input.amount_minor,
        input.installment_count,
        json_string(&input.first_deduction_period),
        json_string(&input.reason),
        json_string(&input.evidence_ref),
    )
}

impl RecoveryUnit for PgRecoveries {
    fn replay_request<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> RecoveryFuture<'a, Option<RequestResult>> {
        let key = key.to_owned();
        let record_id = format!("payroll-recovery-{key}");
        let hash = hash.to_owned();
        Box::pin(async move {
            replay_pool(&self.pool, &key, OP_REQUEST, Some(&record_id), &hash).await
        })
    }

    fn replay_consent<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> RecoveryFuture<'a, Option<ConsentResult>> {
        let key = key.to_owned();
        let hash = hash.to_owned();
        Box::pin(async move { replay_pool(&self.pool, &key, OP_CONSENT, None, &hash).await })
    }

    fn replay_review<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> RecoveryFuture<'a, Option<ReviewResult>> {
        let key = key.to_owned();
        let hash = hash.to_owned();
        Box::pin(async move { replay_pool(&self.pool, &key, OP_REVIEW, None, &hash).await })
    }

    fn replay_recognize<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> RecoveryFuture<'a, Option<RecognizeResult>> {
        let key = key.to_owned();
        let hash = hash.to_owned();
        Box::pin(async move { replay_pool(&self.pool, &key, OP_RECOGNIZE, None, &hash).await })
    }

    fn commit_request<'a>(
        &'a self,
        actor: &'a RecoveryActor,
        run_id: &'a str,
        input: &'a RequestInput,
        plan: &'a RequestPlan,
        key: &'a str,
        now_ms: i64,
    ) -> RecoveryFuture<'a, RequestResult> {
        let actor = actor.clone();
        let run_id = run_id.to_owned();
        let input = input.clone();
        let plan = plan.clone();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let id = format!("payroll-recovery-{key}");
            let hash = request_hash(
                &actor,
                OP_REQUEST,
                &id,
                &request_command_json(&run_id, &input),
            );
            let result = RequestResult {
                id: id.clone(),
                status: "consent_pending".to_owned(),
                version: 1,
                run_id: run_id.clone(),
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let run_id = run_id.clone();
                let input = input.clone();
                let plan = plan.clone();
                let key = key.clone();
                let id = id.clone();
                let hash = hash.clone();
                let result = result.clone();
                Box::pin(async move {
                    if let Some(prior) =
                        replay_in_tx::<RequestResult>(
                            &mut *connection,
                            &actor,
                            OP_REQUEST,
                            &id,
                            &key,
                            &hash,
                        )
                        .await?
                    {
                        return Ok(prior);
                    }
                    for stmt in &plan.feature_steps {
                        exec_stmt(&mut *connection, stmt).await?;
                    }
                    grant_guard(&mut *connection, &actor, "payroll.prepare").await?;
                    advisory_lock(
                        &mut *connection,
                        &format!("payroll-recovery:{}", input.original_item_id),
                    )
                    .await?;
                    let bound: Option<bool> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_SOURCE_BOUND})"
                    )))
                    .bind(input.amount_minor)
                    .bind(&input.original_item_id)
                    .bind(&input.original_item_id)
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if bound != Some(true) {
                        return Err(biz(err(
                            FailureKind::Conflict,
                            "PAYROLL_RECOVERY_PAID_SOURCE_REQUIRED",
                            "A fully paid original employee item and active employee agreement are required.",
                        )));
                    }
                    let origin: serde_json::Value = serde_json::from_str(&plan.source_json)
                        .map_err(|_| biz(unavailable()))?;
                    let pay_group_id = origin
                        .get("run")
                        .and_then(|run| run.get("pay_group_id"))
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let engagement_id = origin
                        .get("item")
                        .and_then(|item| item.get("engagement_id"))
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let first_ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_FIRST_PERIOD})"
                    )))
                    .bind(&actor.company_id)
                    .bind(&pay_group_id)
                    .bind(&input.first_deduction_period)
                    .bind(&input.first_deduction_period)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !first_ok {
                        return Err(biz(err(
                            FailureKind::Conflict,
                            "PAYROLL_RECOVERY_SCHEDULE_CHANGED",
                            "Recovery must start in a later work period with no posted payroll run covering the first deduction period.",
                        )));
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_INSERT))
                        .bind(&id)
                        .bind(&actor.company_id)
                        .bind(&run_id)
                        .bind(&input.original_item_id)
                        .bind(&engagement_id)
                        .bind(&plan.employee.person_id)
                        .bind(&plan.employee.user_id)
                        .bind(&input.source_ref)
                        .bind(&plan.source_json)
                        .bind(sha256_hex(&plan.source_json))
                        .bind(POLICY_JSON)
                        .bind(sha256_hex(POLICY_JSON))
                        .bind(input.amount_minor)
                        .bind(input.installment_count)
                        .bind(&input.first_deduction_period)
                        .bind(&input.reason)
                        .bind(&input.evidence_ref)
                        .bind(&actor.user_id)
                        .bind(now_ms)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let money_date = pg_date(connection, &super::domain::date_of_ms(now_ms))
                        .await
                        .map_err(biz)?;
                    let amount_units: i64 = plan
                        .money
                        .amount_units
                        .parse()
                        .map_err(|_| biz(unavailable()))?;
                    let usd_units: i64 = plan
                        .money
                        .usd_units
                        .parse()
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_MONEY_INSERT))
                        .bind(&actor.company_id)
                        .bind("payroll_recovery")
                        .bind(&id)
                        .bind("requested_net_recovery")
                        .bind(money_date)
                        .bind("THB")
                        .bind(plan.money.currency_scale)
                        .bind(amount_units)
                        .bind(usd_units)
                        .bind(&plan.money.rate_id)
                        .bind(plan.money.used_latest_fallback)
                        .bind(plan.money.captured_at)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    event_stmt(
                        &mut *connection,
                        &actor,
                        &EventStmt {
                            key: &key,
                            recovery_id: &id,
                            version: 1,
                            action: "requested",
                            evidence_json: &request_event_json(&input),
                            now_ms,
                        },
                    )
                    .await?;
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        &LedgerInsert {
                            key: &key,
                            operation: OP_REQUEST,
                            record_type: "hr_payroll_recoveries",
                            audit_stem: "people-payroll-recovery",
                            record_id: &result.id,
                            version: result.version,
                            result: &result,
                            state: "consent_pending",
                            hash: &hash,
                            now_ms,
                        },
                    )
                    .await?;
                    Ok(result)
                })
            })
            .await
            .map_err(map_tx)
        })
    }

    fn commit_consent<'a>(
        &'a self,
        commit: &ConsentCommit<'a>,
    ) -> RecoveryFuture<'a, ConsentResult> {
        let &ConsentCommit {
            actor,
            id,
            input,
            html,
            checksum,
            key,
            now_ms,
        } = commit;
        let actor = actor.clone();
        let id = id.to_owned();
        let input = input.clone();
        let html = html.map(str::to_owned);
        let checksum = checksum.map(str::to_owned);
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = request_hash(&actor, OP_CONSENT, &id, &consent_input_json(&input));
            let status = if html.is_some() {
                "review_pending"
            } else {
                "declined"
            };
            let result = ConsentResult {
                id: id.clone(),
                status: status.to_owned(),
                version: input.expected_version + 1,
                agreement_checksum: checksum.clone(),
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let id = id.clone();
                let input = input.clone();
                let html = html.clone();
                let checksum = checksum.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                Box::pin(async move {
                    if let Some(prior) =
                        replay_in_tx::<ConsentResult>(
                            &mut *connection,
                            &actor,
                            OP_CONSENT,
                            &id,
                            &key,
                            &hash,
                        )
                        .await?
                    {
                        return Ok(prior);
                    }
                    grant_guard(&mut *connection, &actor, "self.requests").await?;
                    let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_OWN_CONSENT})"
                    )))
                    .bind(&id)
                    .bind(&actor.company_id)
                    .bind(input.expected_version)
                    .bind(&actor.user_id)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !ok {
                        return Err(biz(err(
                            FailureKind::NotFound,
                            "PAYROLL_RECOVERY_NOT_FOUND",
                            "Only the original employee may decide this specific recovery agreement.",
                        )));
                    }
                    let consented = input.action == "consent";
                    sqlx::query(sqlx::AssertSqlSafe(SQL_CONSENT_UPDATE))
                        .bind(status)
                        .bind(if consented { Some(actor.user_id.as_str()) } else { None })
                        .bind(if consented { Some(now_ms) } else { None })
                        .bind(&html)
                        .bind(&checksum)
                        .bind(now_ms)
                        .bind(&id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let evidence = format!(
                        "{{\"reason\":{},\"signedName\":{},\"checksum\":{}}}",
                        json_string(&input.reason),
                        json_string(&input.signed_name),
                        match &checksum {
                            Some(value) => json_string(value),
                            None => "null".to_owned(),
                        },
                    );
                    event_stmt(
                        &mut *connection,
                        &actor,
                        &EventStmt {
                            key: &key,
                            recovery_id: &id,
                            version: result.version,
                            action: &input.action.clone(),
                            evidence_json: &evidence,
                            now_ms,
                        },
                    )
                    .await?;
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        &LedgerInsert {
                            key: &key,
                            operation: OP_CONSENT,
                            record_type: "hr_payroll_recoveries",
                            audit_stem: "people-payroll-recovery",
                            record_id: &result.id,
                            version: result.version,
                            result: &result,
                            state: status,
                            hash: &hash,
                            now_ms,
                        },
                    )
                    .await?;
                    Ok(result)
                })
            })
            .await
            .map_err(map_tx)
        })
    }

    fn commit_review<'a>(
        &'a self,
        commit: &ReviewCommit<'a>,
    ) -> RecoveryFuture<'a, ReviewResult> {
        let &ReviewCommit {
            actor,
            id,
            input,
            permission,
            row_status,
            policy_digest,
            key,
            now_ms,
        } = commit;
        let actor = actor.clone();
        let id = id.to_owned();
        let input = input.clone();
        let permission = permission.to_owned();
        let row_status = row_status.to_owned();
        let policy_digest = policy_digest.to_owned();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = request_hash(&actor, OP_REVIEW, &id, &review_input_json(&input));
            let status = match input.action.as_str() {
                "approve" => "approved",
                "reject" => "rejected",
                _ => "cancelled",
            };
            let result = ReviewResult {
                id: id.clone(),
                status: status.to_owned(),
                version: input.expected_version + 1,
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let id = id.clone();
                let input = input.clone();
                let permission = permission.clone();
                let row_status = row_status.clone();
                let policy_digest = policy_digest.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                Box::pin(async move {
                    if let Some(prior) =
                        replay_in_tx::<ReviewResult>(
                            &mut *connection,
                            &actor,
                            OP_REVIEW,
                            &id,
                            &key,
                            &hash,
                        )
                        .await?
                    {
                        return Ok(prior);
                    }
                    grant_guard(&mut *connection, &actor, &permission).await?;
                    let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_REVIEW_VERSION})"
                    )))
                    .bind(&id)
                    .bind(&actor.company_id)
                    .bind(input.expected_version)
                    .bind(&row_status)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !ok {
                        return Err(biz(recovery_changed()));
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_REVIEW_UPDATE))
                        .bind(status)
                        .bind(if input.action == "cancel" {
                            None
                        } else {
                            Some(actor.user_id.as_str())
                        })
                        .bind(input.legal_basis_ref.as_deref())
                        .bind(now_ms)
                        .bind(&id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let evidence = format!(
                        "{{\"reason\":{},\"legalBasisRef\":{},\"policyDigest\":{}}}",
                        json_string(&input.reason),
                        match &input.legal_basis_ref {
                            Some(value) => json_string(value),
                            None => "null".to_owned(),
                        },
                        json_string(&policy_digest),
                    );
                    event_stmt(
                        &mut *connection,
                        &actor,
                        &EventStmt {
                            key: &key,
                            recovery_id: &id,
                            version: result.version,
                            action: &input.action.clone(),
                            evidence_json: &evidence,
                            now_ms,
                        },
                    )
                    .await?;
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        &LedgerInsert {
                            key: &key,
                            operation: OP_REVIEW,
                            record_type: "hr_payroll_recoveries",
                            audit_stem: "people-payroll-recovery",
                            record_id: &result.id,
                            version: result.version,
                            result: &result,
                            state: status,
                            hash: &hash,
                            now_ms,
                        },
                    )
                    .await?;
                    Ok(result)
                })
            })
            .await
            .map_err(map_tx)
        })
    }

    fn commit_recognize<'a>(
        &'a self,
        commit: &RecognizeCommit<'a>,
    ) -> RecoveryFuture<'a, RecognizeResult> {
        let &RecognizeCommit {
            actor,
            id,
            input,
            row,
            plan,
            key,
            now_ms,
        } = commit;
        let actor = actor.clone();
        let id = id.to_owned();
        let input = input.clone();
        let row = row.clone();
        let plan = plan.clone();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = request_hash(&actor, OP_RECOGNIZE, &id, &recognize_input_json(&input));
            let result = RecognizeResult {
                id: id.clone(),
                status: "recognized".to_owned(),
                version: input.expected_version + 1,
                journal_id: plan.journal_id.clone(),
                advance_id: plan.advance_id.clone(),
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let id = id.clone();
                let input = input.clone();
                let row = row.clone();
                let plan = plan.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                Box::pin(async move {
                    if let Some(prior) =
                        replay_in_tx::<RecognizeResult>(
                            &mut *connection,
                            &actor,
                            OP_RECOGNIZE,
                            &id,
                            &key,
                            &hash,
                        )
                        .await?
                    {
                        return Ok(prior);
                    }
                    grant_guard(&mut *connection, &actor, "finance.approve").await?;
                    advisory_lock(
                        &mut *connection,
                        &format!(
                            "thai-payroll-ytd:{}:{}:{}",
                            actor.company_id,
                            row.engagement_id,
                            row.first_deduction_period.get(0..4).unwrap_or("")
                        ),
                    )
                    .await?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_LOCK_ROW))
                        .bind(&id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_RECOGNITION_VERSION})"
                    )))
                    .bind(&id)
                    .bind(&actor.company_id)
                    .bind(input.expected_version)
                    .bind(row.consent_sha256.as_deref())
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !ok {
                        return Err(biz(recovery_changed()));
                    }
                    let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_CURRENT_MAPPING})"
                    )))
                    .bind(&plan.mapping.id)
                    .bind(&actor.company_id)
                    .bind(plan.mapping.version)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !ok {
                        return Err(biz(err(
                            FailureKind::Conflict,
                            "PAYROLL_RECOVERY_MAPPING_REQUIRED",
                            "Independently map the employee recovery receivable and wage expense before deduction.",
                        )));
                    }
                    let last_period = period_offset(
                        &row.first_deduction_period,
                        row.installment_count - 1,
                        true,
                    );
                    let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_FIRST_PERIOD})"
                    )))
                    .bind(&actor.company_id)
                    .bind(&plan.pay_group_id)
                    .bind(&last_period)
                    .bind(&row.first_deduction_period)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !ok {
                        return Err(biz(err(
                            FailureKind::Conflict,
                            "PAYROLL_RECOVERY_SCHEDULE_CHANGED",
                            "Agree a current unposted deduction schedule before recognizing the receivable.",
                        )));
                    }
                    for stmt in &plan.journal_steps {
                        exec_stmt(&mut *connection, stmt).await?;
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_ADVANCE_INSERT))
                        .bind(&plan.advance_id)
                        .bind(&actor.company_id)
                        .bind(&row.engagement_id)
                        .bind(&row.person_id)
                        .bind(row.amount_minor)
                        .bind(row.installment_count)
                        .bind(&row.first_deduction_period)
                        .bind(format!("Recovery {} · {}", row.source_ref, row.reason))
                        .bind(&row.employee_user_id)
                        .bind(row.reviewed_by.as_deref())
                        .bind(row.legal_basis_ref.as_deref())
                        .bind(now_ms)
                        .bind(now_ms)
                        .bind(now_ms)
                        .bind(&id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_RECOGNIZE_UPDATE))
                        .bind(&plan.journal_id)
                        .bind(&plan.advance_id)
                        .bind(&actor.user_id)
                        .bind(now_ms)
                        .bind(&id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let evidence = format!(
                        "{{\"reason\":{},\"journalId\":{},\"advanceId\":{},\"sourceRef\":{},\"statutoryAmendment\":\"separate review; no automatic refund or original YTD rewrite\"}}",
                        json_string(&input.reason),
                        json_string(&plan.journal_id),
                        json_string(&plan.advance_id),
                        json_string(&row.source_ref),
                    );
                    event_stmt(
                        &mut *connection,
                        &actor,
                        &EventStmt {
                            key: &key,
                            recovery_id: &id,
                            version: result.version,
                            action: "recognized",
                            evidence_json: &evidence,
                            now_ms,
                        },
                    )
                    .await?;
                    let count = row.installment_count;
                    let base = row.amount_minor.div_euclid(count.max(1));
                    let remaining = row.amount_minor.rem_euclid(count.max(1));
                    for index in 0..count {
                        let amount = base + if index < remaining { 1 } else { 0 };
                        sqlx::query(sqlx::AssertSqlSafe(SQL_INSTALLMENT))
                            .bind(format!("payroll-recovery-installment-{key}-{}", index + 1))
                            .bind(&plan.advance_id)
                            .bind(&actor.company_id)
                            .bind(index + 1)
                            .bind(period_offset(&row.first_deduction_period, index, false))
                            .bind(period_offset(&row.first_deduction_period, index, true))
                            .bind(amount)
                            .bind(now_ms)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| biz(unavailable()))?;
                    }
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        &LedgerInsert {
                            key: &key,
                            operation: OP_RECOGNIZE,
                            record_type: "hr_payroll_recoveries",
                            audit_stem: "people-payroll-recovery",
                            record_id: &result.id,
                            version: result.version,
                            result: &result,
                            state: "recognized",
                            hash: &hash,
                            now_ms,
                        },
                    )
                    .await?;
                    Ok(result)
                })
            })
            .await
            .map_err(map_tx)
        })
    }
}

struct LedgerInsert<'a, T: serde::Serialize> {
    key: &'a str,
    operation: &'a str,
    record_type: &'a str,
    audit_stem: &'a str,
    record_id: &'a str,
    version: i64,
    result: &'a T,
    state: &'a str,
    hash: &'a str,
    now_ms: i64,
}

async fn insert_ledger<T: serde::Serialize>(
    connection: &mut sqlx::PgConnection,
    actor: &RecoveryActor,
    insert: &LedgerInsert<'_, T>,
) -> Result<(), TxError> {
    let &LedgerInsert {
        key,
        operation,
        record_type,
        audit_stem,
        record_id,
        version,
        result,
        state,
        hash,
        now_ms,
    } = insert;
    let authority = serde_json::json!({
        "role": actor.role,
        "assignmentId": actor.assignment_id,
        "companyId": actor.company_id,
        "branchId": serde_json::Value::Null,
        "departmentId": serde_json::Value::Null,
        "userId": actor.user_id,
    })
    .to_string();
    let changed = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key)
    .bind(operation)
    .bind(&actor.user_id)
    .bind(hash)
    .bind(record_id)
    .bind(serde_json::to_string(result).map_err(|_| biz(unavailable()))?)
    .bind(now_ms)
    .bind(&authority)
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?
    .rows_affected();
    if changed != 1 {
        return Err(biz(conflict()));
    }
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$7,$9,$10) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("{audit_stem}-audit-{key}"))
    .bind(key)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind(operation)
    .bind(record_type)
    .bind(record_id)
    .bind(version)
    .bind(now_ms)
    .bind(&authority)
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?;
    let payload = serde_json::json!({
        "authority": serde_json::from_str::<serde_json::Value>(&authority).unwrap_or(serde_json::Value::Null),
        "id": record_id,
        "state": state,
        "companyId": actor.company_id,
        "version": version,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("{audit_stem}-outbox-{key}"))
    .bind(key)
    .bind(operation)
    .bind(record_type)
    .bind(record_id)
    .bind(version)
    .bind(payload)
    .bind(now_ms)
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_keep_retained_shape() {
        assert!(SQL_INSERT.contains("'THB'"));
        assert!(SQL_ADVANCE_INSERT.contains("'approved',2"));
        assert!(GUARD_FIRST_PERIOD.contains("adjustment_of_run_id IS NULL"));
        assert!(SQL_REQUEST_PAID.contains("s.batch_item_id=i.id"));
        assert_eq!(ALL_STATEMENTS.len(), 24);
        let _ = request_event_json;
    }

    fn actor(user_id: &str, company_id: &str) -> RecoveryActor {
        RecoveryActor {
            company_id: company_id.to_owned(),
            user_id: user_id.to_owned(),
            assignment_id: "asg-1".to_owned(),
            role: "payroll".to_owned(),
            permissions: Vec::new(),
            branch_id: None,
            department_id: None,
        }
    }

    #[test]
    fn replay_binds_persisted_context_before_decode() {
        let me = actor("user-1", "company-1");
        let authority = serde_json::json!({"companyId": "company-1", "userId": "user-1", "assignmentId": "asg-1"})
            .to_string();
        let foreign = serde_json::json!({"companyId": "company-2", "userId": "user-1", "assignmentId": "asg-1"})
            .to_string();
        let wrong_user = serde_json::json!({"companyId": "company-1", "userId": "user-2", "assignmentId": "asg-1"})
            .to_string();
        let wrong_assignment = serde_json::json!({"companyId": "company-1", "userId": "user-1", "assignmentId": "asg-2"})
            .to_string();
        assert!(receipt_context_ok(
            Some(OP_REQUEST),
            Some("user-1"),
            Some("payroll-recovery-key-1"),
            Some(&authority),
            OP_REQUEST,
            &me,
            "payroll-recovery-key-1"
        ));
        assert!(!receipt_context_ok(
            Some(OP_CONSENT),
            Some("user-1"),
            Some("payroll-recovery-key-1"),
            Some(&authority),
            OP_REQUEST,
            &me,
            "payroll-recovery-key-1"
        ));
        assert!(!receipt_context_ok(
            Some(OP_REQUEST),
            Some("user-2"),
            Some("payroll-recovery-key-1"),
            Some(&authority),
            OP_REQUEST,
            &me,
            "payroll-recovery-key-1"
        ));
        assert!(!receipt_context_ok(
            Some(OP_REQUEST),
            Some("user-1"),
            Some("payroll-recovery-key-1"),
            Some(&foreign),
            OP_REQUEST,
            &me,
            "payroll-recovery-key-1"
        ));
        assert!(!receipt_context_ok(
            Some(OP_REQUEST),
            Some("user-1"),
            Some("payroll-recovery-key-1"),
            Some(&wrong_user),
            OP_REQUEST,
            &me,
            "payroll-recovery-key-1"
        ));
        assert!(!receipt_context_ok(
            Some(OP_REQUEST),
            Some("user-1"),
            Some("payroll-recovery-key-1"),
            Some(&wrong_assignment),
            OP_REQUEST,
            &me,
            "payroll-recovery-key-1"
        ));
        assert!(!receipt_context_ok(
            Some(OP_REQUEST),
            Some("user-1"),
            Some("payroll-recovery-other"),
            Some(&authority),
            OP_REQUEST,
            &me,
            "payroll-recovery-key-1"
        ));
        assert!(!receipt_context_ok(
            Some(OP_REQUEST),
            Some("user-1"),
            Some("payroll-recovery-key-1"),
            None,
            OP_REQUEST,
            &me,
            "payroll-recovery-key-1"
        ));
        assert!(!receipt_context_ok(
            Some(OP_REQUEST),
            Some("user-1"),
            Some("payroll-recovery-key-1"),
            Some("not-json"),
            OP_REQUEST,
            &me,
            "payroll-recovery-key-1"
        ));
        assert!(SQL_REPLAY.contains("operation,actor_id,record_id"));
        assert!(SQL_REPLAY.contains("authority_json::text"));
        assert!(SQL_REPLAY.contains("WHERE command_id=$1"));
    }

    #[test]
    fn replay_digest_binds_actor_company_and_operation() {
        let me = actor("user-1", "company-1");
        let stored = request_hash(&me, OP_REQUEST, "rec-1", "{}");
        let raw = "{\"id\":\"rec-1\",\"status\":\"consent_pending\",\"version\":1,\"runId\":\"run-1\"}";
        let ok: RequestResult = prior_result(&stored, Some(raw.to_owned()), &stored).unwrap();
        assert_eq!(ok.id, "rec-1");
        for other in [
            request_hash(&actor("user-2", "company-1"), OP_REQUEST, "rec-1", "{}"),
            request_hash(&actor("user-1", "company-2"), OP_REQUEST, "rec-1", "{}"),
            request_hash(&me, OP_CONSENT, "rec-1", "{}"),
            request_hash(&me, OP_REQUEST, "rec-2", "{}"),
        ] {
            let err = prior_result::<RequestResult>(&stored, Some(raw.to_owned()), &other)
                .unwrap_err();
            assert_eq!(err.kind, FailureKind::Conflict);
            assert_eq!(err.code, "IDEMPOTENCY_CONFLICT");
        }
    }

    #[test]
    fn pool_receipt_shape_binds_operation_and_authority() {
        let authority = serde_json::json!({"companyId": "company-1", "userId": "user-1", "assignmentId": "asg-1"})
            .to_string();
        assert!(receipt_shape_ok(
            Some(OP_CONSENT),
            Some("user-1"),
            Some("rec-1"),
            Some(&authority),
            OP_CONSENT,
            None
        ));
        assert!(receipt_shape_ok(
            Some(OP_REQUEST),
            Some("user-1"),
            Some("payroll-recovery-key-1"),
            Some(&authority),
            OP_REQUEST,
            Some("payroll-recovery-key-1")
        ));
        assert!(!receipt_shape_ok(
            Some(OP_REQUEST),
            Some("user-1"),
            Some("rec-1"),
            Some(&authority),
            OP_CONSENT,
            None
        ));
        assert!(!receipt_shape_ok(
            Some(OP_REQUEST),
            Some("user-1"),
            Some("payroll-recovery-other"),
            Some(&authority),
            OP_REQUEST,
            Some("payroll-recovery-key-1")
        ));
        assert!(!receipt_shape_ok(
            Some(OP_REQUEST),
            Some(""),
            Some("rec-1"),
            Some(&authority),
            OP_REQUEST,
            None
        ));
        assert!(!receipt_shape_ok(
            Some(OP_REQUEST),
            Some("user-1"),
            Some(""),
            Some(&authority),
            OP_REQUEST,
            None
        ));
        let mismatched = serde_json::json!({"companyId": "company-1", "userId": "user-2", "assignmentId": "asg-1"})
            .to_string();
        assert!(!receipt_shape_ok(
            Some(OP_REQUEST),
            Some("user-1"),
            Some("rec-1"),
            Some(&mismatched),
            OP_REQUEST,
            None
        ));
        let no_company =
            serde_json::json!({"userId": "user-1", "assignmentId": "asg-1"}).to_string();
        assert!(!receipt_shape_ok(
            Some(OP_REQUEST),
            Some("user-1"),
            Some("rec-1"),
            Some(&no_company),
            OP_REQUEST,
            None
        ));
        assert!(!receipt_shape_ok(
            Some(OP_REQUEST),
            Some("user-1"),
            Some("rec-1"),
            None,
            OP_REQUEST,
            None
        ));
    }
}
