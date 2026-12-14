//! sqlx execution of the People-owned roster data reads behind
//! `GET .../people/roster`.
//!
//! Each statement is the retained native read plan
//! `people_payroll_rd_roster_data_*` (`adapters/native_read_sql.rs`) with
//! `?` renumbered to `$n`, wrapped in `to_jsonb(...)` so the raw row objects
//! the TypeScript handler returned are preserved. The shift/assignment/history
//! joins and ordering are unchanged. Department self-selection, staffing
//! people, coverage gaps and conflict checks need Organization/Operations
//! facts and stay with composition (see `mod.rs`).

use super::application::{RosterFuture, RosterRead};
use super::domain::{
    RosterActor, add_days, invalid, monday_of, roster_pending, shift_not_found, unavailable,
    valid_id, valid_monday,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sqlx::Row;
use std::time::{SystemTime, UNIX_EPOCH};

/// Retained `rd_roster_data_weeks` plan (binds: company, department,
/// manager, from, to).
pub const SQL_ROSTER_WEEKS: &str = "SELECT to_jsonb(w) row_json FROM (SELECT * FROM people_roster_weeks WHERE company_id=$1 AND department_id=$2 AND ($3 OR state='published') AND week_start BETWEEN $4::date AND $5::date ORDER BY week_start) w";
/// Retained `rd_roster_data_shifts` plan (binds: week ids).
pub const SQL_ROSTER_SHIFTS: &str = "SELECT to_jsonb(s) row_json FROM (SELECT * FROM people_roster_shifts WHERE week_id=ANY($1::text[]) ORDER BY starts_at,name,id) s";
/// Retained `rd_roster_data_assignments` plan (binds: week ids).
pub const SQL_ROSTER_ASSIGNMENTS: &str = "SELECT to_jsonb(a) row_json FROM (SELECT a.*,p.legal_name person_name FROM people_roster_assignments a JOIN hr_people p ON p.id=a.person_id JOIN people_roster_shifts s ON s.id=a.shift_id WHERE s.week_id=ANY($1::text[]) AND a.state='assigned' ORDER BY p.legal_name) a";
/// Retained `rd_roster_data_templates` plan (binds: company, department).
pub const SQL_ROSTER_TEMPLATES: &str = "SELECT to_jsonb(t) row_json FROM (SELECT * FROM people_roster_templates WHERE company_id=$1 AND department_id=$2 ORDER BY start_time,name) t";
/// Retained `rd_roster_data_requests` plan (binds: company, department,
/// manager, person, person).
pub const SQL_ROSTER_REQUESTS: &str = "SELECT to_jsonb(r) row_json FROM (SELECT r.*,p.legal_name requester_name,c.legal_name coworker_name FROM people_roster_requests r JOIN hr_people p ON p.id=r.requester_person_id LEFT JOIN hr_people c ON c.id=r.coworker_person_id WHERE r.company_id=$1 AND r.department_id=$2 AND ($3 OR r.requester_person_id=$4 OR r.coworker_person_id=$5) ORDER BY r.created_at DESC LIMIT 200) r";
/// Retained `rd_roster_data_history` plan (binds: company, department,
/// manager, week, company, person, person).
pub const SQL_ROSTER_HISTORY: &str = "SELECT to_jsonb(h) row_json FROM (SELECT h.id,h.record_id,h.action,h.reason,h.created_at,COALESCE(p.legal_name,'Roster manager') actor_name FROM people_roster_history h LEFT JOIN hr_people p ON p.user_id=h.actor_id AND p.company_id=h.company_id AND p.merged_into_id IS NULL WHERE h.company_id=$1 AND h.department_id=$2 AND (($3 AND (h.week_id=$4 OR h.request_id IS NOT NULL)) OR h.request_id IN (SELECT id FROM people_roster_requests WHERE company_id=$5 AND (requester_person_id=$6 OR coworker_person_id=$7))) ORDER BY h.created_at DESC LIMIT 60) h";
/// Retained `rd_roster_data_assignment` plan (binds: assignment id); fetches
/// request-referenced assignments outside the ±35-day window.
pub const SQL_ROSTER_DATA_ASSIGNMENT: &str = "SELECT to_jsonb(a) row_json FROM (SELECT a.*,p.legal_name person_name FROM people_roster_assignments a JOIN hr_people p ON p.id=a.person_id WHERE a.id=$1) a";
/// Retained `rd_roster_shift` plan (binds: shift id, company); fetches
/// request-referenced shifts outside the selected calendar range.
pub const SQL_ROSTER_SHIFT: &str = "SELECT to_jsonb(s) row_json FROM (SELECT s.*,w.company_id,w.branch_id,w.department_id,w.week_start,w.timezone,w.state week_state FROM people_roster_shifts s JOIN people_roster_weeks w ON w.id=s.week_id WHERE s.id=$1 AND w.company_id=$2) s";
/// Retained `rd_roster_participants` plan (binds: person id, company, user id).
pub const SQL_ROSTER_PARTICIPANTS: &str = "SELECT 1 FROM hr_people WHERE id=$1 AND company_id=$2 AND iam_same_person(user_id,$3,company_id)";
/// Current Bangkok date behind the retained missing-week default.
pub const SQL_ROSTER_TODAY: &str =
    "SELECT to_char(now() AT TIME ZONE 'Asia/Bangkok','YYYY-MM-DD') day";

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or_default()
}

/// Full retained `RosterData` shape. `departments`, `people`, `conflicts`
/// and `coverageGaps` need Organization/Operations facts and stay empty
/// until composition supplies them (see `mod.rs`); every other field is
/// assembled from the People-owned rows read here.
#[allow(clippy::too_many_arguments)]
fn shape(
    department: Option<String>,
    week: String,
    selected: Option<Value>,
    weeks: Vec<Value>,
    templates: Vec<Value>,
    shifts: Vec<Value>,
    assignments: Vec<Value>,
    requests: Vec<Value>,
    history: Vec<Value>,
    can_manage: bool,
    can_approve: bool,
    person: Option<String>,
) -> Value {
    json!({
        "asOf": now_ms(),
        "departments": [],
        "departmentId": department,
        "weekStart": week,
        "week": selected,
        "weeks": weeks,
        "templates": templates,
        "shifts": shifts,
        "assignments": assignments,
        "requests": requests,
        "people": [],
        "history": history,
        "conflicts": [],
        "coverageGaps": [],
        // Retained pairing: `selfPersonId` is set exactly when the staff
        // position requires a roster, and `selfRosterRequired` mirrors it.
        // The context-person header carries that composition-resolved
        // roster-required staff person (see `mod.rs`).
        "selfPersonId": person,
        "selfRosterRequired": person.is_some(),
        "canManage": can_manage,
        "canApprove": can_approve,
    })
}

fn map_err(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn rows_json(rows: Vec<sqlx::postgres::PgRow>) -> Result<Vec<Value>, BusinessError> {
    rows.iter()
        .map(|row| {
            row.try_get::<Option<Value>, _>("row_json")
                .map_err(|_| unavailable())
                .map(|value| value.unwrap_or(Value::Null))
        })
        .collect()
}

fn week_id(row: &Value) -> Option<String> {
    row.get("id").and_then(Value::as_str).map(str::to_owned)
}

/// Retained `requestParticipants` check for one person id.
async fn is_participant(
    connection: &mut sqlx::PgConnection,
    company: &str,
    user: &str,
    person_id: Option<&Value>,
) -> Result<bool, BusinessError> {
    let Some(person_id) = person_id.and_then(Value::as_str) else {
        return Ok(false);
    };
    let row = sqlx::query(SQL_ROSTER_PARTICIPANTS)
        .bind(person_id)
        .bind(company)
        .bind(user)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(row.is_some())
}

pub struct PgRosterRead {
    pool: DatabasePool,
}

impl PgRosterRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl RosterRead for PgRosterRead {
    fn data<'a>(
        &'a self,
        actor: &'a RosterActor,
        department_id: Option<&'a str>,
        week_start: Option<&'a str>,
        self_person_id: Option<&'a str>,
    ) -> RosterFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let bad = !valid_id(&actor.company_id)
            || !valid_id(&actor.user_id)
            || week_start.is_some_and(|w| !valid_monday(w))
            || department_id.is_some_and(|d| !valid_id(d))
            || self_person_id.is_some_and(|p| !valid_id(p));
        let (company, department, week, person, manager, can_manage, can_approve, user) = (
            actor.company_id.clone(),
            department_id.map(str::to_owned),
            week_start.map(str::to_owned),
            self_person_id.map(str::to_owned),
            actor.manager(),
            actor.can_manage(),
            actor.can_approve(),
            actor.user_id.clone(),
        );
        Box::pin(async move {
            if bad {
                return Err(invalid("ROSTER_WEEK", "Choose a valid Monday."));
            }
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (company, person, user) = (company.clone(), person.clone(), user.clone());
                let department = department.clone();
                let week_requested = week.clone();
                Box::pin(async move {
                    // Retained default: a missing week is the current Monday.
                    let week = match week_requested {
                        Some(week) => week,
                        None => {
                            let row = sqlx::query(SQL_ROSTER_TODAY)
                                .fetch_one(&mut *connection)
                                .await
                                .map_err(|_| unavailable())?;
                            let today: String = row.try_get("day").map_err(|_| unavailable())?;
                            monday_of(&today)
                                .ok_or_else(|| invalid("ROSTER_WEEK", "Choose a valid Monday."))
                                .map_err(PgTransactionError::Business)?
                        }
                    };
                    let Some(from) = add_days(&week, -35) else {
                        return Err(PgTransactionError::Business(invalid(
                            "ROSTER_WEEK",
                            "Choose a valid Monday.",
                        )));
                    };
                    let Some(to) = add_days(&week, 35) else {
                        return Err(PgTransactionError::Business(invalid(
                            "ROSTER_WEEK",
                            "Choose a valid Monday.",
                        )));
                    };
                    let Some(department) = department else {
                        return Ok(shape(
                            None,
                            week,
                            None,
                            Vec::new(),
                            Vec::new(),
                            Vec::new(),
                            Vec::new(),
                            Vec::new(),
                            Vec::new(),
                            can_manage,
                            can_approve,
                            person,
                        ));
                    };
                    let weeks = rows_json(
                        sqlx::query(SQL_ROSTER_WEEKS)
                            .bind(company.as_str())
                            .bind(department.as_str())
                            .bind(manager)
                            .bind(from.as_str())
                            .bind(to.as_str())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?,
                    )
                    .map_err(PgTransactionError::Business)?;
                    let ids: Vec<String> = weeks.iter().filter_map(week_id).collect();
                    let mut shifts = rows_json(
                        sqlx::query(SQL_ROSTER_SHIFTS)
                            .bind(&ids)
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?,
                    )
                    .map_err(PgTransactionError::Business)?;
                    let mut assignments = rows_json(
                        sqlx::query(SQL_ROSTER_ASSIGNMENTS)
                            .bind(&ids)
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?,
                    )
                    .map_err(PgTransactionError::Business)?;
                    // Retained: templates load only for roster managers.
                    let templates = if can_manage {
                        rows_json(
                            sqlx::query(SQL_ROSTER_TEMPLATES)
                                .bind(company.as_str())
                                .bind(department.as_str())
                                .fetch_all(&mut *connection)
                                .await
                                .map_err(|_| unavailable())?,
                        )
                        .map_err(PgTransactionError::Business)?
                    } else {
                        Vec::new()
                    };
                    let mut requests = rows_json(
                        sqlx::query(SQL_ROSTER_REQUESTS)
                            .bind(company.as_str())
                            .bind(department.as_str())
                            .bind(manager)
                            .bind(person.as_deref())
                            .bind(person.as_deref())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?,
                    )
                    .map_err(PgTransactionError::Business)?;
                    // Include referenced assignments/shifts outside the
                    // selected calendar range, as the retained assembly did.
                    for request in &requests {
                        for field in ["source_assignment_id", "target_assignment_id"] {
                            let Some(assignment_id) = request
                                .get(field)
                                .and_then(Value::as_str)
                                .filter(|id| valid_id(id))
                            else {
                                continue;
                            };
                            if assignments.iter().any(|row| {
                                row.get("id").and_then(Value::as_str) == Some(assignment_id)
                            }) {
                                continue;
                            }
                            let found = rows_json(
                                sqlx::query(SQL_ROSTER_DATA_ASSIGNMENT)
                                    .bind(assignment_id)
                                    .fetch_all(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable())?,
                            )
                            .map_err(PgTransactionError::Business)?;
                            assignments.extend(found);
                        }
                    }
                    for request in &requests {
                        let source_shift = request
                            .get("source_assignment_id")
                            .and_then(Value::as_str)
                            .and_then(|assignment_id| {
                                assignments.iter().find(|row| {
                                    row.get("id").and_then(Value::as_str) == Some(assignment_id)
                                })
                            })
                            .and_then(|row| row.get("shift_id"))
                            .and_then(Value::as_str)
                            .map(str::to_owned);
                        let mut wanted: Vec<String> = Vec::new();
                        if let Some(target) = request.get("target_shift_id").and_then(Value::as_str)
                        {
                            wanted.push(target.to_owned());
                        }
                        if let Some(source) = source_shift {
                            wanted.push(source);
                        }
                        for shift_id in wanted {
                            if shifts.iter().any(|row| {
                                row.get("id").and_then(Value::as_str) == Some(shift_id.as_str())
                            }) {
                                continue;
                            }
                            let found = rows_json(
                                sqlx::query(SQL_ROSTER_SHIFT)
                                    .bind(shift_id.as_str())
                                    .bind(company.as_str())
                                    .fetch_all(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable())?,
                            )
                            .map_err(PgTransactionError::Business)?;
                            let Some(shift) = found.into_iter().next() else {
                                return Err(PgTransactionError::Business(shift_not_found()));
                            };
                            shifts.push(shift);
                        }
                    }
                    for request in &mut requests {
                        let state = request
                            .get("state")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        let mut actions: Vec<&str> = Vec::new();
                        if roster_pending(&state) {
                            let own = is_participant(
                                &mut *connection,
                                company.as_str(),
                                user.as_str(),
                                request.get("requester_person_id"),
                            )
                            .await
                            .map_err(PgTransactionError::Business)?;
                            let coworker = is_participant(
                                &mut *connection,
                                company.as_str(),
                                user.as_str(),
                                request.get("coworker_person_id"),
                            )
                            .await
                            .map_err(PgTransactionError::Business)?;
                            if own {
                                actions.push("withdraw");
                            }
                            if coworker && state == "pending_coworker" {
                                actions.extend(["accept", "reject"]);
                            }
                            if can_approve && !own && !coworker && state == "pending_manager" {
                                actions.extend(["approve", "reject"]);
                            }
                        }
                        if let Some(object) = request.as_object_mut() {
                            object.insert("permittedActions".to_owned(), json!(actions));
                        }
                    }
                    let selected = weeks
                        .iter()
                        .find(|row| {
                            row.get("week_start").and_then(Value::as_str) == Some(week.as_str())
                        })
                        .cloned();
                    let week_key = selected
                        .as_ref()
                        .and_then(|row| row.get("id"))
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    let history = rows_json(
                        sqlx::query(SQL_ROSTER_HISTORY)
                            .bind(company.as_str())
                            .bind(department.as_str())
                            .bind(manager)
                            .bind(week_key.as_deref())
                            .bind(company.as_str())
                            .bind(person.as_deref())
                            .bind(person.as_deref())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?,
                    )
                    .map_err(PgTransactionError::Business)?;
                    Ok(shape(
                        Some(department),
                        week,
                        selected,
                        weeks,
                        templates,
                        shifts,
                        assignments,
                        requests,
                        history,
                        can_manage,
                        can_approve,
                        person,
                    ))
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

    #[test]
    fn statements_keep_the_retained_shapes() {
        assert!(SQL_ROSTER_WEEKS.contains("people_roster_weeks"));
        assert!(SQL_ROSTER_WEEKS.contains("week_start BETWEEN $4::date AND $5::date"));
        assert!(SQL_ROSTER_SHIFTS.contains("week_id=ANY($1::text[])"));
        assert!(SQL_ROSTER_ASSIGNMENTS.contains("person_name"));
        assert!(SQL_ROSTER_REQUESTS.contains("LIMIT 200"));
        assert!(SQL_ROSTER_HISTORY.contains("LIMIT 60"));
        assert!(SQL_ROSTER_DATA_ASSIGNMENT.contains("person_name"));
        assert!(SQL_ROSTER_SHIFT.contains("week_state"));
        assert!(SQL_ROSTER_PARTICIPANTS.contains("iam_same_person(user_id,$3,company_id)"));
        assert!(SQL_ROSTER_TODAY.contains("Asia/Bangkok"));
        for sql in [
            SQL_ROSTER_WEEKS,
            SQL_ROSTER_SHIFTS,
            SQL_ROSTER_ASSIGNMENTS,
            SQL_ROSTER_TEMPLATES,
            SQL_ROSTER_REQUESTS,
            SQL_ROSTER_HISTORY,
            SQL_ROSTER_DATA_ASSIGNMENT,
            SQL_ROSTER_SHIFT,
            SQL_ROSTER_PARTICIPANTS,
            SQL_ROSTER_TODAY,
        ] {
            assert!(!sql.contains('?'));
        }
    }

    #[test]
    fn shape_carries_every_retained_field() {
        let value = shape(
            Some("dept-1".into()),
            "2026-11-23".into(),
            None,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            true,
            false,
            Some("person-1".into()),
        );
        for key in [
            "asOf",
            "departments",
            "departmentId",
            "weekStart",
            "week",
            "weeks",
            "templates",
            "shifts",
            "assignments",
            "requests",
            "people",
            "history",
            "conflicts",
            "coverageGaps",
            "selfPersonId",
            "selfRosterRequired",
            "canManage",
            "canApprove",
        ] {
            assert!(value.get(key).is_some(), "missing {key}");
        }
        assert_eq!(value["canManage"], json!(true));
        assert_eq!(value["canApprove"], json!(false));
    }
}
