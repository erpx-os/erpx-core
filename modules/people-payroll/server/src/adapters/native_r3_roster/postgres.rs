//! sqlx execution of the People-owned roster data reads behind
//! `GET .../people/roster`.
//!
//! Each statement is a retained native read plan with `?` renumbered to
//! `$n`, wrapped in `to_jsonb(...)` so the raw row objects the TypeScript
//! handler returned are preserved: the People-owned
//! `people_payroll_rd_roster_data_*` plans, the Organization roster
//! department/gap plans (`roster_read_departments`/`roster_read_gaps`), the
//! Operations roster-staff and identity active-staff plans, and the
//! `people_payroll_rd_roster_*_issue` conflict plans. The retained
//! `rosterData` assembly order is preserved: staff, scoped departments and
//! selection, weeks/shifts/assignments, manager templates/people/coverage,
//! requests, history, then selected-week conflicts.

use super::application::{RosterFuture, RosterRead};
use super::domain::{
    RosterActor, add_days, invalid, monday_of, roster_pending, select_department, shift_not_found,
    staff_eligible, unavailable, valid_id, valid_monday,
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
/// Retained `roster_read_departments` plan (binds: actor department,
/// company x3, actor branch x2, actor department, manager, staff
/// department). The subtree walk is seeded by the actor's workspace
/// department; branch/department windows and the manager bypass stay
/// bound values, as retained.
pub const SQL_ROSTER_DEPARTMENTS: &str = "SELECT to_jsonb(d) row_json FROM (WITH RECURSIVE subtree AS (SELECT id FROM organization_nodes WHERE id=$1 AND company_id=$2 UNION ALL SELECT n.id FROM organization_nodes n JOIN subtree p ON n.parent_id=p.id WHERE n.company_id=$3 AND n.status='active') SELECT d.id,d.display_name name,d.branch_id,b.display_name branch_name FROM organization_nodes d LEFT JOIN organization_nodes b ON b.id=d.branch_id WHERE d.company_id=$4 AND d.kind='department' AND d.status='active' AND ($5::text IS NULL OR d.branch_id=$6) AND ($7::text IS NULL OR d.id IN (SELECT id FROM subtree)) AND ($8 OR d.id=$9) ORDER BY b.display_name,d.display_name) d";
/// Retained `roster_read_gaps` plan (binds: week_start, company,
/// department, then the five repeated week_start values).
pub const SQL_ROSTER_GAPS: &str = r#"SELECT to_jsonb(g) row_json FROM (SELECT p.id person_id,p.legal_name,e.id engagement_id,$1::date::text week_start
    FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id
    JOIN organization_positions pos ON pos.id=e.position_id AND pos.company_id=e.company_id AND pos.active=1 AND pos.roster_required=1
    WHERE p.company_id=$2 AND e.department_id=$3 AND p.status='active' AND p.merged_into_id IS NULL
      AND e.status='active' AND e.start_date::date<=($4::date+6) AND (e.end_date IS NULL OR e.end_date::date>=$5::date)
      AND EXISTS (SELECT 1 FROM generate_series(0,6) AS day_offset(offset_days)
        CROSS JOIN LATERAL (SELECT $6::date + day_offset.offset_days AS calendar_day) day
        WHERE (extract(isodow FROM day.calendar_day)<=5 OR NOT EXISTS (
          SELECT 1 FROM generate_series(0,6) AS weekday_offset(offset_days)
          CROSS JOIN LATERAL (SELECT $7::date + weekday_offset.offset_days AS calendar_day) weekday
          WHERE extract(isodow FROM weekday.calendar_day)<=5 AND weekday.calendar_day>=e.start_date::date
            AND (e.end_date IS NULL OR weekday.calendar_day<=e.end_date::date)))
        AND day.calendar_day>=e.start_date::date AND (e.end_date IS NULL OR day.calendar_day<=e.end_date::date)
        AND NOT EXISTS (SELECT 1 FROM (SELECT "id","number","employee_id","company_id","branch_id","start_date","days","handover_note","state","version","created_by","prepared_by","decided_by","decision_note","last_command_id","created_at","updated_at","department_id","person_id","engagement_id","leave_type_id","end_date","start_segment","end_segment","policy_version_id","calculated_units","calculation_snapshot","cancellation_state","evidence_policy_snapshot","evidence_due_at","evidence_version","submitted_at" FROM leave_requests) l LEFT JOIN (SELECT "id","user_id","company_id","branch_id","display_name","status","created_at","department_id","person_id" FROM employees) emp ON emp.id=l.employee_id AND emp.company_id=l.company_id
          WHERE l.company_id=e.company_id AND l.state='approved' AND coalesce(l.person_id,emp.person_id)=p.id
          AND (EXISTS (SELECT 1 FROM (SELECT "id","request_id","company_id","leave_date","segment","units","source" FROM leave_day_segments) ds WHERE ds.request_id=l.id AND ds.company_id=l.company_id AND ds.leave_date::date=day.calendar_day AND ds.segment='full')
            OR NOT EXISTS (SELECT 1 FROM (SELECT "id","request_id","company_id","leave_date","segment","units","source" FROM leave_day_segments) ds WHERE ds.request_id=l.id) AND day.calendar_day BETWEEN l.start_date::date AND coalesce(l.end_date::date,l.start_date::date+l.days::int-1)
              AND (day.calendar_day<>l.start_date::date OR l.start_segment='full') AND (l.end_date IS NULL OR day.calendar_day<>l.end_date::date OR l.end_segment='full'))))
      AND NOT EXISTS (SELECT 1 FROM (SELECT "id","shift_id","person_id","engagement_id","state","version" FROM people_roster_assignments) a JOIN (SELECT "id","week_id","template_id","name","local_date","start_time","end_time","starts_at","ends_at","capacity","state","version" FROM people_roster_shifts) s ON s.id=a.shift_id AND s.state='active'
        JOIN (SELECT "id","company_id","branch_id","department_id","week_start","timezone","state","version","created_by","published_by","created_at","updated_at" FROM people_roster_weeks) w ON w.id=s.week_id WHERE w.company_id=e.company_id AND w.department_id=e.department_id AND w.week_start=$8::date
        AND a.engagement_id=e.id AND a.state='assigned') ORDER BY p.legal_name,p.id) g"#;
/// Retained `operations_rd_roster_staff_people` plan (binds: company,
/// last date, first date, now, now, department).
pub const SQL_ROSTER_STAFF_PEOPLE: &str = r#"SELECT to_jsonb(s) row_json FROM (SELECT p.id person_id,p.user_id,p.legal_name,e.id engagement_id,e.version engagement_version,
  e.company_id,e.branch_id,e.department_id,e.worker_type,e.start_date,e.end_date,e.manager_person_id,e.level_id,l.name level_name,l.rank level_rank,l.level_number,e.position_id,pos.is_ceo,pos.roster_required,e.self_service_top_level
  FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id
  LEFT JOIN (SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id
  LEFT JOIN (SELECT "id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required" FROM organization_positions) pos ON pos.id=e.position_id AND pos.company_id=e.company_id AND pos.active=1
  WHERE p.company_id=$1 AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL
  AND e.status='active' AND e.start_date::date<=$2::date AND (e.end_date IS NULL OR e.end_date::date>=$3::date)
  AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a WHERE a.user_id=p.user_id AND a.company_id=p.company_id
    AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_from<=$4 AND a.valid_until>$5) AND e.department_id=$6 ORDER BY p.legal_name,e.start_date DESC,e.id) s"#;
/// Retained `pc_staff_active_person` plan (binds: company, now, now,
/// user). The retained `self()` helper maps any count other than one to
/// no staff for this read.
pub const SQL_ROSTER_ACTIVE_STAFF: &str = r#"SELECT to_jsonb(s) row_json FROM (SELECT p.id person_id,p.user_id,p.legal_name,e.id engagement_id,e.version engagement_version,
  e.company_id,e.branch_id,e.department_id,e.worker_type,e.start_date,e.end_date,e.manager_person_id,e.level_id,l.name level_name,l.rank level_rank,l.level_number,e.position_id,pos.is_ceo,pos.roster_required,e.self_service_top_level
  FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id
  LEFT JOIN (SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id
  LEFT JOIN (SELECT "id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required" FROM organization_positions) pos ON pos.id=e.position_id AND pos.company_id=e.company_id AND pos.active=1
  WHERE p.company_id=$1 AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL
  AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))
  AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a WHERE a.user_id=p.user_id AND a.company_id=p.company_id
    AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_from<=$2 AND a.valid_until>$3) AND iam_same_person(p.user_id,$4,p.company_id)) s"#;
/// Retained `rd_roster_issue_time` plan (binds: starts_at, timezone,
/// ends_at, timezone).
pub const SQL_ROSTER_ISSUE_TIME: &str = "SELECT to_char(to_timestamp($1::bigint/1000.0) AT TIME ZONE $2,'YYYY-MM-DD') first_day,to_char(to_timestamp(($3::bigint-1)/1000.0) AT TIME ZONE $4,'YYYY-MM-DD') last_day";
/// Retained `rd_roster_leave_issue` plan (binds: company, person,
/// last day, first day).
pub const SQL_ROSTER_LEAVE_ISSUE: &str = "SELECT l.id FROM leave_requests l LEFT JOIN employees e ON e.id=l.employee_id AND e.company_id=l.company_id WHERE l.company_id=$1 AND l.state='approved' AND coalesce(l.person_id,e.person_id)=$2 AND EXISTS(SELECT 1 FROM (SELECT ds.leave_date::date absence_date FROM leave_day_segments ds WHERE ds.request_id=l.id AND ds.company_id=l.company_id UNION ALL SELECT generate_series(l.start_date::date,coalesce(l.end_date::date,l.start_date::date+l.days::int-1),interval '1 day')::date WHERE NOT EXISTS(SELECT 1 FROM leave_day_segments ds WHERE ds.request_id=l.id)) absence WHERE absence_date<=$3::date AND absence_date>=$4::date) LIMIT 1";
/// Retained `rd_roster_overlap_issue` plan (binds: company, person,
/// ends_at, starts_at, excluded assignment array literal).
pub const SQL_ROSTER_OVERLAP_ISSUE: &str = "SELECT a.id FROM people_roster_assignments a JOIN people_roster_shifts s ON s.id=a.shift_id JOIN people_roster_weeks w ON w.id=s.week_id WHERE w.company_id=$1 AND a.person_id=$2 AND a.state='assigned' AND s.state='active' AND s.starts_at<$3 AND s.ends_at>$4 AND NOT (a.id=ANY($5::text[])) LIMIT 1";

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or_default()
}

/// Full retained `RosterData` shape, assembled in `data` below.
#[allow(clippy::too_many_arguments)]
fn shape(
    departments: Vec<Value>,
    department: Option<String>,
    week: String,
    selected: Option<Value>,
    weeks: Vec<Value>,
    templates: Vec<Value>,
    shifts: Vec<Value>,
    assignments: Vec<Value>,
    requests: Vec<Value>,
    people: Vec<Value>,
    history: Vec<Value>,
    conflicts: Vec<Value>,
    coverage_gaps: Vec<Value>,
    can_manage: bool,
    can_approve: bool,
    person: Option<String>,
    roster_required: bool,
) -> Value {
    json!({
        "asOf": now_ms(),
        "departments": departments,
        "departmentId": department,
        "weekStart": week,
        "week": selected,
        "weeks": weeks,
        "templates": templates,
        "shifts": shifts,
        "assignments": assignments,
        "requests": requests,
        "people": people,
        "history": history,
        "conflicts": conflicts,
        "coverageGaps": coverage_gaps,
        // Retained pairing: `selfPersonId` is set exactly when the staff
        // position requires a roster, and `selfRosterRequired` mirrors it.
        "selfPersonId": person,
        "selfRosterRequired": roster_required,
        "canManage": can_manage,
        "canApprove": can_approve,
    })
}

pub(crate) fn text<'a>(row: &'a Value, key: &str) -> Option<&'a str> {
    row.get(key).and_then(Value::as_str)
}

pub(crate) fn millis(row: &Value, key: &str) -> Option<i64> {
    row.get(key)
        .and_then(|value| value.as_i64().or_else(|| value.as_f64().map(|n| n as i64)))
}

/// Retained `rosterStaffPeople(company, department, first, last)` rows.
pub(crate) async fn staff_people(
    connection: &mut sqlx::PgConnection,
    company: &str,
    department: &str,
    first: &str,
    last: &str,
) -> Result<Vec<Value>, BusinessError> {
    let now = now_ms();
    rows_json(
        sqlx::query(SQL_ROSTER_STAFF_PEOPLE)
            .bind(company)
            .bind(last)
            .bind(first)
            .bind(now)
            .bind(now)
            .bind(department)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?,
    )
}

/// Retained `assignmentIssues` for one assigned person on one shift: the
/// ineligible-staff message short-circuits, otherwise engagement change,
/// engagement-date, approved-leave and overlap messages in that order.
pub(crate) async fn assignment_issues(
    connection: &mut sqlx::PgConnection,
    week: &Value,
    shift: &Value,
    person_id: &str,
    exclude: &[String],
    engagement_id: Option<&str>,
) -> Result<Vec<String>, BusinessError> {
    let company = text(week, "company_id").unwrap_or_default().to_owned();
    let department = text(week, "department_id").unwrap_or_default().to_owned();
    let timezone = text(week, "timezone").unwrap_or_default().to_owned();
    let local_date = text(shift, "local_date")
        .ok_or_else(unavailable)?
        .to_owned();
    let rows = staff_people(connection, &company, &department, &local_date, &local_date).await?;
    let Some(person) = staff_eligible(&rows, person_id, text(week, "branch_id")) else {
        return Ok(vec![
            "Choose staff whose active Position requires a roster in this department.".to_owned(),
        ]);
    };
    let person = person.clone();
    let mut issues: Vec<String> = Vec::new();
    if let Some(engagement_id) = engagement_id
        && text(&person, "engagement_id") != Some(engagement_id)
    {
        issues.push("The staff engagement changed; reassign this shift.".to_owned());
    }
    let (starts_at, ends_at) = (
        millis(shift, "starts_at").ok_or_else(unavailable)?,
        millis(shift, "ends_at").ok_or_else(unavailable)?,
    );
    let row = sqlx::query(SQL_ROSTER_ISSUE_TIME)
        .bind(starts_at)
        .bind(timezone.as_str())
        .bind(ends_at)
        .bind(timezone.as_str())
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let first_day: String = row.try_get("first_day").map_err(|_| unavailable())?;
    let last_day: String = row.try_get("last_day").map_err(|_| unavailable())?;
    let outside_start = text(&person, "start_date").is_some_and(|d| first_day.as_str() < d);
    let outside_end = text(&person, "end_date").is_some_and(|d| last_day.as_str() > d);
    if outside_start || outside_end {
        issues.push("Shift falls outside the staff engagement dates.".to_owned());
    }
    let leave = sqlx::query(SQL_ROSTER_LEAVE_ISSUE)
        .bind(company.as_str())
        .bind(person_id)
        .bind(last_day.as_str())
        .bind(first_day.as_str())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    if leave.is_some() {
        issues.push("Approved leave overlaps this shift.".to_owned());
    }
    let collision = sqlx::query(SQL_ROSTER_OVERLAP_ISSUE)
        .bind(company.as_str())
        .bind(person_id)
        .bind(ends_at)
        .bind(starts_at)
        .bind(format!("{{{}}}", exclude.join(",")))
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    if collision.is_some() {
        issues.push("Another assigned shift overlaps this time.".to_owned());
    }
    Ok(issues)
}

fn map_err(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub(crate) fn rows_json(rows: Vec<sqlx::postgres::PgRow>) -> Result<Vec<Value>, BusinessError> {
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
pub(crate) async fn is_participant(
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
        let (
            company,
            department,
            week,
            person,
            manager,
            can_manage,
            can_approve,
            user,
            actor_branch,
            actor_department,
        ) = (
            actor.company_id.clone(),
            department_id.map(str::to_owned),
            week_start.map(str::to_owned),
            self_person_id.map(str::to_owned),
            actor.manager(),
            actor.can_manage(),
            actor.can_approve(),
            actor.user_id.clone(),
            actor.branch_id.clone(),
            actor.department_id.clone(),
        );
        Box::pin(async move {
            if bad {
                return Err(invalid("ROSTER_WEEK", "Choose a valid Monday."));
            }
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (company, person, user) = (company.clone(), person.clone(), user.clone());
                let department = department.clone();
                let week_requested = week.clone();
                let actor_branch = actor_branch.clone();
                let actor_department = actor_department.clone();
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
                    // Retained `self()`/`departments()`/`department()`
                    // selection. The context-person header remains the
                    // fallback self identity when no unique active staff
                    // row resolves (composition-resolved pairing, see
                    // `mod.rs`); a resolved staff row wins.
                    let observed = now_ms();
                    let staff_rows = rows_json(
                        sqlx::query(SQL_ROSTER_ACTIVE_STAFF)
                            .bind(company.as_str())
                            .bind(observed)
                            .bind(observed)
                            .bind(user.as_str())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?,
                    )
                    .map_err(PgTransactionError::Business)?;
                    let staff = (staff_rows.len() == 1)
                        .then(|| staff_rows.into_iter().next())
                        .flatten();
                    let (self_person, roster_required) = match &staff {
                        Some(row)
                            if text(row, "roster_required") == Some("1")
                                || row.get("roster_required").and_then(Value::as_i64)
                                    == Some(1) =>
                        {
                            (text(row, "person_id").map(str::to_owned), true)
                        }
                        Some(_) => (None, false),
                        None => (person.clone(), person.is_some()),
                    };
                    let person = self_person.clone();
                    let staff_department = staff
                        .as_ref()
                        .and_then(|row| text(row, "department_id"))
                        .map(str::to_owned);
                    let departments = rows_json(
                        sqlx::query(SQL_ROSTER_DEPARTMENTS)
                            .bind(actor_department.as_deref())
                            .bind(company.as_str())
                            .bind(company.as_str())
                            .bind(company.as_str())
                            .bind(actor_branch.as_deref())
                            .bind(actor_branch.as_deref())
                            .bind(actor_department.as_deref())
                            .bind(manager)
                            .bind(staff_department.as_deref())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?,
                    )
                    .map_err(PgTransactionError::Business)?;
                    let selected_department = select_department(
                        &departments,
                        department.as_deref(),
                        staff_department.as_deref(),
                    )
                    .map_err(PgTransactionError::Business)?;
                    let Some(department) = selected_department else {
                        return Ok(shape(
                            departments,
                            None,
                            week,
                            None,
                            Vec::new(),
                            Vec::new(),
                            Vec::new(),
                            Vec::new(),
                            Vec::new(),
                            Vec::new(),
                            Vec::new(),
                            Vec::new(),
                            Vec::new(),
                            can_manage,
                            can_approve,
                            self_person,
                            roster_required,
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
                    // Retained: templates, assignable people and coverage
                    // gaps load only for roster managers.
                    let (templates, people, gap_weeks) = if can_manage {
                        let templates = rows_json(
                            sqlx::query(SQL_ROSTER_TEMPLATES)
                                .bind(company.as_str())
                                .bind(department.as_str())
                                .fetch_all(&mut *connection)
                                .await
                                .map_err(|_| unavailable())?,
                        )
                        .map_err(PgTransactionError::Business)?;
                        let week_end = add_days(&week, 6)
                            .ok_or_else(|| invalid("ROSTER_WEEK", "Choose a valid Monday."))
                            .map_err(PgTransactionError::Business)?;
                        let staff_rows = staff_people(
                            &mut *connection,
                            company.as_str(),
                            department.as_str(),
                            week.as_str(),
                            week_end.as_str(),
                        )
                        .await
                        .map_err(PgTransactionError::Business)?;
                        let people: Vec<Value> = staff_rows
                            .iter()
                            .filter(|row| {
                                row.get("roster_required").and_then(Value::as_i64) == Some(1)
                            })
                            .map(|row| {
                                json!({
                                    "person_id": text(row, "person_id"),
                                    "legal_name": text(row, "legal_name"),
                                    "engagement_id": text(row, "engagement_id"),
                                })
                            })
                            .collect();
                        let today_row = sqlx::query(SQL_ROSTER_TODAY)
                            .fetch_one(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        let today: String = today_row.try_get("day").map_err(|_| unavailable())?;
                        let current = monday_of(&today)
                            .ok_or_else(|| invalid("ROSTER_WEEK", "Choose a valid Monday."))
                            .map_err(PgTransactionError::Business)?;
                        let following = add_days(&current, 7)
                            .ok_or_else(|| invalid("ROSTER_WEEK", "Choose a valid Monday."))
                            .map_err(PgTransactionError::Business)?;
                        (templates, people, (current, following))
                    } else {
                        (Vec::new(), Vec::new(), (String::new(), String::new()))
                    };
                    let mut coverage_gaps: Vec<Value> = Vec::new();
                    if can_manage {
                        for gap_week in [gap_weeks.0.clone(), gap_weeks.1.clone()] {
                            let gaps = rows_json(
                                sqlx::query(SQL_ROSTER_GAPS)
                                    .bind(gap_week.as_str())
                                    .bind(company.as_str())
                                    .bind(department.as_str())
                                    .bind(gap_week.as_str())
                                    .bind(gap_week.as_str())
                                    .bind(gap_week.as_str())
                                    .bind(gap_week.as_str())
                                    .bind(gap_week.as_str())
                                    .fetch_all(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable())?,
                            )
                            .map_err(PgTransactionError::Business)?;
                            coverage_gaps.extend(gaps);
                        }
                    }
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
                    // Retained selected-week conflicts: over-capacity
                    // first per shift, then per-assignment issues for
                    // managers (all assignments) or the staff member
                    // themself.
                    let mut conflicts: Vec<Value> = Vec::new();
                    if let Some(selected_week) = &selected {
                        let selected_id = text(selected_week, "id").map(str::to_owned);
                        for shift in shifts
                            .iter()
                            .filter(|row| {
                                text(row, "week_id") == selected_id.as_deref()
                                    && text(row, "state") == Some("active")
                            })
                            .collect::<Vec<_>>()
                        {
                            let assigned: Vec<&Value> = assignments
                                .iter()
                                .filter(|row| {
                                    text(row, "shift_id") == text(shift, "id")
                                        && text(row, "state") == Some("assigned")
                                })
                                .collect();
                            let capacity = shift
                                .get("capacity")
                                .and_then(|value| {
                                    value.as_i64().or_else(|| value.as_f64().map(|n| n as i64))
                                })
                                .unwrap_or(0);
                            if assigned.len() as i64 > capacity {
                                conflicts.push(json!({
                                    "shiftId": text(shift, "id"),
                                    "message": "Required headcount is exceeded.",
                                }));
                            }
                            for assignment in assigned {
                                let person_id = text(assignment, "person_id");
                                if !manager && person_id != person.as_deref() {
                                    continue;
                                }
                                let Some(person_id) = person_id else {
                                    continue;
                                };
                                let assignment_id =
                                    text(assignment, "id").unwrap_or_default().to_owned();
                                let issues = assignment_issues(
                                    &mut *connection,
                                    selected_week,
                                    shift,
                                    person_id,
                                    &[assignment_id],
                                    text(assignment, "engagement_id"),
                                )
                                .await
                                .map_err(PgTransactionError::Business)?;
                                for message in issues {
                                    conflicts.push(json!({
                                        "shiftId": text(shift, "id"),
                                        "personId": person_id,
                                        "message": format!(
                                            "{}: {}",
                                            text(assignment, "person_name").unwrap_or_default(),
                                            message
                                        ),
                                    }));
                                }
                            }
                        }
                    }
                    Ok(shape(
                        departments,
                        Some(department),
                        week,
                        selected,
                        weeks,
                        templates,
                        shifts,
                        assignments,
                        requests,
                        people,
                        history,
                        conflicts,
                        coverage_gaps,
                        can_manage,
                        can_approve,
                        self_person,
                        roster_required,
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
        // Enrichment plans keep their retained tables and bind order.
        assert!(SQL_ROSTER_DEPARTMENTS.contains("WITH RECURSIVE subtree"));
        assert!(SQL_ROSTER_DEPARTMENTS.contains("d.kind='department'"));
        assert!(SQL_ROSTER_DEPARTMENTS.contains("($8 OR d.id=$9)"));
        assert!(SQL_ROSTER_GAPS.contains("people_roster_assignments"));
        assert!(SQL_ROSTER_GAPS.contains("w.week_start=$8::date"));
        assert!(SQL_ROSTER_GAPS.contains("pos.roster_required=1"));
        assert!(SQL_ROSTER_STAFF_PEOPLE.contains("e.department_id=$6"));
        assert!(SQL_ROSTER_STAFF_PEOPLE.contains("pos.roster_required"));
        assert!(SQL_ROSTER_ACTIVE_STAFF.contains("iam_same_person(p.user_id,$4,p.company_id)"));
        assert!(SQL_ROSTER_ISSUE_TIME.contains("AT TIME ZONE $2"));
        assert!(SQL_ROSTER_LEAVE_ISSUE.contains("l.state='approved'"));
        assert!(SQL_ROSTER_LEAVE_ISSUE.contains("absence_date<=$3::date"));
        assert!(SQL_ROSTER_OVERLAP_ISSUE.contains("NOT (a.id=ANY($5::text[]))"));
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
            SQL_ROSTER_DEPARTMENTS,
            SQL_ROSTER_GAPS,
            SQL_ROSTER_STAFF_PEOPLE,
            SQL_ROSTER_ACTIVE_STAFF,
            SQL_ROSTER_ISSUE_TIME,
            SQL_ROSTER_LEAVE_ISSUE,
            SQL_ROSTER_OVERLAP_ISSUE,
        ] {
            assert!(!sql.contains('?'), "{sql}");
            let mut depth = 0i32;
            let mut quoted = false;
            for ch in sql.chars() {
                if ch == '\'' {
                    quoted = !quoted;
                } else if !quoted && ch == '(' {
                    depth += 1;
                } else if !quoted && ch == ')' {
                    depth -= 1;
                }
                assert!(depth >= 0, "{sql}");
            }
            assert_eq!(depth, 0, "{sql}");
        }
    }

    #[test]
    fn shape_carries_every_retained_field() {
        let value = shape(
            vec![json!({"id": "dept-1"})],
            Some("dept-1".into()),
            "2026-11-23".into(),
            None,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            vec![json!({"person_id": "p-1"})],
            Vec::new(),
            vec![json!({"shiftId": "s-1", "message": "Required headcount is exceeded."})],
            vec![json!({"person_id": "p-2", "week_start": "2026-11-23"})],
            true,
            false,
            Some("person-1".into()),
            true,
        );
        assert_eq!(value["departments"][0]["id"], json!("dept-1"));
        assert_eq!(value["people"][0]["person_id"], json!("p-1"));
        assert_eq!(value["conflicts"][0]["shiftId"], json!("s-1"));
        assert_eq!(value["coverageGaps"][0]["week_start"], json!("2026-11-23"));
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
