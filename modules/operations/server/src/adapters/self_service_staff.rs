//! Owner-side Pg `StaffPort` for the Records self-service summary (r16w90):
//! retained Operations `activeStaff` over the Identity Access
//! `pc_staff_active_person` planner read (binds company, now, now,
//! user), exactly-one gate else `STAFF_LINK_REQUIRED` (409). The TS
//! `policyRead` snapshot cache is not reproduced (fresh read, same
//! gate), matching the sibling landed Pg ports.

use crate::adapters::native_operations_read_exec::sql_with_dollar_binds;
use erpx_identity_access_server::public::control_read_plan::plan;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_records_server::public::native_r3_self_service_summary::{
    NativeR3SelfServiceSummaryFuture, Staff, StaffPort,
};
use serde_json::Value;
use sqlx::Row;
use std::time::{SystemTime, UNIX_EPOCH};

const STAFF_ACTIVE_PERSON_KIND: &str = "pc_staff_active_person";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "OPERATIONS_SELF_SERVICE_STAFF_UNAVAILABLE",
        "The active staff read is unavailable.",
    )
}

fn staff_link(count: usize) -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "STAFF_LINK_REQUIRED",
        if count > 1 {
            "Multiple active engagements need correction before this action."
        } else {
            "An active employee or contractor engagement and account are required in this company."
        },
    )
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

fn bind_values<'query>(
    mut query: sqlx::query::Query<'query, sqlx::Postgres, sqlx::postgres::PgArguments>,
    binds: &[Value],
) -> Result<sqlx::query::Query<'query, sqlx::Postgres, sqlx::postgres::PgArguments>, BusinessError> {
    for value in binds {
        query = match value {
            Value::String(text) => query.bind(text.clone()),
            Value::Number(number) => {
                let integer = number.as_i64().ok_or_else(unavailable)?;
                query.bind(integer)
            }
            Value::Null => query.bind(None::<String>),
            _ => return Err(unavailable()),
        };
    }
    Ok(query)
}

fn transaction_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Pool-backed Records `StaffPort` (Operations `activeStaff`).
pub struct PgActiveStaffRead {
    pool: DatabasePool,
}

impl PgActiveStaffRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl StaffPort for PgActiveStaffRead {
    fn active_staff<'a>(
        &'a self,
        company_id: &'a str,
        user_id: &'a str,
    ) -> NativeR3SelfServiceSummaryFuture<'a, Staff> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company_id = company_id.to_owned();
        let user_id = user_id.to_owned();
        Box::pin(async move {
            let now = now_ms();
            let planned = plan(
                STAFF_ACTIVE_PERSON_KIND,
                &[
                    Value::String(company_id.clone()),
                    Value::from(now),
                    Value::from(now),
                    Value::String(user_id.clone()),
                ],
            )?;
            // `roster_required` is INTEGER (migration 0347) and null
            // when no active position row joins; the `::bigint` cast
            // keeps the typed read exact (retained `=== 1`).
            let sql = format!(
                "SELECT s.engagement_id engagement_id,s.roster_required::bigint roster_required FROM ({}) s",
                sql_with_dollar_binds(planned.sql)
            );
            let binds = planned.values.clone();
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let binds = binds.clone();
                let sql = sql.clone();
                Box::pin(async move {
                    let biz = PgTransactionError::<BusinessError>::Business;
                    let query =
                        bind_values(sqlx::query(sqlx::AssertSqlSafe(sql.as_str())), &binds)
                            .map_err(biz)?;
                    let rows = query
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    if rows.len() != 1 {
                        return Err(biz(staff_link(rows.len())));
                    }
                    let engagement_id: String = rows[0]
                        .try_get("engagement_id")
                        .map_err(|_| biz(unavailable()))?;
                    let roster_required: Option<i64> = rows[0]
                        .try_get("roster_required")
                        .map_err(|_| biz(unavailable()))?;
                    Ok(Staff {
                        roster_required: roster_required == Some(1),
                        engagement_id,
                    })
                })
            })
            .await
            .map_err(transaction_business)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staff_link_gate_keeps_retained_codes_and_messages() {
        let none = staff_link(0);
        assert_eq!(none.code, "STAFF_LINK_REQUIRED");
        assert_eq!(none.kind, FailureKind::Conflict);
        assert_eq!(
            none.message,
            "An active employee or contractor engagement and account are required in this company."
        );
        let many = staff_link(2);
        assert_eq!(many.code, "STAFF_LINK_REQUIRED");
        assert_eq!(
            many.message,
            "Multiple active engagements need correction before this action."
        );
    }
}
