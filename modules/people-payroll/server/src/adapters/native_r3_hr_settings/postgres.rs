//! sqlx execution of the People-owned HR-settings repository reads.
//!
//! The five collection reads are the retained native read plans
//! `people_payroll_rd_hr_*` (`adapters/native_read_sql.rs`, the r69 tail)
//! with `?` renumbered to `$1..`, wrapped in `to_jsonb(...)` so the raw row
//! objects are preserved. The six lane-8 reads delegate to the landed Rust
//! dispatch (`native_lane_8::application::read` over
//! `PgAppEntrypointRead`) with exactly the value arrays the retained
//! `native-lane-8/client.ts` built. Cross-owner aggregate ports stay
//! composition ports; no TypeScript SQL or fallback is added here.

use super::application::{HrFuture, HrRepositoryPort};
use super::domain::{unavailable, valid_id};
use crate::adapters::native_lane_8::application::read as lane8_read;
use crate::adapters::native_lane_8::domain::{
    READ_HR_AFFECTED_PEOPLE, READ_HR_CURRENT_POLICIES, READ_HR_ELIGIBILITY, READ_HR_ENGAGEMENT,
    READ_HR_FUTURE_SHIFTS, READ_HR_PAY_GROUPS,
};
use crate::adapters::native_lane_8::postgres::PgAppEntrypointRead;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::Row;

/// Retained `rd_hr_holidays` plan (binds: company).
pub const SQL_HR_HOLIDAYS: &str = "SELECT to_jsonb(h) row_json FROM (SELECT h.id,h.calendar_id,h.holiday_date,h.name FROM leave_holidays h JOIN leave_holiday_calendars c ON c.id=h.calendar_id WHERE c.company_id=$1 ORDER BY h.holiday_date,h.name) h";
/// Retained `rd_hr_assignments` plan (binds: company, engagement).
pub const SQL_HR_ASSIGNMENTS: &str = "SELECT to_jsonb(a) row_json FROM (SELECT a.id,a.policy_version_id,a.holiday_calendar_id,a.effective_from,a.effective_to,a.version,p.name policy,p.workweek_json,p.timezone,c.name calendar FROM leave_policy_assignments a JOIN leave_policy_versions p ON p.id=a.policy_version_id LEFT JOIN leave_holiday_calendars c ON c.id=a.holiday_calendar_id WHERE a.company_id=$1 AND a.engagement_id=$2 ORDER BY a.effective_from DESC) a";
/// Retained `rd_hr_active_policies` plan (binds: company).
pub const SQL_HR_ACTIVE_POLICIES: &str = "SELECT to_jsonb(p) row_json FROM (SELECT id,name,version,effective_from FROM leave_policy_versions WHERE company_id=$1 AND status='active' ORDER BY name,version DESC) p";
/// Retained `rd_hr_active_calendars` plan (binds: company).
pub const SQL_HR_ACTIVE_CALENDARS: &str = "SELECT to_jsonb(c) row_json FROM (SELECT id,name FROM leave_holiday_calendars WHERE company_id=$1 AND active=true ORDER BY name) c";
/// Retained `rd_hr_future_leaves` plan (binds: company, today, company, encoded ids).
pub const SQL_HR_FUTURE_LEAVES: &str = "SELECT to_jsonb(l) row_json FROM (SELECT coalesce(l.person_id,e.person_id) person_id,count(*)::int total FROM leave_requests l LEFT JOIN employees e ON e.id=l.employee_id AND e.company_id=l.company_id WHERE l.company_id=$1 AND l.state='approved' AND coalesce(l.end_date::date,l.start_date::date+(l.days::int-1))>=$2::date AND coalesce(l.person_id,e.person_id) IN (SELECT person_id FROM hr_engagements WHERE company_id=$3 AND id IN (SELECT jsonb_array_elements_text($4::jsonb))) GROUP BY coalesce(l.person_id,e.person_id)) l";

fn map_err(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Retained lane-8 `filter`: absent stays absent, a present value must be a
/// bounded id. (The HTTP layer already bound-checks workspace ids.)
fn filter(value: Option<&str>) -> Result<String, BusinessError> {
    match value {
        None => Ok(String::new()),
        Some(value) if valid_id(value) => Ok(value.to_owned()),
        Some(_) => Err(unavailable()),
    }
}

/// Retained lane-8 `encodedIds`: 1..=5000 bounded ids, JSON encoding at
/// most 8192 bytes.
fn encoded_ids(engagement_ids: &[String]) -> Result<String, BusinessError> {
    if engagement_ids.is_empty()
        || engagement_ids.len() > 5000
        || engagement_ids.iter().any(|id| !valid_id(id))
    {
        return Err(unavailable());
    }
    let encoded = serde_json::to_string(engagement_ids).map_err(|_| unavailable())?;
    if encoded.len() > 8192 {
        return Err(unavailable());
    }
    Ok(encoded)
}

pub struct PgHrRepository {
    pool: DatabasePool,
    lane8: PgAppEntrypointRead,
}

impl PgHrRepository {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            lane8: PgAppEntrypointRead::new(pool.clone()),
            pool,
        }
    }

    fn rows<'a>(
        &'a self,
        sql: &'static str,
        binds: Vec<String>,
    ) -> HrFuture<'a, Vec<Value>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let binds = binds.clone();
                Box::pin(async move {
                    let mut query = sqlx::query(sql);
                    for bind in &binds {
                        query = query.bind(bind.as_str());
                    }
                    let rows = query
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    rows.iter()
                        .map(|row| {
                            row.try_get::<Option<Value>, _>("row_json")
                                .map_err(|_| unavailable())
                                .map(|value| value.unwrap_or(Value::Null))
                        })
                        .collect::<Result<Vec<Value>, BusinessError>>()
                        .map_err(PgTransactionError::Business)
                })
            })
            .await
            .map_err(map_err)
        })
    }
}

impl HrRepositoryPort for PgHrRepository {
    fn holidays<'a>(&'a self, company_id: &'a str) -> HrFuture<'a, Vec<Value>> {
        self.rows(SQL_HR_HOLIDAYS, vec![company_id.to_owned()])
    }

    fn assignments<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
    ) -> HrFuture<'a, Vec<Value>> {
        self.rows(
            SQL_HR_ASSIGNMENTS,
            vec![company_id.to_owned(), engagement_id.to_owned()],
        )
    }

    fn policies<'a>(&'a self, company_id: &'a str) -> HrFuture<'a, Vec<Value>> {
        self.rows(SQL_HR_ACTIVE_POLICIES, vec![company_id.to_owned()])
    }

    fn calendars<'a>(&'a self, company_id: &'a str) -> HrFuture<'a, Vec<Value>> {
        self.rows(SQL_HR_ACTIVE_CALENDARS, vec![company_id.to_owned()])
    }

    fn engagement<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> HrFuture<'a, Value> {
        let branch = filter(branch_id);
        let department = filter(department_id);
        let engagement_id = engagement_id.to_owned();
        let company_id = company_id.to_owned();
        let reader = &self.lane8;
        Box::pin(async move {
            let branch = branch?;
            let department = department?;
            lane8_read(
                reader,
                &company_id,
                READ_HR_ENGAGEMENT,
                &[
                    engagement_id,
                    branch.clone(),
                    branch,
                    department.clone(),
                    department,
                ],
            )
            .await
        })
    }

    fn eligibility<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
    ) -> HrFuture<'a, Value> {
        Box::pin(async move {
            lane8_read(
                &self.lane8,
                company_id,
                READ_HR_ELIGIBILITY,
                &[engagement_id.to_owned()],
            )
            .await
        })
    }

    fn affected_people<'a>(
        &'a self,
        company_id: &'a str,
        engagement_ids: &'a [String],
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> HrFuture<'a, Value> {
        let encoded = encoded_ids(engagement_ids);
        let branch = filter(branch_id);
        let department = filter(department_id);
        let company_id = company_id.to_owned();
        let reader = &self.lane8;
        Box::pin(async move {
            let branch = branch?;
            let department = department?;
            lane8_read(
                reader,
                &company_id,
                READ_HR_AFFECTED_PEOPLE,
                &[encoded?, branch.clone(), branch, department.clone(), department],
            )
            .await
        })
    }

    fn future_shifts<'a>(
        &'a self,
        company_id: &'a str,
        engagement_ids: &'a [String],
        now_ms: i64,
    ) -> HrFuture<'a, Value> {
        let encoded = encoded_ids(engagement_ids);
        let company_id = company_id.to_owned();
        let reader = &self.lane8;
        Box::pin(async move {
            if now_ms < 0 {
                return Err(unavailable());
            }
            lane8_read(
                reader,
                &company_id,
                READ_HR_FUTURE_SHIFTS,
                &[encoded?, now_ms.to_string()],
            )
            .await
        })
    }

    fn future_leaves<'a>(
        &'a self,
        company_id: &'a str,
        today: &'a str,
        engagement_ids: &'a [String],
    ) -> HrFuture<'a, Vec<Value>> {
        match encoded_ids(engagement_ids) {
            Ok(encoded) => self.rows(
                SQL_HR_FUTURE_LEAVES,
                vec![
                    company_id.to_owned(),
                    today.to_owned(),
                    company_id.to_owned(),
                    encoded,
                ],
            ),
            Err(error) => Box::pin(async move { Err(error) }),
        }
    }

    fn current_policies<'a>(
        &'a self,
        company_id: &'a str,
        engagement_ids: &'a [String],
        today: &'a str,
    ) -> HrFuture<'a, Value> {
        let encoded = encoded_ids(engagement_ids);
        let company_id = company_id.to_owned();
        let today = today.to_owned();
        let reader = &self.lane8;
        Box::pin(async move {
            lane8_read(
                reader,
                &company_id,
                READ_HR_CURRENT_POLICIES,
                &[encoded?, today.clone(), today],
            )
            .await
        })
    }

    fn pay_groups<'a>(
        &'a self,
        company_id: &'a str,
        engagement_ids: &'a [String],
    ) -> HrFuture<'a, Value> {
        let encoded = encoded_ids(engagement_ids);
        let company_id = company_id.to_owned();
        let reader = &self.lane8;
        Box::pin(async move {
            lane8_read(reader, &company_id, READ_HR_PAY_GROUPS, &[encoded?]).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_keep_the_retained_scopes() {
        assert!(SQL_HR_HOLIDAYS.contains("c.company_id=$1"));
        assert!(SQL_HR_ASSIGNMENTS.contains("a.company_id=$1 AND a.engagement_id=$2"));
        assert!(SQL_HR_ACTIVE_POLICIES.contains("company_id=$1 AND status='active'"));
        assert!(SQL_HR_ACTIVE_CALENDARS.contains("company_id=$1 AND active=true"));
        assert!(SQL_HR_FUTURE_LEAVES.contains("l.company_id=$1"));
        assert!(SQL_HR_FUTURE_LEAVES.contains("company_id=$3"));
        for sql in [
            SQL_HR_HOLIDAYS,
            SQL_HR_ASSIGNMENTS,
            SQL_HR_ACTIVE_POLICIES,
            SQL_HR_ACTIVE_CALENDARS,
            SQL_HR_FUTURE_LEAVES,
        ] {
            assert!(!sql.contains('?'), "retained ? placeholder leaked: {sql}");
            assert!(sql.contains("to_jsonb("), "row_json wrapper missing: {sql}");
        }
    }

    #[test]
    fn encoded_ids_match_the_retained_bounds() {
        assert_eq!(
            encoded_ids(&["e-1".into(), "e-2".into()]).unwrap(),
            "[\"e-1\",\"e-2\"]"
        );
        assert!(encoded_ids(&[]).is_err());
        assert!(encoded_ids(&["bad id".into()]).is_err());
        let many: Vec<String> = (0..5001).map(|i| format!("e-{i}")).collect();
        assert!(encoded_ids(&many).is_err());
    }

    #[test]
    fn filter_matches_the_retained_lane8_semantics() {
        assert_eq!(filter(None).unwrap(), "");
        assert_eq!(filter(Some("b-1")).unwrap(), "b-1");
        assert!(filter(Some("bad id")).is_err());
    }
}
