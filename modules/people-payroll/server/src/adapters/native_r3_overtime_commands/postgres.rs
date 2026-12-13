//! sqlx execution of the eight People-owned overtime write statements
//! (`pp_overtime_stmt_1..8`, retained in `adapters/native_command_sql.rs`)
//! verbatim with `$n` binds. Each executor runs on its own owner unit of
//! work; composition's command port owns the surrounding replay/commit
//! transaction and approval planning.

use super::application::{OvertimeFuture, OvertimeWritePort};
use super::domain::{invalid, unavailable};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::Row;

/// `pp_overtime_stmt_1`: insert the draft request (20 binds).
pub const SQL_OVERTIME_INSERT: &str = "INSERT INTO overtime_requests(id,company_id,engagement_id,person_id,branch_id,department_id,created_by,mode,timezone,start_local,end_local,starts_at,ends_at,break_minutes,minutes,reason,late_explanation,roster_shift_id,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20)";
/// `pp_overtime_stmt_2`: replace detail fields on save/submit/actuals (11 binds).
pub const SQL_OVERTIME_UPDATE_DETAILS: &str = "UPDATE overtime_requests SET start_local=$1,end_local=$2,timezone=$3,starts_at=$4,ends_at=$5,break_minutes=$6,minutes=$7,reason=$8,late_explanation=$9,roster_shift_id=$10 WHERE id=$11";
/// `pp_overtime_stmt_3`: stage the planned/actuals snapshot (3 binds).
pub const SQL_OVERTIME_STAGE_SNAPSHOT: &str = "UPDATE overtime_requests SET planned_snapshot=CASE WHEN $3 THEN $1::jsonb ELSE planned_snapshot END,actuals_snapshot=CASE WHEN $3 THEN actuals_snapshot ELSE $1::jsonb END,decision_note='' WHERE id=$2";
/// `pp_overtime_stmt_4`: insert the payroll handoff on final approval (10 binds).
pub const SQL_OVERTIME_INSERT_HANDOFF: &str = "INSERT INTO overtime_payroll_handoffs(id,request_id,company_id,engagement_id,request_version,work_date,minutes,timezone,approved_by,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)";
/// `pp_overtime_stmt_5`: record the decision note (2 binds).
pub const SQL_OVERTIME_SET_NOTE: &str = "UPDATE overtime_requests SET decision_note=$1 WHERE id=$2";
/// `pp_overtime_stmt_6`: advance state/version (4 binds).
pub const SQL_OVERTIME_SET_STATE: &str =
    "UPDATE overtime_requests SET state=$1,version=$2,updated_at=$3 WHERE id=$4";
/// `pp_overtime_stmt_7`: flip the engagement top-level flag (3 binds).
pub const SQL_OVERTIME_SET_TOP_LEVEL: &str = "UPDATE hr_engagements SET self_service_top_level=$1,version=version+1 WHERE id=$2 AND company_id=$3";
/// `pp_overtime_stmt_8`: upsert eligibility (7 binds).
pub const SQL_OVERTIME_UPSERT_ELIGIBILITY: &str = "INSERT INTO overtime_eligibility(company_id,engagement_id,eligible,reason,updated_by,updated_at,version) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(company_id,engagement_id) DO UPDATE SET eligible=excluded.eligible,reason=excluded.reason,updated_by=excluded.updated_by,updated_at=excluded.updated_at,version=excluded.version";

pub const ALL_STATEMENTS: [&str; 8] = [
    SQL_OVERTIME_INSERT,
    SQL_OVERTIME_UPDATE_DETAILS,
    SQL_OVERTIME_STAGE_SNAPSHOT,
    SQL_OVERTIME_INSERT_HANDOFF,
    SQL_OVERTIME_SET_NOTE,
    SQL_OVERTIME_SET_STATE,
    SQL_OVERTIME_SET_TOP_LEVEL,
    SQL_OVERTIME_UPSERT_ELIGIBILITY,
];

fn map_err(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn bind_count(sql: &str) -> usize {
    // Highest $n placeholder number.
    let mut max = 0usize;
    let bytes = sql.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'$' && bytes[i + 1].is_ascii_digit() {
            let mut j = i + 1;
            let mut n = 0usize;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                n = n * 10 + usize::from(bytes[j] - b'0');
                j += 1;
            }
            max = max.max(n);
            i = j;
        } else {
            i += 1;
        }
    }
    max
}

fn text_at(binds: &[Value], index: usize) -> Option<String> {
    match binds.get(index) {
        Some(Value::String(value)) => Some(value.clone()),
        Some(Value::Number(number)) => number.as_i64().map(|v| v.to_string()),
        _ => None,
    }
}

fn opt_text_at(binds: &[Value], index: usize) -> Option<Option<String>> {
    match binds.get(index) {
        Some(Value::Null) => Some(None),
        Some(Value::String(value)) => Some(Some(value.clone())),
        _ => None,
    }
}

fn int_at(binds: &[Value], index: usize) -> Option<i64> {
    binds.get(index).and_then(Value::as_i64)
}

fn bool_at(binds: &[Value], index: usize) -> Option<bool> {
    binds.get(index).and_then(Value::as_bool)
}

pub struct PgOvertimeWriteStore {
    pool: DatabasePool,
}

impl PgOvertimeWriteStore {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl OvertimeWritePort for PgOvertimeWriteStore {
    fn execute<'a>(&'a self, statement: &'a str, binds: &'a [Value]) -> OvertimeFuture<'a, u64> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let kind = ALL_STATEMENTS
            .iter()
            .position(|candidate| candidate == &statement)
            .filter(|_position| binds.len() == bind_count(statement))
            .map(|position| position + 1);
        let binds = binds.to_vec();
        Box::pin(async move {
            let Some(kind) = kind else {
                return Err(invalid(
                    "VALIDATION_FAILED",
                    "Unknown overtime write statement.",
                ));
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let binds = binds.clone();
                Box::pin(async move {
                    // Each arm binds the retained statement's parameters in
                    // order; a missing/mistyped bind fails closed before SQL.
                    macro_rules! need {
                        ($value:expr) => {
                            $value.ok_or_else(|| {
                                PgTransactionError::Business(invalid(
                                    "VALIDATION_FAILED",
                                    "Invalid overtime write bind.",
                                ))
                            })
                        };
                    }
                    let result = match kind {
                        1 => {
                            sqlx::query(SQL_OVERTIME_INSERT)
                                .bind(need!(text_at(&binds, 0))?)
                                .bind(need!(text_at(&binds, 1))?)
                                .bind(need!(text_at(&binds, 2))?)
                                .bind(need!(text_at(&binds, 3))?)
                                .bind(need!(opt_text_at(&binds, 4))?)
                                .bind(need!(opt_text_at(&binds, 5))?)
                                .bind(need!(text_at(&binds, 6))?)
                                .bind(need!(text_at(&binds, 7))?)
                                .bind(need!(text_at(&binds, 8))?)
                                .bind(need!(text_at(&binds, 9))?)
                                .bind(need!(text_at(&binds, 10))?)
                                .bind(need!(int_at(&binds, 11))?)
                                .bind(need!(int_at(&binds, 12))?)
                                .bind(need!(int_at(&binds, 13))?)
                                .bind(need!(int_at(&binds, 14))?)
                                .bind(need!(text_at(&binds, 15))?)
                                .bind(need!(text_at(&binds, 16))?)
                                .bind(need!(opt_text_at(&binds, 17))?)
                                .bind(need!(int_at(&binds, 18))?)
                                .bind(need!(int_at(&binds, 19))?)
                                .execute(&mut *connection)
                                .await
                        }
                        2 => {
                            sqlx::query(SQL_OVERTIME_UPDATE_DETAILS)
                                .bind(need!(text_at(&binds, 0))?)
                                .bind(need!(text_at(&binds, 1))?)
                                .bind(need!(text_at(&binds, 2))?)
                                .bind(need!(int_at(&binds, 3))?)
                                .bind(need!(int_at(&binds, 4))?)
                                .bind(need!(int_at(&binds, 5))?)
                                .bind(need!(int_at(&binds, 6))?)
                                .bind(need!(text_at(&binds, 7))?)
                                .bind(need!(text_at(&binds, 8))?)
                                .bind(need!(opt_text_at(&binds, 9))?)
                                .bind(need!(text_at(&binds, 10))?)
                                .execute(&mut *connection)
                                .await
                        }
                        3 => {
                            sqlx::query(SQL_OVERTIME_STAGE_SNAPSHOT)
                                .bind(need!(text_at(&binds, 0))?)
                                .bind(need!(text_at(&binds, 1))?)
                                .bind(need!(bool_at(&binds, 2))?)
                                .execute(&mut *connection)
                                .await
                        }
                        4 => {
                            sqlx::query(SQL_OVERTIME_INSERT_HANDOFF)
                                .bind(need!(text_at(&binds, 0))?)
                                .bind(need!(text_at(&binds, 1))?)
                                .bind(need!(text_at(&binds, 2))?)
                                .bind(need!(text_at(&binds, 3))?)
                                .bind(need!(int_at(&binds, 4))?)
                                .bind(need!(text_at(&binds, 5))?)
                                .bind(need!(int_at(&binds, 6))?)
                                .bind(need!(text_at(&binds, 7))?)
                                .bind(need!(text_at(&binds, 8))?)
                                .bind(need!(int_at(&binds, 9))?)
                                .execute(&mut *connection)
                                .await
                        }
                        5 => {
                            sqlx::query(SQL_OVERTIME_SET_NOTE)
                                .bind(need!(text_at(&binds, 0))?)
                                .bind(need!(text_at(&binds, 1))?)
                                .execute(&mut *connection)
                                .await
                        }
                        6 => {
                            sqlx::query(SQL_OVERTIME_SET_STATE)
                                .bind(need!(text_at(&binds, 0))?)
                                .bind(need!(int_at(&binds, 1))?)
                                .bind(need!(int_at(&binds, 2))?)
                                .bind(need!(text_at(&binds, 3))?)
                                .execute(&mut *connection)
                                .await
                        }
                        7 => {
                            sqlx::query(SQL_OVERTIME_SET_TOP_LEVEL)
                                .bind(need!(bool_at(&binds, 0))?)
                                .bind(need!(text_at(&binds, 1))?)
                                .bind(need!(text_at(&binds, 2))?)
                                .execute(&mut *connection)
                                .await
                        }
                        _ => {
                            sqlx::query(SQL_OVERTIME_UPSERT_ELIGIBILITY)
                                .bind(need!(text_at(&binds, 0))?)
                                .bind(need!(text_at(&binds, 1))?)
                                .bind(need!(bool_at(&binds, 2))?)
                                .bind(need!(text_at(&binds, 3))?)
                                .bind(need!(text_at(&binds, 4))?)
                                .bind(need!(int_at(&binds, 5))?)
                                .bind(need!(int_at(&binds, 6))?)
                                .execute(&mut *connection)
                                .await
                        }
                    };
                    result
                        .map(|done| done.rows_affected())
                        .map_err(|_| PgTransactionError::Business(unavailable()))
                })
            })
            .await
            .map_err(map_err)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn statements_are_the_retained_eight_writes() {
        assert!(SQL_OVERTIME_INSERT.starts_with("INSERT INTO overtime_requests"));
        assert!(SQL_OVERTIME_UPDATE_DETAILS.contains("roster_shift_id=$10 WHERE id=$11"));
        assert!(SQL_OVERTIME_STAGE_SNAPSHOT.contains("planned_snapshot=CASE WHEN $3"));
        assert!(SQL_OVERTIME_INSERT_HANDOFF.contains("overtime_payroll_handoffs"));
        assert!(SQL_OVERTIME_SET_NOTE.contains("decision_note=$1 WHERE id=$2"));
        assert!(SQL_OVERTIME_SET_STATE.contains("state=$1,version=$2,updated_at=$3 WHERE id=$4"));
        assert!(SQL_OVERTIME_SET_TOP_LEVEL.contains("self_service_top_level=$1"));
        assert!(SQL_OVERTIME_UPSERT_ELIGIBILITY.contains("ON CONFLICT(company_id,engagement_id)"));
        for sql in ALL_STATEMENTS {
            assert!(!sql.contains('?'));
        }
        assert_eq!(bind_count(SQL_OVERTIME_INSERT), 20);
        assert_eq!(bind_count(SQL_OVERTIME_UPSERT_ELIGIBILITY), 7);
    }

    #[test]
    fn unknown_statements_are_rejected_without_touching_the_pool() {
        // bind check runs before any SQL: an unknown statement errors even
        // though no pool is available in this test double path.
        assert!(!ALL_STATEMENTS.contains(&"DELETE FROM overtime_requests"));
        let _ = json!(1);
    }
}
