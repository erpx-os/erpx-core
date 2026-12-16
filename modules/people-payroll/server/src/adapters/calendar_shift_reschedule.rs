//! Calendar roster-shift reschedule engine (phase-2b port, packet
//! OC604 §1.5).
//!
//! Faithful port of TS `rescheduleRosterShift`
//! (`application/people-roster.ts:163-205` plus its helpers `self`,
//! `department`, `shift`, `times`, `eligible`, `assignmentIssues`,
//! `validateAssignment`, `notice`, `history`, `invalidate`) and the
//! domain predicates in `domain/people-roster.ts` (`expected`,
//! `future`, `publishedReason`).
//!
//! Cross-owner facts are consumed as verbatim registry SQL copies
//! executed on the caller's connection (calendar_write_pg precedent),
//! so this crate gains no identity-access, operations, organization
//! or collaboration production edge:
//! - role gate: identity `pc_role_allows_query` plan SQL
//!   (`SELECT 1 WHERE iam_role_allows(?,?,?)`, identity-access
//!   `control_read_plan.rs`);
//! - active staff: identity `pc_staff_active_person` plan SQL
//!   (same file);
//! - staff eligibility: operations `operations_rd_roster_staff_people`
//!   (`native_operations_read_sql.rs`);
//! - departments: organization `roster_read_departments`
//!   (`organization_owner_write.rs`);
//! - notices: collaboration explicit notification INSERT
//!   (`notification_statement.rs` INSERT, `kind:"explicit"` semantics
//!   of `native-roster-notifications.ts` applyNotice).
//!
//! People-owned statements are the crate registries
//! `people_roster_stmt_2..6` (`native_command_sql.rs`), the
//! `people_payroll_rd_roster_*` reads (`native_read_sql.rs`) and
//! `pp_lock_roster_assignments` (`native_lock_sql.rs`), renumbered
//! `?`→`$n`. Row reads wrap the verbatim SQL in `to_jsonb(...)`
//! following the `native_r3_roster/postgres.rs` pattern; the
//! `RETURNING *` writes use a data-modifying CTE with the same wrap.
//! History/notice row ids are minted with `gen_random_uuid()::text`
//! (TS `identifiers.next()` = `crypto.randomUUID()`; the ids are
//! never returned to the caller).
//!
//! Guard order and error codes/messages/statuses mirror TS exactly.
//! The caller (calendar service) owns receipt replay, history for
//! the command itself, and the receipt commit; this engine writes
//! only the roster lock, shift/week rows, invalidations, roster
//! history and notices, then returns the receipt values.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{PgConnection, Row};

/// Actor mirror for the roster reschedule gate (packet §1.5).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RosterRescheduleActor {
    pub company_id: String,
    pub user_id: String,
    pub role: Option<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub beta: bool,
    pub permissions: Vec<String>,
}

/// One validated shift reschedule input.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RosterShiftRescheduleInput {
    pub id: String,
    pub expected_version: i64,
    pub date: String,
    pub start_time: String,
    pub end_time: String,
    pub reason: String,
}

/// Engine receipt; the calendar service maps it 1:1 onto its own
/// receipt shape (`{id, version: expected+1, status:"active", warnings:[]}`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RosterRescheduleReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
    pub warnings: Vec<String>,
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ROSTER_RESCHEDULE_UNAVAILABLE",
        "Roster shift reschedule is not available yet.",
    )
}

fn fail(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    fail(FailureKind::Forbidden, code, message)
}

fn not_found(code: &'static str, message: &'static str) -> BusinessError {
    fail(FailureKind::NotFound, code, message)
}

/// TS `fail()` default status is 409.
fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    fail(FailureKind::Conflict, code, message)
}

fn unprocessable(code: &'static str, message: &'static str) -> BusinessError {
    fail(FailureKind::InvalidInput, code, message)
}

const STAFF_ISSUE: &str =
    "Choose staff whose active Position requires a roster in this department.";
const ENGAGEMENT_ISSUE: &str = "The staff engagement changed; reassign this shift.";
const DATES_ISSUE: &str = "Shift falls outside the staff engagement dates.";
const LEAVE_ISSUE: &str = "Approved leave overlaps this shift.";
const OVERLAP_ISSUE: &str = "Another assigned shift overlaps this time.";

/// `hasPermission(actor, "roster.manage")` (platform-contracts
/// `permissions.ts`): the catalog entry is live, not identity-based
/// and carries no permitted scopes in the generated catalog, so the
/// decision is the snapshot list when present, else the built-in
/// role list. The mirror cannot distinguish an absent snapshot from
/// an empty one, so an empty list falls back to the role list; the
/// DB `iam_role_allows` probe still gates either way.
fn has_roster_manage(actor: &RosterRescheduleActor) -> bool {
    if !actor.permissions.is_empty() {
        return actor.permissions.iter().any(|p| p == "roster.manage");
    }
    matches!(
        actor.role.as_deref(),
        Some("holding_owner" | "hr_admin" | "people_manager" | "operations_manager")
    )
}

/// TS `expected(actual, supplied)`.
fn check_expected(actual: i64, supplied: i64) -> Result<(), BusinessError> {
    if actual != supplied {
        return Err(conflict(
            "ROSTER_CHANGED",
            "This roster changed. Refresh before trying again.",
        ));
    }
    Ok(())
}

/// TS `future(shift, now)`.
fn check_future(starts_at: i64, now: i64) -> Result<(), BusinessError> {
    if starts_at <= now {
        return Err(conflict(
            "ROSTER_STARTED",
            "A shift that has started can no longer be changed.",
        ));
    }
    Ok(())
}

/// TS `publishedReason(weekOrShift, reason)`.
fn check_published_reason(week_state: &str, reason: &str) -> Result<(), BusinessError> {
    if week_state == "published" && reason.trim().chars().count() < 3 {
        return Err(unprocessable(
            "ROSTER_REASON",
            "Explain the change to this published roster.",
        ));
    }
    Ok(())
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { y + 1 } else { y }, month, day)
}

/// TS `addDays(date, days)` over `YYYY-MM-DD` strings. An
/// unparseable date is returned unchanged (callers only pass
/// DB-validated week starts or input dates already window-checked
/// lexicographically, matching TS string-compare behavior).
fn add_days(date: &str, days: i64) -> String {
    let parse = |range: std::ops::Range<usize>| -> Option<i64> {
        let text = date.get(range)?;
        if text.bytes().all(|b| b.is_ascii_digit()) {
            text.parse().ok()
        } else {
            None
        }
    };
    if date.len() != 10 || date.as_bytes()[4] != b'-' || date.as_bytes()[7] != b'-' {
        return date.to_owned();
    }
    let (Some(year), Some(month), Some(day)) = (parse(0..4), parse(5..7), parse(8..10)) else {
        return date.to_owned();
    };
    let (year, month, day) = civil_from_days(days_from_civil(year, month, day) + days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// TS `` `{${ids.join(",")}}` `` text[] literal bind.
fn id_list(ids: &[String]) -> String {
    format!("{{{}}}", ids.join(","))
}

fn evidence_json(from: (&str, &str, &str), to: (&str, &str, &str)) -> String {
    let quoted = serde_json::to_string;
    format!(
        "{{\"from\":{{\"date\":{},\"startTime\":{},\"endTime\":{}}},\"to\":{{\"date\":{},\"startTime\":{},\"endTime\":{}}}}}",
        quoted(&from.0).unwrap_or_default(),
        quoted(&from.1).unwrap_or_default(),
        quoted(&from.2).unwrap_or_default(),
        quoted(&to.0).unwrap_or_default(),
        quoted(&to.1).unwrap_or_default(),
        quoted(&to.2).unwrap_or_default(),
    )
}

/// Joined `ROSTER_CONFLICT` message. `BusinessError` messages are
/// `&'static str` and the issue strings are a closed set, so the
/// join is resolved to the exact literal for the combination.
fn conflict_message(issues: &[&str]) -> &'static str {
    if issues == [STAFF_ISSUE] {
        return STAFF_ISSUE;
    }
    match (
        issues.contains(&ENGAGEMENT_ISSUE),
        issues.contains(&DATES_ISSUE),
        issues.contains(&LEAVE_ISSUE),
        issues.contains(&OVERLAP_ISSUE),
    ) {
        (true, true, true, true) => {
            "The staff engagement changed; reassign this shift. Shift falls outside the staff engagement dates. Approved leave overlaps this shift. Another assigned shift overlaps this time."
        }
        (true, true, true, false) => {
            "The staff engagement changed; reassign this shift. Shift falls outside the staff engagement dates. Approved leave overlaps this shift."
        }
        (true, true, false, true) => {
            "The staff engagement changed; reassign this shift. Shift falls outside the staff engagement dates. Another assigned shift overlaps this time."
        }
        (true, false, true, true) => {
            "The staff engagement changed; reassign this shift. Approved leave overlaps this shift. Another assigned shift overlaps this time."
        }
        (false, true, true, true) => {
            "Shift falls outside the staff engagement dates. Approved leave overlaps this shift. Another assigned shift overlaps this time."
        }
        (true, true, false, false) => {
            "The staff engagement changed; reassign this shift. Shift falls outside the staff engagement dates."
        }
        (true, false, true, false) => {
            "The staff engagement changed; reassign this shift. Approved leave overlaps this shift."
        }
        (true, false, false, true) => {
            "The staff engagement changed; reassign this shift. Another assigned shift overlaps this time."
        }
        (false, true, true, false) => {
            "Shift falls outside the staff engagement dates. Approved leave overlaps this shift."
        }
        (false, true, false, true) => {
            "Shift falls outside the staff engagement dates. Another assigned shift overlaps this time."
        }
        (false, false, true, true) => {
            "Approved leave overlaps this shift. Another assigned shift overlaps this time."
        }
        (true, false, false, false) => ENGAGEMENT_ISSUE,
        (false, true, false, false) => DATES_ISSUE,
        (false, false, true, false) => LEAVE_ISSUE,
        (false, false, false, true) => OVERLAP_ISSUE,
        (false, false, false, false) => STAFF_ISSUE,
    }
}

// Verbatim registry SQL, `?` renumbered to `$n` (see module doc).
/// Identity `pc_role_allows_query` (`SQL_ROLE_ALLOWS_QUERY`).
const SQL_ROLE_ALLOWS: &str = "SELECT 1 WHERE iam_role_allows($1,$2,$3)";
/// Identity `pc_staff_active_person` (`SQL_STAFF_ACTIVE_PERSON`),
/// binds company, now, now, user.
const SQL_STAFF_ACTIVE: &str = r#"SELECT to_jsonb(p) row_json FROM (SELECT p.id person_id,p.user_id,p.legal_name,e.id engagement_id,e.version engagement_version,
  e.company_id,e.branch_id,e.department_id,e.worker_type,e.start_date,e.end_date,e.manager_person_id,e.level_id,l.name level_name,l.rank level_rank,l.level_number,e.position_id,pos.is_ceo,pos.roster_required,e.self_service_top_level
  FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id
  LEFT JOIN (SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id
  LEFT JOIN (SELECT "id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required" FROM organization_positions) pos ON pos.id=e.position_id AND pos.company_id=e.company_id AND pos.active=1
  WHERE p.company_id=$1 AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL
  AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))
  AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a WHERE a.user_id=p.user_id AND a.company_id=p.company_id
    AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_from<=$2 AND a.valid_until>$3) AND iam_same_person(p.user_id,$4,p.company_id)) p"#;
/// Organization `roster_read_departments`.
const SQL_DEPARTMENTS: &str = r#"SELECT to_jsonb(d) row_json FROM (WITH RECURSIVE subtree AS (
    SELECT id FROM organization_nodes WHERE id=$1 AND company_id=$2
    UNION ALL SELECT n.id FROM organization_nodes n JOIN subtree p ON n.parent_id=p.id WHERE n.company_id=$3 AND n.status='active')
    SELECT d.id,d.display_name name,d.branch_id,b.display_name branch_name FROM organization_nodes d
    LEFT JOIN organization_nodes b ON b.id=d.branch_id
    WHERE d.company_id=$4 AND d.kind='department' AND d.status='active'
    AND ($5::text IS NULL OR d.branch_id=$6) AND ($7::text IS NULL OR d.id IN (SELECT id FROM subtree))
    AND ($8 OR d.id=$9) ORDER BY b.display_name,d.display_name) d"#;
/// People `people_payroll_rd_roster_shift` (`SQL_ROSTER_SHIFT`).
const SQL_SHIFT: &str = "SELECT to_jsonb(s) row_json FROM (SELECT s.*,w.company_id,w.branch_id,w.department_id,w.week_start,w.timezone,w.state week_state FROM people_roster_shifts s JOIN people_roster_weeks w ON w.id=s.week_id WHERE s.id=$1 AND w.company_id=$2) s";
/// People `people_payroll_rd_roster_times`.
const SQL_TIMES: &str = "SELECT (extract(epoch FROM ($1::timestamp AT TIME ZONE $2))*1000)::bigint starts_at, (extract(epoch FROM ($3::timestamp AT TIME ZONE $4))*1000)::bigint ends_at, to_char(($5::timestamp AT TIME ZONE $6) AT TIME ZONE $7,'YYYY-MM-DD HH24:MI') local_start, to_char(($8::timestamp AT TIME ZONE $9) AT TIME ZONE $10,'YYYY-MM-DD HH24:MI') local_end";
/// People lock `pp_lock_roster_assignments`.
const SQL_ASSIGNMENTS_LOCK: &str =
    "SELECT * FROM people_roster_assignments WHERE shift_id=$1 AND state='assigned' FOR UPDATE";
/// Operations `operations_rd_roster_staff_people`, binds company,
/// last date, first date, now, now, department.
const SQL_STAFF_PEOPLE: &str = r#"SELECT to_jsonb(p) row_json FROM (SELECT p.id person_id,p.user_id,p.legal_name,e.id engagement_id,e.version engagement_version,
  e.company_id,e.branch_id,e.department_id,e.worker_type,e.start_date,e.end_date,e.manager_person_id,e.level_id,l.name level_name,l.rank level_rank,l.level_number,e.position_id,pos.is_ceo,pos.roster_required,e.self_service_top_level
  FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id
  LEFT JOIN (SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id
  LEFT JOIN (SELECT "id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required" FROM organization_positions) pos ON pos.id=e.position_id AND pos.company_id=e.company_id AND pos.active=1
  WHERE p.company_id=$1 AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL
  AND e.status='active' AND e.start_date::date<=$2::date AND (e.end_date IS NULL OR e.end_date::date>=$3::date)
  AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a WHERE a.user_id=p.user_id AND a.company_id=p.company_id
    AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_from<=$4 AND a.valid_until>$5) AND e.department_id=$6 ORDER BY p.legal_name,e.start_date DESC,e.id) p"#;
/// People `people_payroll_rd_roster_issue_time`.
const SQL_ISSUE_TIME: &str = "SELECT to_char(to_timestamp($1::bigint/1000.0) AT TIME ZONE $2,'YYYY-MM-DD') first_day,to_char(to_timestamp(($3::bigint-1)/1000.0) AT TIME ZONE $4,'YYYY-MM-DD') last_day";
/// People `people_payroll_rd_roster_leave_issue`.
const SQL_LEAVE_ISSUE: &str = "SELECT l.id FROM leave_requests l LEFT JOIN employees e ON e.id=l.employee_id AND e.company_id=l.company_id WHERE l.company_id=$1 AND l.state='approved' AND coalesce(l.person_id,e.person_id)=$2 AND EXISTS(SELECT 1 FROM ( SELECT ds.leave_date::date absence_date FROM leave_day_segments ds WHERE ds.request_id=l.id AND ds.company_id=l.company_id UNION ALL SELECT generate_series(l.start_date::date,coalesce(l.end_date::date,l.start_date::date+l.days::int-1),interval '1 day')::date WHERE NOT EXISTS(SELECT 1 FROM leave_day_segments ds WHERE ds.request_id=l.id) ) absence WHERE absence_date<=$3::date AND absence_date>=$4::date) LIMIT 1";
/// People `people_payroll_rd_roster_overlap_issue`.
const SQL_OVERLAP_ISSUE: &str = "SELECT a.id FROM people_roster_assignments a JOIN people_roster_shifts s ON s.id=a.shift_id JOIN people_roster_weeks w ON w.id=s.week_id WHERE w.company_id=$1 AND a.person_id=$2 AND a.state='assigned' AND s.state='active' AND s.starts_at<$3 AND s.ends_at>$4 AND NOT (a.id=ANY($5::text[])) LIMIT 1";
/// People `people_payroll_rd_roster_notice`.
const SQL_NOTICE_USER: &str =
    "SELECT user_id FROM hr_people WHERE id=$1 AND company_id=$2 AND user_id IS NOT NULL";
/// People `people_roster_stmt_4` (company lock).
const SQL_LOCK_COMPANY: &str = "INSERT INTO people_roster_locks(company_id) VALUES($1) ON CONFLICT(company_id) DO UPDATE SET version=people_roster_locks.version+1";
/// People `people_roster_stmt_5` (shift update).
const SQL_UPDATE_SHIFT: &str = "UPDATE people_roster_shifts SET local_date=$1,start_time=$2,end_time=$3,starts_at=$4,ends_at=$5,version=version+1 WHERE id=$6";
/// People `people_roster_stmt_3` (request invalidation), CTE-wrapped
/// so `RETURNING *` rows arrive as `to_jsonb`.
const SQL_INVALIDATE: &str = "WITH upd AS (UPDATE people_roster_requests SET state='invalidated',decision_note='The referenced shift or assignment changed.',version=version+1,updated_at=$1\n    WHERE company_id=$2 AND state IN ('pending_coworker','pending_manager') AND id!=$3 AND (target_shift_id=ANY($4::text[]) OR source_assignment_id=ANY($5::text[]) OR target_assignment_id=ANY($6::text[])) RETURNING *) SELECT to_jsonb(u) row_json FROM upd u";
/// People `people_roster_stmt_6` (week bump), same CTE wrap.
const SQL_WEEK_BUMP: &str = "WITH upd AS (UPDATE people_roster_weeks SET version=version+1,updated_at=$1 WHERE id=$2 RETURNING *) SELECT to_jsonb(u) row_json FROM upd u";
/// People `people_roster_stmt_2` (history); the id bind is minted
/// by `gen_random_uuid()::text` in place of TS `identifiers.next()`.
const SQL_HISTORY: &str = "INSERT INTO people_roster_history(id,company_id,department_id,week_id,request_id,record_id,action,actor_id,reason,evidence_json,created_at) VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7,$8,$9,$10)";
/// Collaboration explicit notification INSERT (`notification_statement.rs`
/// INSERT const); binds company, user, record_type, record_id,
/// record_version, message, now. Id minted as above.
const SQL_NOTICE_INSERT: &str = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7) ON CONFLICT DO NOTHING";

#[derive(Clone, Debug)]
struct ShiftRow {
    id: String,
    week_id: String,
    name: String,
    local_date: String,
    start_time: String,
    end_time: String,
    starts_at: i64,
    ends_at: i64,
    version: i64,
    state: String,
    company_id: String,
    branch_id: Option<String>,
    department_id: String,
    week_start: String,
    timezone: String,
    week_state: String,
}

#[derive(Clone, Debug)]
struct StaffRow {
    person_id: String,
    branch_id: Option<String>,
    roster_required: i64,
    engagement_id: String,
    start_date: String,
    end_date: Option<String>,
}

#[derive(Clone, Debug)]
struct AssignmentRow {
    id: String,
    person_id: String,
    engagement_id: String,
}

#[derive(Clone, Debug)]
struct InvalidatedRow {
    id: String,
    department_id: String,
    version: i64,
    decision_note: String,
    requester_person_id: String,
    coworker_person_id: Option<String>,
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

fn text_field(row: &Value, key: &str) -> Result<String, BusinessError> {
    row.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(unavailable)
}

fn opt_text_field(row: &Value, key: &str) -> Result<Option<String>, BusinessError> {
    match row.get(key) {
        Some(Value::Null) | None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(unavailable()),
    }
}

fn int_field(row: &Value, key: &str) -> Result<i64, BusinessError> {
    row.get(key).and_then(Value::as_i64).ok_or_else(unavailable)
}

fn shift_from(row: &Value) -> Result<ShiftRow, BusinessError> {
    Ok(ShiftRow {
        id: text_field(row, "id")?,
        week_id: text_field(row, "week_id")?,
        name: text_field(row, "name")?,
        local_date: text_field(row, "local_date")?,
        start_time: text_field(row, "start_time")?,
        end_time: text_field(row, "end_time")?,
        starts_at: int_field(row, "starts_at")?,
        ends_at: int_field(row, "ends_at")?,
        version: int_field(row, "version")?,
        state: text_field(row, "state")?,
        company_id: text_field(row, "company_id")?,
        branch_id: opt_text_field(row, "branch_id")?,
        department_id: text_field(row, "department_id")?,
        week_start: text_field(row, "week_start")?,
        timezone: text_field(row, "timezone")?,
        week_state: text_field(row, "week_state")?,
    })
}

fn staff_from(row: &Value) -> Result<StaffRow, BusinessError> {
    Ok(StaffRow {
        person_id: text_field(row, "person_id")?,
        branch_id: opt_text_field(row, "branch_id")?,
        roster_required: int_field(row, "roster_required").unwrap_or(0),
        engagement_id: text_field(row, "engagement_id")?,
        start_date: text_field(row, "start_date")?,
        end_date: opt_text_field(row, "end_date")?,
    })
}

/// TS `readRescheduleRosterShift` (`pc_role_allows_query` first row).
async fn role_allows(
    connection: &mut PgConnection,
    actor: &RosterRescheduleActor,
) -> Result<bool, BusinessError> {
    let Some(role) = actor.role.as_deref() else {
        return Ok(false);
    };
    let found: Option<i32> = sqlx::query_scalar(SQL_ROLE_ALLOWS)
        .bind(role)
        .bind(&actor.company_id)
        .bind("roster.manage")
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(found.is_some())
}

/// TS `self(actor)`: active staff via `pc_staff_active_person`;
/// `STAFF_LINK_REQUIRED` (zero or multiple rows) maps to `None`.
/// Returns the staff department id when a staff row exists.
async fn active_staff_department(
    connection: &mut PgConnection,
    actor: &RosterRescheduleActor,
    now: i64,
) -> Result<Option<String>, BusinessError> {
    let rows = sqlx::query(SQL_STAFF_ACTIVE)
        .bind(&actor.company_id)
        .bind(now)
        .bind(now)
        .bind(&actor.user_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let rows = rows_json(rows)?;
    if rows.len() != 1 {
        return Ok(None);
    }
    opt_text_field(&rows[0], "department_id")
}

/// TS `departments(actor, staff, manager=true)` then `department()`
/// membership for `department_id`.
async fn require_department(
    connection: &mut PgConnection,
    actor: &RosterRescheduleActor,
    staff_department: Option<&str>,
    department_id: &str,
) -> Result<(), BusinessError> {
    let rows = sqlx::query(SQL_DEPARTMENTS)
        .bind(actor.department_id.as_deref())
        .bind(&actor.company_id)
        .bind(&actor.company_id)
        .bind(&actor.company_id)
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .bind(actor.department_id.as_deref())
        .bind(true)
        .bind(staff_department)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let found = rows_json(rows)?
        .iter()
        .any(|row| row.get("id").and_then(Value::as_str) == Some(department_id));
    if !found {
        return Err(forbidden(
            "ROSTER_SCOPE",
            "This department is outside your roster access.",
        ));
    }
    Ok(())
}

/// TS `shift(actor, id)`.
async fn read_shift(
    connection: &mut PgConnection,
    actor: &RosterRescheduleActor,
    id: &str,
) -> Result<ShiftRow, BusinessError> {
    let rows = sqlx::query(SQL_SHIFT)
        .bind(id)
        .bind(&actor.company_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let rows = rows_json(rows)?;
    match rows.first() {
        Some(row) => shift_from(row),
        None => Err(not_found("NOT_FOUND", "Shift not found.")),
    }
}

/// TS `times(date, start, end, timezone)`.
async fn read_times(
    connection: &mut PgConnection,
    date: &str,
    start: &str,
    end: &str,
    timezone: &str,
) -> Result<(i64, i64), BusinessError> {
    if start == end {
        return Err(unprocessable(
            "ROSTER_TIME",
            "Start and end times must differ.",
        ));
    }
    let finish = if end < start {
        add_days(date, 1)
    } else {
        date.to_owned()
    };
    let local_start = format!("{date} {start}");
    let local_end = format!("{finish} {end}");
    let row = sqlx::query(SQL_TIMES)
        .bind(&local_start)
        .bind(timezone)
        .bind(&local_end)
        .bind(timezone)
        .bind(&local_start)
        .bind(timezone)
        .bind(timezone)
        .bind(&local_end)
        .bind(timezone)
        .bind(timezone)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let valid = match &row {
        Some(row) => {
            let starts_at: Result<i64, BusinessError> =
                row.try_get("starts_at").map_err(|_| unavailable());
            let ends_at: Result<i64, BusinessError> =
                row.try_get("ends_at").map_err(|_| unavailable());
            let seen_start: Result<String, BusinessError> =
                row.try_get("local_start").map_err(|_| unavailable());
            let seen_end: Result<String, BusinessError> =
                row.try_get("local_end").map_err(|_| unavailable());
            match (starts_at, ends_at, seen_start, seen_end) {
                (Ok(starts_at), Ok(ends_at), Ok(seen_start), Ok(seen_end)) => {
                    seen_start == local_start && seen_end == local_end && ends_at > starts_at
                }
                _ => false,
            }
        }
        None => false,
    };
    if !valid {
        return Err(unprocessable(
            "ROSTER_TIME",
            "This local time does not exist in the roster timezone.",
        ));
    }
    let row = row.expect("validated above");
    let starts_at: i64 = row.try_get("starts_at").map_err(|_| unavailable())?;
    let ends_at: i64 = row.try_get("ends_at").map_err(|_| unavailable())?;
    Ok((starts_at, ends_at))
}

/// TS `readRescheduleRosterShift2` (lock read of assigned rows).
async fn read_assignments_locked(
    connection: &mut PgConnection,
    shift_id: &str,
) -> Result<Vec<AssignmentRow>, BusinessError> {
    let rows = sqlx::query(SQL_ASSIGNMENTS_LOCK)
        .bind(shift_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        out.push(AssignmentRow {
            id: row.try_get("id").map_err(|_| unavailable())?,
            person_id: row.try_get("person_id").map_err(|_| unavailable())?,
            engagement_id: row.try_get("engagement_id").map_err(|_| unavailable())?,
        });
    }
    Ok(out)
}

/// TS `eligible(week, personId, date)`: exactly one roster-required
/// staff row for the person in the week department/branch.
async fn eligible(
    connection: &mut PgConnection,
    week: &ShiftRow,
    person_id: &str,
    date: &str,
    now: i64,
) -> Result<StaffRow, BusinessError> {
    let rows = sqlx::query(SQL_STAFF_PEOPLE)
        .bind(&week.company_id)
        .bind(date)
        .bind(date)
        .bind(now)
        .bind(now)
        .bind(&week.department_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let mut matches = Vec::new();
    for row in rows_json(rows)? {
        let staff = staff_from(&row)?;
        if staff.person_id == person_id
            && staff.branch_id == week.branch_id
            && staff.roster_required == 1
        {
            matches.push(staff);
        }
    }
    if matches.len() != 1 {
        return Err(conflict("ROSTER_STAFF", STAFF_ISSUE));
    }
    Ok(matches.into_iter().next().expect("exactly one match"))
}

/// TS `assignmentIssues(week, shift, personId, exclude, engagementId)`.
async fn assignment_issues(
    connection: &mut PgConnection,
    week: &ShiftRow,
    shift: &ShiftRow,
    person_id: &str,
    exclude: &[String],
    engagement_id: Option<&str>,
    now: i64,
) -> Result<Vec<&'static str>, BusinessError> {
    let staff = match eligible(connection, week, person_id, &shift.local_date, now).await {
        Ok(staff) => staff,
        Err(error) if error.code == "ROSTER_STAFF" => return Ok(vec![STAFF_ISSUE]),
        Err(error) => return Err(error),
    };
    let mut issues = Vec::new();
    if let Some(engagement_id) = engagement_id
        && staff.engagement_id != engagement_id
    {
        issues.push(ENGAGEMENT_ISSUE);
    }
    let bounds = sqlx::query(SQL_ISSUE_TIME)
        .bind(shift.starts_at)
        .bind(&week.timezone)
        .bind(shift.ends_at)
        .bind(&week.timezone)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let first_day: String = bounds.try_get("first_day").map_err(|_| unavailable())?;
    let last_day: String = bounds.try_get("last_day").map_err(|_| unavailable())?;
    if first_day < staff.start_date
        || staff
            .end_date
            .as_deref()
            .is_some_and(|end| last_day.as_str() > end)
    {
        issues.push(DATES_ISSUE);
    }
    let leave: Option<String> = sqlx::query_scalar(SQL_LEAVE_ISSUE)
        .bind(&week.company_id)
        .bind(person_id)
        .bind(&last_day)
        .bind(&first_day)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    if leave.is_some() {
        issues.push(LEAVE_ISSUE);
    }
    let collision: Option<String> = sqlx::query_scalar(SQL_OVERLAP_ISSUE)
        .bind(&week.company_id)
        .bind(person_id)
        .bind(shift.ends_at)
        .bind(shift.starts_at)
        .bind(id_list(exclude))
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    if collision.is_some() {
        issues.push(OVERLAP_ISSUE);
    }
    Ok(issues)
}

/// TS `validateAssignment(week, shift, personId, exclude, engagementId)`:
/// issues fail as one `ROSTER_CONFLICT`; otherwise the eligible row
/// is re-read (TS calls `eligible` again after the issue checks).
async fn validate_assignment(
    connection: &mut PgConnection,
    week: &ShiftRow,
    shift: &ShiftRow,
    person_id: &str,
    exclude: &[String],
    engagement_id: Option<&str>,
    now: i64,
) -> Result<(), BusinessError> {
    let issues = assignment_issues(
        connection,
        week,
        shift,
        person_id,
        exclude,
        engagement_id,
        now,
    )
    .await?;
    if !issues.is_empty() {
        return Err(conflict("ROSTER_CONFLICT", conflict_message(&issues)));
    }
    eligible(connection, week, person_id, &shift.local_date, now).await?;
    Ok(())
}

/// TS `history(...)` over `people_roster_stmt_2`.
#[allow(clippy::too_many_arguments)]
async fn write_history(
    connection: &mut PgConnection,
    actor: &RosterRescheduleActor,
    department_id: &str,
    record_id: &str,
    action: &str,
    reason: &str,
    evidence: &str,
    week_id: Option<&str>,
    request_id: Option<&str>,
    now: i64,
) -> Result<(), BusinessError> {
    sqlx::query(SQL_HISTORY)
        .bind(&actor.company_id)
        .bind(department_id)
        .bind(week_id)
        .bind(request_id)
        .bind(record_id)
        .bind(action)
        .bind(&actor.user_id)
        .bind(reason)
        .bind(evidence)
        .bind(now)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(())
}

/// TS `notice(...)`: dedupe recipients, resolve each person to a
/// user, insert an explicit notification per resolved user. The
/// explicit planner's validity gate (collaboration
/// `explicit_notification_statement`) is applied before inserting.
#[allow(clippy::too_many_arguments)]
async fn write_notice(
    connection: &mut PgConnection,
    actor: &RosterRescheduleActor,
    record_type: &str,
    record_id: &str,
    version: i64,
    message: &str,
    person_ids: &[String],
    now: i64,
) -> Result<(), BusinessError> {
    let mut seen: Vec<&str> = Vec::new();
    for person_id in person_ids {
        if seen.contains(&person_id.as_str()) {
            continue;
        }
        seen.push(person_id.as_str());
        let user_id: Option<String> = sqlx::query_scalar(SQL_NOTICE_USER)
            .bind(person_id)
            .bind(&actor.company_id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        let Some(user_id) = user_id else {
            continue;
        };
        if actor.company_id.is_empty()
            || user_id.is_empty()
            || record_type.is_empty()
            || record_id.is_empty()
            || message.is_empty()
            || version <= 0
            || now <= 0
        {
            return Err(unavailable());
        }
        sqlx::query(SQL_NOTICE_INSERT)
            .bind(&actor.company_id)
            .bind(&user_id)
            .bind(record_type)
            .bind(record_id)
            .bind(version)
            .bind(message)
            .bind(now)
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
    }
    Ok(())
}

/// TS `invalidate(actor, shiftIds, assignmentIds)` (except = "").
async fn invalidate_requests(
    connection: &mut PgConnection,
    actor: &RosterRescheduleActor,
    shift_ids: &[String],
    assignment_ids: &[String],
    now: i64,
) -> Result<(), BusinessError> {
    let rows = sqlx::query(SQL_INVALIDATE)
        .bind(now)
        .bind(&actor.company_id)
        .bind("")
        .bind(id_list(shift_ids))
        .bind(id_list(assignment_ids))
        .bind(id_list(assignment_ids))
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let mut changed = Vec::new();
    for row in rows_json(rows)? {
        changed.push(InvalidatedRow {
            id: text_field(&row, "id")?,
            department_id: text_field(&row, "department_id")?,
            version: int_field(&row, "version")?,
            decision_note: text_field(&row, "decision_note")?,
            requester_person_id: text_field(&row, "requester_person_id")?,
            coworker_person_id: opt_text_field(&row, "coworker_person_id")?,
        });
    }
    for request in &changed {
        write_history(
            connection,
            actor,
            &request.department_id,
            &request.id,
            "request.invalidated",
            &request.decision_note,
            "{}",
            None,
            Some(&request.id),
            now,
        )
        .await?;
        let mut people = vec![request.requester_person_id.clone()];
        if let Some(coworker) = &request.coworker_person_id {
            people.push(coworker.clone());
        }
        write_notice(
            connection,
            actor,
            "roster_request",
            &request.id,
            request.version,
            "Your roster request needs to be submitted again because its shift changed.",
            &people,
            now,
        )
        .await?;
    }
    Ok(())
}

/// TS `rescheduleRosterShift(actor, input)` (`people-roster.ts:163-205`).
/// Runs on the caller's connection/unit; writes nothing itself beyond
/// the TS engine's own writes and returns the receipt values.
pub async fn reschedule_roster_shift_on(
    connection: &mut PgConnection,
    actor: &RosterRescheduleActor,
    input: &RosterShiftRescheduleInput,
    now: i64,
) -> Result<RosterRescheduleReceipt, BusinessError> {
    if actor.beta {
        return Err(forbidden(
            "ROSTER_UNAVAILABLE",
            "Rosters are unavailable in this workspace.",
        ));
    }
    if !has_roster_manage(actor) || !role_allows(connection, actor).await? {
        return Err(forbidden(
            "PERMISSION_REQUIRED",
            "Your selected role cannot perform this roster action.",
        ));
    }
    sqlx::query(SQL_LOCK_COMPANY)
        .bind(&actor.company_id)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let current = read_shift(connection, actor, &input.id).await?;
    let staff_department = active_staff_department(connection, actor, now).await?;
    require_department(
        connection,
        actor,
        staff_department.as_deref(),
        &current.department_id,
    )
    .await?;
    check_expected(current.version, input.expected_version)?;
    check_future(current.starts_at, now)?;
    check_published_reason(&current.week_state, &input.reason)?;
    if current.state != "active" {
        return Err(conflict("ROSTER_CHANGED", "The shift is no longer active."));
    }
    if input.date < current.week_start || input.date > add_days(&current.week_start, 6) {
        return Err(unprocessable(
            "ROSTER_DATE",
            "The shift must stay within its original roster week.",
        ));
    }
    let (starts_at, ends_at) = read_times(
        connection,
        &input.date,
        &input.start_time,
        &input.end_time,
        &current.timezone,
    )
    .await?;
    let mut next = current.clone();
    next.local_date.clone_from(&input.date);
    next.start_time.clone_from(&input.start_time);
    next.end_time.clone_from(&input.end_time);
    next.starts_at = starts_at;
    next.ends_at = ends_at;
    next.version += 1;
    check_future(next.starts_at, now)?;
    let assignments = read_assignments_locked(connection, &current.id).await?;
    let assignment_ids: Vec<String> = assignments.iter().map(|a| a.id.clone()).collect();
    for assignment in &assignments {
        validate_assignment(
            connection,
            &current,
            &next,
            &assignment.person_id,
            &assignment_ids,
            Some(&assignment.engagement_id),
            now,
        )
        .await?;
    }
    sqlx::query(SQL_UPDATE_SHIFT)
        .bind(&next.local_date)
        .bind(&next.start_time)
        .bind(&next.end_time)
        .bind(next.starts_at)
        .bind(next.ends_at)
        .bind(&next.id)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    invalidate_requests(connection, actor, &[next.id.clone()], &assignment_ids, now).await?;
    let week_rows = sqlx::query(SQL_WEEK_BUMP)
        .bind(now)
        .bind(&next.week_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let week_rows = rows_json(week_rows)?;
    let updated_week_version = match week_rows.first() {
        Some(row) => int_field(row, "version")?,
        None => return Err(unavailable()),
    };
    let evidence = evidence_json(
        (&current.local_date, &current.start_time, &current.end_time),
        (&next.local_date, &next.start_time, &next.end_time),
    );
    write_history(
        connection,
        actor,
        &current.department_id,
        &next.id,
        "shift.reschedule",
        &input.reason,
        &evidence,
        Some(&next.week_id),
        None,
        now,
    )
    .await?;
    if current.week_state == "published" {
        let people: Vec<String> = assignments.iter().map(|a| a.person_id.clone()).collect();
        let message = format!(
            "A published shift changed: {}, {}.",
            next.name, next.local_date
        );
        write_notice(
            connection,
            actor,
            "roster_week",
            &next.week_id,
            updated_week_version,
            &message,
            &people,
            now,
        )
        .await?;
    }
    Ok(RosterRescheduleReceipt {
        id: next.id,
        version: next.version,
        status: "active".to_owned(),
        warnings: Vec::new(),
    })
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Connection as _;

    // Persistence failures keep the stub's fail-closed code; pin it
    // so the mapping cannot drift silently.
    #[test]
    fn unavailable_pins_code_kind_and_message() {
        let error = unavailable();
        assert_eq!(error.code, "ROSTER_RESCHEDULE_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(
            error.message,
            "Roster shift reschedule is not available yet."
        );
    }

    #[test]
    fn mirror_defaults_are_empty() {
        let actor = RosterRescheduleActor::default();
        assert!(actor.company_id.is_empty() && !actor.beta && actor.permissions.is_empty());
        let input = RosterShiftRescheduleInput::default();
        assert!(input.id.is_empty() && input.expected_version == 0);
    }

    #[test]
    fn roster_manage_gate_snapshot_then_builtin_roles() {
        let mut actor = RosterRescheduleActor::default();
        actor.role = Some("hr_admin".to_owned());
        assert!(has_roster_manage(&actor));
        actor.role = Some("employee".to_owned());
        assert!(!has_roster_manage(&actor));
        actor.permissions = vec!["roster.read".to_owned()];
        actor.role = Some("hr_admin".to_owned());
        assert!(!has_roster_manage(&actor));
        actor.permissions = vec!["roster.manage".to_owned()];
        assert!(has_roster_manage(&actor));
    }

    #[test]
    fn domain_predicates_pin_retained_errors() {
        let error = check_expected(2, 1).unwrap_err();
        assert_eq!(error.code, "ROSTER_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(
            error.message,
            "This roster changed. Refresh before trying again."
        );
        assert!(check_expected(2, 2).is_ok());
        let error = check_future(100, 100).unwrap_err();
        assert_eq!(error.code, "ROSTER_STARTED");
        assert!(check_future(101, 100).is_ok());
        let error = check_published_reason("published", " no ").unwrap_err();
        assert_eq!(error.code, "ROSTER_REASON");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert!(check_published_reason("published", "long enough").is_ok());
        assert!(check_published_reason("draft", "no").is_ok());
    }

    #[test]
    fn add_days_crosses_month_year_and_leap_day() {
        assert_eq!(add_days("2026-01-27", 6), "2026-02-02");
        assert_eq!(add_days("2026-12-30", 6), "2027-01-05");
        assert_eq!(add_days("2028-02-28", 1), "2028-02-29");
        assert_eq!(add_days("2026-02-28", 1), "2026-03-01");
        assert_eq!(add_days("not-a-date", 1), "not-a-date");
    }

    #[test]
    fn evidence_and_id_list_match_ts_shapes() {
        assert_eq!(
            evidence_json(
                ("2026-01-26", "09:00", "17:00"),
                ("2026-01-27", "10:00", "18:00")
            ),
            "{\"from\":{\"date\":\"2026-01-26\",\"startTime\":\"09:00\",\"endTime\":\"17:00\"},\"to\":{\"date\":\"2026-01-27\",\"startTime\":\"10:00\",\"endTime\":\"18:00\"}}"
        );
        assert_eq!(id_list(&[]), "{}");
        assert_eq!(id_list(&["a".to_owned(), "b".to_owned()]), "{a,b}");
    }

    #[test]
    fn conflict_message_joins_closed_issue_set() {
        assert_eq!(conflict_message(&[STAFF_ISSUE]), STAFF_ISSUE);
        assert_eq!(
            conflict_message(&[ENGAGEMENT_ISSUE, LEAVE_ISSUE]),
            "The staff engagement changed; reassign this shift. Approved leave overlaps this shift."
        );
        assert_eq!(
            conflict_message(&[DATES_ISSUE, LEAVE_ISSUE, OVERLAP_ISSUE]),
            "Shift falls outside the staff engagement dates. Approved leave overlaps this shift. Another assigned shift overlaps this time."
        );
    }

    /// PG-gated engine exercise on a minimal schema (iam_* stubs,
    /// hr/organization/roster tables): happy-path reschedule
    /// (receipt, shift/week rows, history) plus the stale-version
    /// 409. Holds a tracked transaction (`begin_with`) so PG-side
    /// transaction checks see a real unit. Early-returns when
    /// `ERPX_TEST_ADMIN_URL` is unset (env-unset unit runs).
    #[tokio::test]
    async fn pg_gated_reschedule_runs_on_minimal_schema() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(1, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            sqlx::raw_sql(sqlx::AssertSqlSafe(
                "CREATE TABLE hr_people(id text PRIMARY KEY,user_id text,company_id text,legal_name text,preferred_name text,email text,phone text,country_code text,status text,version bigint,created_by text,created_at bigint,updated_at bigint,merged_into_id text,work_email text,work_phone text);\
                 CREATE TABLE hr_engagements(id text PRIMARY KEY,person_id text,company_id text,branch_id text,department_id text,worker_type text,employment_type text,status text,start_date text,end_date text,manager_person_id text,job_title text,currency text,version bigint,created_by text,created_at bigint,updated_at bigint,pay_group_id text,level_id text,position_id text,self_service_top_level integer);\
                 CREATE TABLE staff_levels(id text PRIMARY KEY,company_id text,code text,name text,rank integer,active integer,version bigint,created_at bigint,updated_at bigint,level_number integer);\
                 CREATE TABLE organization_positions(id text PRIMARY KEY,company_id text,branch_id text,department_id text,title text,level_id text,reports_to_position_id text,is_ceo integer,active integer,version bigint,created_by text,created_at bigint,updated_at bigint,requirements text,roster_required integer);\
                 CREATE TABLE assignments(id text PRIMARY KEY,user_id text,role text,modules_json text,company_id text,branch_id text,valid_from bigint,valid_until bigint,revoked_at bigint,version bigint,scope_kind text,scope_node_id text,parent_id text,source text,source_id text);\
                 CREATE TABLE organization_nodes(id text PRIMARY KEY,company_id text,parent_id text,status text,kind text,display_name text,branch_id text);\
                 CREATE TABLE people_roster_weeks(id text PRIMARY KEY,company_id text,branch_id text,department_id text,week_start text,timezone text,state text,version bigint NOT NULL DEFAULT 1,created_by text,created_at bigint,updated_at bigint);\
                 CREATE TABLE people_roster_shifts(id text PRIMARY KEY,week_id text,template_id text,name text,local_date text,start_time text,end_time text,starts_at bigint,ends_at bigint,capacity integer,version bigint NOT NULL DEFAULT 1,state text NOT NULL DEFAULT 'active');\
                 CREATE TABLE people_roster_assignments(id text PRIMARY KEY,shift_id text,person_id text,engagement_id text,state text NOT NULL DEFAULT 'assigned');\
                 CREATE TABLE people_roster_locks(company_id text PRIMARY KEY,version bigint NOT NULL DEFAULT 1);\
                 CREATE TABLE people_roster_history(id text PRIMARY KEY,company_id text,department_id text,week_id text,request_id text,record_id text,action text,actor_id text,reason text,evidence_json text,created_at bigint);\
                 CREATE TABLE people_roster_requests(id text PRIMARY KEY,company_id text,department_id text,state text,target_shift_id text,source_assignment_id text,target_assignment_id text,decision_note text,version bigint,updated_at bigint,requester_person_id text,coworker_person_id text);\
                 CREATE TABLE employees(id text PRIMARY KEY,company_id text,person_id text);\
                 CREATE TABLE leave_requests(id text PRIMARY KEY,company_id text,employee_id text,person_id text,state text,start_date text,end_date text,days integer);\
                 CREATE TABLE leave_day_segments(id text PRIMARY KEY,request_id text,company_id text,leave_date text);\
                 CREATE FUNCTION iam_role_allows(text,text,text) RETURNS boolean LANGUAGE sql AS $$SELECT true$$;\
                 CREATE FUNCTION iam_assignment_active(text,bigint) RETURNS boolean LANGUAGE sql AS $$SELECT true$$;\
                 CREATE FUNCTION iam_principal_active(text,text,bigint) RETURNS boolean LANGUAGE sql AS $$SELECT true$$;\
                 CREATE FUNCTION iam_same_person(text,text,text) RETURNS boolean LANGUAGE sql AS $$SELECT $1=$2$$;\
                 INSERT INTO hr_people(id,user_id,company_id,legal_name,status,merged_into_id) VALUES('person-actor','actor-1','company-1','Actor One','active',NULL),('person-1','staff-1','company-1','Staff One','active',NULL);\
                 INSERT INTO organization_positions(id,company_id,department_id,title,is_ceo,active,roster_required) VALUES('pos-1','company-1','dept-1','Operator',0,1,1);\
                 INSERT INTO hr_engagements(id,person_id,company_id,department_id,status,start_date,end_date,position_id) VALUES('eng-actor','person-actor','company-1','dept-1','active','2000-01-01',NULL,NULL),('eng-1','person-1','company-1','dept-1','active','2000-01-01',NULL,'pos-1');\
                 INSERT INTO assignments(id,user_id,company_id,valid_from,valid_until,revoked_at) VALUES('asg-actor','actor-1','company-1',0,4102444800000,NULL),('asg-staff','staff-1','company-1',0,4102444800000,NULL);\
                 INSERT INTO organization_nodes(id,company_id,parent_id,status,kind,display_name,branch_id) VALUES('dept-1','company-1',NULL,'active','department','People',NULL);\
                 INSERT INTO people_roster_weeks(id,company_id,branch_id,department_id,week_start,timezone,state,version) VALUES('week-1','company-1',NULL,'dept-1','2027-01-04','UTC','draft',1);\
                 INSERT INTO people_roster_shifts(id,week_id,name,local_date,start_time,end_time,starts_at,ends_at,version,state) VALUES('shift-1','week-1','Morning','2027-01-05','09:00','17:00',1799139600000,1799168400000,1,'active');\
                 INSERT INTO people_roster_assignments(id,shift_id,person_id,engagement_id,state) VALUES('ra-1','shift-1','person-1','eng-1','assigned')",
            ))
            .execute(&mut *connection)
            .await
            .unwrap();

            let actor = RosterRescheduleActor {
                company_id: "company-1".into(),
                user_id: "actor-1".into(),
                role: Some("hr_admin".into()),
                ..Default::default()
            };
            let input = RosterShiftRescheduleInput {
                id: "shift-1".into(),
                expected_version: 1,
                date: "2027-01-06".into(),
                start_time: "10:00".into(),
                end_time: "18:00".into(),
                reason: "Coverage change".into(),
            };
            const NOW: i64 = 1_798_761_600_000;

            let mut tx = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let receipt = reschedule_roster_shift_on(&mut tx, &actor, &input, NOW)
                .await
                .unwrap();
            assert_eq!(receipt.id, "shift-1");
            assert_eq!(receipt.version, 2);
            assert_eq!(receipt.status, "active");
            assert!(receipt.warnings.is_empty());

            let (local_date, start_time, shift_version): (String, String, i64) =
                sqlx::query_as(
                    "SELECT local_date,start_time,version FROM people_roster_shifts WHERE id='shift-1'",
                )
                .fetch_one(&mut *tx)
                .await
                .unwrap();
            assert_eq!(
                (local_date.as_str(), start_time.as_str(), shift_version),
                ("2027-01-06", "10:00", 2)
            );
            let week_version: i64 = sqlx::query_scalar(
                "SELECT version FROM people_roster_weeks WHERE id='week-1'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(week_version, 2);
            let history: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM people_roster_history WHERE record_id='shift-1' AND action='shift.reschedule'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(history, 1);

            // Stale expected_version now conflicts (409).
            let error = reschedule_roster_shift_on(&mut tx, &actor, &input, NOW)
                .await
                .unwrap_err();
            assert_eq!(error.code, "ROSTER_CHANGED");
            assert_eq!(error.kind, FailureKind::Conflict);
            tx.commit().await.unwrap();
        })
        .await;
    }
}
