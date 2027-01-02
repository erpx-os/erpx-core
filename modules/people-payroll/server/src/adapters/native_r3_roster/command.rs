//! Owner-local roster POST command engine: the retained
//! `applyCommand` body (`application/people-roster.ts:316-479` minus
//! replay `:319-320` and commit `:478`) executed on the caller's
//! connection, following the `calendar_shift_reschedule` precedent
//! (caller owns the purchase-cast transaction, receipt replay and
//! receipt commit; this engine writes roster rows only).
//!
//! Every branch, guard order and error code/message/status mirrors
//! TS exactly. Reads reuse the delivered GET helpers/plans in
//! `postgres`; command-only statements are verbatim registry copies
//! (`native_read_sql.rs` `people_payroll_rd_roster_*`,
//! `native_command_sql.rs` `people_roster_stmt_*`,
//! `native_lock_sql.rs` `pp_lock_roster_*`) with `?` renumbered to
//! `$n`, reads wrapped in `to_jsonb(row)` and `RETURNING *` writes
//! wrapped in a data-modifying CTE. Cross-owner facts are consumed
//! as verbatim plan copies on this connection: identity
//! `pc_role_allows_query`, organization `roster_read_notify_managers`
//! and the collaboration explicit-notification INSERT (ids minted
//! with `uuid` v4, the digest of TS `identifiers.next()`).
//!
//! The caller must run this on a serializable transaction: the
//! company lock bump (stmt_7) serializes capacity/overlap checks
//! across weeks, as retained.

use super::domain::{
    RosterActor, add_days, conflict, date_diff_days, expected, forbidden, future, int_value,
    invalid, published_reason, roster_pending, roster_request_not_found, roster_week_not_found,
    scope_error, shift_not_found, staff_eligible, unavailable, unprocessable, valid_monday,
    validate_roster_command,
};
use super::postgres::{
    SQL_ROSTER_ACTIVE_STAFF, SQL_ROSTER_DEPARTMENTS, SQL_ROSTER_GAPS, SQL_ROSTER_SHIFT,
    assignment_issues, is_participant, millis, now_ms, rows_json, staff_people, text,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

/// Engine result for the composition wrapper: the retained `Result`
/// value plus the commit inputs (`recordId`, `version` is in the
/// result, scope department). Replay/commit stay with the wrapper.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RosterCommandOutcome {
    pub result: Value,
    pub record_id: String,
    pub department_id: String,
}

/// Identity `pc_role_allows_query` (binds role, company, permission).
pub const SQL_ROSTER_ROLE_ALLOWS: &str = "SELECT 1 WHERE iam_role_allows($1,$2,$3)";
/// `people_payroll_rd_roster_week` (binds company, id per SQL text).
pub const SQL_ROSTER_WEEK_BY_ID: &str = "SELECT to_jsonb(w) row_json FROM (SELECT * FROM people_roster_weeks WHERE company_id=$1 AND id=$2) w";
/// `people_payroll_rd_roster_times` (10 binds; see `times`).
pub const SQL_ROSTER_TIMES: &str = "SELECT (extract(epoch FROM ($1::timestamp AT TIME ZONE $2))*1000)::bigint starts_at, (extract(epoch FROM ($3::timestamp AT TIME ZONE $4))*1000)::bigint ends_at, to_char(($5::timestamp AT TIME ZONE $6) AT TIME ZONE $7,'YYYY-MM-DD HH24:MI') local_start, to_char(($8::timestamp AT TIME ZONE $9) AT TIME ZONE $10,'YYYY-MM-DD HH24:MI') local_end";
/// `people_payroll_rd_roster_capacity` (binds shift, exclude list).
pub const SQL_ROSTER_CAPACITY: &str = "SELECT to_jsonb(c) row_json FROM (SELECT count(*)::int n FROM people_roster_assignments WHERE shift_id=$1 AND state='assigned' AND NOT(id=ANY($2::text[]))) c";
/// `people_payroll_rd_roster_notice` (binds person, company).
pub const SQL_ROSTER_NOTICE_USER: &str =
    "SELECT user_id FROM hr_people WHERE id=$1 AND company_id=$2 AND user_id IS NOT NULL";
/// `people_payroll_rd_roster_template` (binds id, company, department).
pub const SQL_ROSTER_TEMPLATE_BY_ID: &str = "SELECT to_jsonb(t) row_json FROM (SELECT * FROM people_roster_templates WHERE id=$1 AND company_id=$2 AND department_id=$3) t";
/// `people_payroll_rd_roster_timezone` (binds timezone).
pub const SQL_ROSTER_TIMEZONE: &str = "SELECT 1 FROM pg_timezone_names WHERE name=$1";
/// `people_payroll_rd_roster_week_exists` (company, department, week).
pub const SQL_ROSTER_WEEK_EXISTS: &str = "SELECT 1 FROM people_roster_weeks WHERE company_id=$1 AND department_id=$2 AND week_start=$3::date";
/// `people_payroll_rd_roster_template_active` (id, company, department).
pub const SQL_ROSTER_TEMPLATE_ACTIVE: &str = "SELECT 1 FROM people_roster_templates WHERE id=$1 AND company_id=$2 AND department_id=$3 AND active";
/// `people_payroll_rd_roster_shifts_active_order` (binds week id).
pub const SQL_ROSTER_SHIFTS_ACTIVE_ORDER: &str = "SELECT to_jsonb(s) row_json FROM (SELECT * FROM people_roster_shifts WHERE week_id=$1 AND state='active' ORDER BY starts_at,id) s";
/// `people_payroll_rd_roster_shifts_active` (binds week id).
pub const SQL_ROSTER_SHIFTS_ACTIVE: &str = "SELECT to_jsonb(s) row_json FROM (SELECT * FROM people_roster_shifts WHERE week_id=$1 AND state='active') s";
/// `people_payroll_rd_roster_assignment_by_id` (binds assignment id).
pub const SQL_ROSTER_ASSIGNMENT_BY_ID: &str =
    "SELECT to_jsonb(a) row_json FROM (SELECT * FROM people_roster_assignments WHERE id=$1) a";
/// `people_payroll_rd_roster_assignment_by_shift` (binds shift id).
pub const SQL_ROSTER_ASSIGNMENT_BY_SHIFT: &str = "SELECT to_jsonb(a) row_json FROM (SELECT * FROM people_roster_assignments WHERE shift_id=$1 AND state='assigned') a";
/// `people_payroll_rd_roster_request` (binds company, id per SQL text).
pub const SQL_ROSTER_REQUEST_BY_ID: &str = "SELECT to_jsonb(r) row_json FROM (SELECT * FROM people_roster_requests WHERE company_id=$1 AND id=$2) r";
/// `people_payroll_rd_roster_request_pending` (company, requester, shift).
pub const SQL_ROSTER_REQUEST_PENDING: &str = "SELECT 1 FROM people_roster_requests WHERE company_id=$1 AND requester_person_id=$2 AND target_shift_id=$3 AND state IN ('pending_coworker','pending_manager')";
/// Organization `roster_read_notify_managers` (binds department,
/// company x3, now, now, branch, exclude list).
pub const SQL_ROSTER_NOTIFY_MANAGERS: &str = r#"SELECT to_jsonb(m) row_json FROM (WITH RECURSIVE ancestors AS (
    SELECT id,parent_id FROM organization_nodes WHERE id=$1 AND company_id=$2
    UNION ALL SELECT n.id,n.parent_id FROM organization_nodes n JOIN ancestors c ON n.id=c.parent_id WHERE n.company_id=$3 AND n.status='active')
    SELECT DISTINCT a.user_id FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a WHERE a.company_id=$4 AND iam_assignment_active(a.id,$5) AND iam_principal_active(a.user_id,a.company_id,$6) AND iam_role_allows(a.role,a.company_id,'roster.approve')
    AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=$7 OR a.scope_kind='department' AND a.scope_node_id IN (SELECT id FROM ancestors))
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p WHERE p.id=ANY($8::text[]) AND iam_same_person(p.user_id,a.user_id,p.company_id))) m"#;
/// Lock `pp_lock_roster_assignments` (binds shift id).
pub const SQL_ROSTER_LOCK_ASSIGNMENTS: &str =
    "SELECT * FROM people_roster_assignments WHERE shift_id=$1 AND state='assigned' FOR UPDATE";
/// Lock `pp_lock_roster_person` (binds person id, company).
pub const SQL_ROSTER_LOCK_PERSON: &str =
    "SELECT id FROM hr_people WHERE id=$1 AND company_id=$2 FOR UPDATE";
/// Lock `pp_lock_roster_shifts` (binds shift id list).
pub const SQL_ROSTER_LOCK_SHIFTS: &str =
    "SELECT id FROM people_roster_shifts WHERE id=ANY($1::text[]) ORDER BY id FOR UPDATE";

/// `people_roster_stmt_7`/`stmt_4` company lock bump (binds company).
pub const SQL_ROSTER_LOCK_COMPANY: &str = "INSERT INTO people_roster_locks(company_id) VALUES($1) ON CONFLICT(company_id) DO UPDATE SET version=people_roster_locks.version+1";
/// `people_roster_stmt_1` assignment insert (id, shift, person, engagement).
pub const SQL_ROSTER_ASSIGN_INSERT: &str = "INSERT INTO people_roster_assignments(id,shift_id,person_id,engagement_id) VALUES($1,$2,$3,$4)";
/// `people_roster_stmt_2` history insert (11 binds; id minted here
/// as TS `identifiers.next()`).
pub const SQL_ROSTER_HISTORY_INSERT: &str = "INSERT INTO people_roster_history(id,company_id,department_id,week_id,request_id,record_id,action,actor_id,reason,evidence_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)";
/// `people_roster_stmt_3` request invalidation, CTE-wrapped so
/// `RETURNING *` rows arrive as `to_jsonb` (binds now, company,
/// except id, target shifts, source assignments, target assignments).
pub const SQL_ROSTER_INVALIDATE: &str = "WITH upd AS (UPDATE people_roster_requests SET state='invalidated',decision_note='The referenced shift or assignment changed.',version=version+1,updated_at=$1\n    WHERE company_id=$2 AND state IN ('pending_coworker','pending_manager') AND id!=$3 AND (target_shift_id=ANY($4::text[]) OR source_assignment_id=ANY($5::text[]) OR target_assignment_id=ANY($6::text[])) RETURNING *) SELECT to_jsonb(u) row_json FROM upd u";
/// `people_roster_stmt_8` template upsert (11 binds).
pub const SQL_ROSTER_TEMPLATE_UPSERT: &str = "INSERT INTO people_roster_templates(id,company_id,department_id,name,start_time,end_time,capacity,active,version,created_by,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)\n        ON CONFLICT(id) DO UPDATE SET name=excluded.name,start_time=excluded.start_time,end_time=excluded.end_time,capacity=excluded.capacity,active=excluded.active,version=excluded.version,updated_at=excluded.updated_at";
/// `people_roster_stmt_9` week insert (9 binds).
pub const SQL_ROSTER_WEEK_INSERT: &str = "INSERT INTO people_roster_weeks(id,company_id,branch_id,department_id,week_start,timezone,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5::date,$6,$7,$8,$9)";
/// `people_roster_stmt_10` shift insert (10 binds).
pub const SQL_ROSTER_SHIFT_INSERT: &str = "INSERT INTO people_roster_shifts(id,week_id,template_id,name,local_date,start_time,end_time,starts_at,ends_at,capacity) VALUES($1,$2,$3,$4,$5::date,$6,$7,$8,$9,$10)";
/// `people_roster_stmt_11` week publish (published_by, now, week id).
pub const SQL_ROSTER_WEEK_PUBLISH: &str = "UPDATE people_roster_weeks SET state='published',published_by=$1,version=version+1,updated_at=$2 WHERE id=$3";
/// `people_roster_stmt_12` shift upsert (11 binds).
pub const SQL_ROSTER_SHIFT_UPSERT: &str = "INSERT INTO people_roster_shifts(id,week_id,template_id,name,local_date,start_time,end_time,starts_at,ends_at,capacity,version) VALUES($1,$2,$3,$4,$5::date,$6,$7,$8,$9,$10,$11)\n        ON CONFLICT(id) DO UPDATE SET template_id=excluded.template_id,name=excluded.name,local_date=excluded.local_date,start_time=excluded.start_time,end_time=excluded.end_time,starts_at=excluded.starts_at,ends_at=excluded.ends_at,capacity=excluded.capacity,version=excluded.version";
/// `people_roster_stmt_13`/`stmt_16` release assignments by shift.
pub const SQL_ROSTER_RELEASE_BY_SHIFT: &str = "UPDATE people_roster_assignments SET state='released',version=version+1 WHERE shift_id=$1 AND state='assigned'";
/// `people_roster_stmt_14` week bump (now, week id).
pub const SQL_ROSTER_WEEK_BUMP: &str =
    "UPDATE people_roster_weeks SET version=version+1,updated_at=$1 WHERE id=$2";
/// `people_roster_stmt_17` week bump returning, CTE-wrapped.
pub const SQL_ROSTER_WEEK_BUMP_RETURNING: &str = "WITH upd AS (UPDATE people_roster_weeks SET version=version+1,updated_at=$1 WHERE id=$2 RETURNING *) SELECT to_jsonb(u) row_json FROM upd u";
/// `people_roster_stmt_15` shift cancel (binds shift id).
pub const SQL_ROSTER_SHIFT_CANCEL: &str =
    "UPDATE people_roster_shifts SET state='cancelled',version=version+1 WHERE id=$1";
/// `people_roster_stmt_18` request insert (16 binds).
pub const SQL_ROSTER_REQUEST_INSERT: &str = "INSERT INTO people_roster_requests(id,company_id,department_id,kind,requester_person_id,coworker_person_id,source_assignment_id,source_version,target_shift_id,target_assignment_id,target_version,state,reason,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16)";
/// `people_roster_stmt_19` release one assignment (binds id).
pub const SQL_ROSTER_RELEASE_BY_ID: &str =
    "UPDATE people_roster_assignments SET state='released',version=version+1 WHERE id=$1";
/// `people_roster_stmt_20` week bump by id list (now, `{ids}`).
pub const SQL_ROSTER_WEEK_BUMP_MANY: &str =
    "UPDATE people_roster_weeks SET version=version+1,updated_at=$1 WHERE id=ANY($2::text[])";
/// `people_roster_stmt_21` request decision (state, note, decision,
/// accepted_by, decided_by, now, request id).
pub const SQL_ROSTER_REQUEST_DECIDE: &str = "UPDATE people_roster_requests SET state=$1,decision_note=$2,accepted_by=CASE WHEN $3='accept' THEN $4 ELSE accepted_by END,decided_by=$5,version=version+1,updated_at=$6 WHERE id=$7";
/// Collaboration explicit-notification INSERT (id minted as TS
/// `identifiers.next()`); validity gate mirrors the planner's.
pub const SQL_ROSTER_NOTICE_INSERT: &str = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT DO NOTHING";

const STAFF_ISSUE: &str =
    "Choose staff whose active Position requires a roster in this department.";
const ENGAGEMENT_ISSUE: &str = "The staff engagement changed; reassign this shift.";
const DATES_ISSUE: &str = "Shift falls outside the staff engagement dates.";
const LEAVE_ISSUE: &str = "Approved leave overlaps this shift.";
const OVERLAP_ISSUE: &str = "Another assigned shift overlaps this time.";

/// TS `` `{${ids.join(",")}}` `` text[] literal bind.
fn id_list(ids: &[String]) -> String {
    format!("{{{}}}", ids.join(","))
}

fn opt_millis(row: &Value, key: &str) -> Option<i64> {
    match row.get(key) {
        Some(Value::Null) | None => None,
        Some(value) => value.as_i64().or_else(|| value.as_f64().map(|n| n as i64)),
    }
}

fn need_millis(row: &Value, key: &str) -> Result<i64, BusinessError> {
    millis(row, key).ok_or_else(unavailable)
}

fn need_text(row: &Value, key: &str) -> Result<String, BusinessError> {
    text(row, key).map(str::to_owned).ok_or_else(unavailable)
}

/// Joined `ROSTER_CONFLICT` message over the closed issue set
/// (`BusinessError` messages are `&'static str`).
fn conflict_message(issues: &[String]) -> &'static str {
    let has = |issue: &str| issues.iter().any(|value| value == issue);
    let parts: [(&str, bool); 5] = [
        (ENGAGEMENT_ISSUE, has(ENGAGEMENT_ISSUE)),
        (DATES_ISSUE, has(DATES_ISSUE)),
        (LEAVE_ISSUE, has(LEAVE_ISSUE)),
        (OVERLAP_ISSUE, has(OVERLAP_ISSUE)),
        (STAFF_ISSUE, issues.len() == 1 && has(STAFF_ISSUE)),
    ];
    match parts.map(|(_, present)| present) {
        [true, true, true, true, false] => {
            "The staff engagement changed; reassign this shift. Shift falls outside the staff engagement dates. Approved leave overlaps this shift. Another assigned shift overlaps this time."
        }
        [true, true, true, false, false] => {
            "The staff engagement changed; reassign this shift. Shift falls outside the staff engagement dates. Approved leave overlaps this shift."
        }
        [true, true, false, true, false] => {
            "The staff engagement changed; reassign this shift. Shift falls outside the staff engagement dates. Another assigned shift overlaps this time."
        }
        [true, false, true, true, false] => {
            "The staff engagement changed; reassign this shift. Approved leave overlaps this shift. Another assigned shift overlaps this time."
        }
        [false, true, true, true, false] => {
            "Shift falls outside the staff engagement dates. Approved leave overlaps this shift. Another assigned shift overlaps this time."
        }
        [true, true, false, false, false] => {
            "The staff engagement changed; reassign this shift. Shift falls outside the staff engagement dates."
        }
        [true, false, true, false, false] => {
            "The staff engagement changed; reassign this shift. Approved leave overlaps this shift."
        }
        [true, false, false, true, false] => {
            "The staff engagement changed; reassign this shift. Another assigned shift overlaps this time."
        }
        [false, true, true, false, false] => {
            "Shift falls outside the staff engagement dates. Approved leave overlaps this shift."
        }
        [false, true, false, true, false] => {
            "Shift falls outside the staff engagement dates. Another assigned shift overlaps this time."
        }
        [false, false, true, true, false] => {
            "Approved leave overlaps this shift. Another assigned shift overlaps this time."
        }
        [true, false, false, false, false] => ENGAGEMENT_ISSUE,
        [false, true, false, false, false] => DATES_ISSUE,
        [false, false, true, false, false] => LEAVE_ISSUE,
        [false, false, false, true, false] => OVERLAP_ISSUE,
        _ => STAFF_ISSUE,
    }
}

fn field_str<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input.get(key).and_then(Value::as_str)
}

fn req_str(input: &Value, key: &str) -> Result<String, BusinessError> {
    field_str(input, key)
        .map(str::to_owned)
        .ok_or_else(|| invalid("VALIDATION_FAILED", "Invalid roster command."))
}

fn trimmed(input: &Value, key: &str) -> Result<String, BusinessError> {
    Ok(req_str(input, key)?.trim().to_owned())
}

/// Zod `reason` default `""`, trimmed; only read for actions whose
/// schema carries `reason` (history reason mirrors TS `"reason" in
/// input` on the parsed shape).
fn reason_of(input: &Value, has_reason: bool) -> String {
    if !has_reason {
        return String::new();
    }
    field_str(input, "reason")
        .map(|value| value.trim().to_owned())
        .unwrap_or_default()
}

fn version_of(input: &Value, key: &str) -> Option<i64> {
    input.get(key).and_then(int_value)
}

fn opt_id(input: &Value, key: &str) -> Option<String> {
    field_str(input, key).map(str::to_owned)
}

/// Retained `recordId = input.id || roster-{key}` over the parsed
/// shape: only actions with an `id` field can carry one.
fn record_id(input: &Value, action: &str, key: &str) -> String {
    let has_id = matches!(
        action,
        "template.save" | "week.publish" | "shift.save" | "shift.cancel" | "request.decide"
    );
    if has_id && let Some(id) = field_str(input, "id").filter(|id| !id.is_empty()) {
        return id.to_owned();
    }
    format!("roster-{key}")
}

/// `JSON.stringify(parsedInput)` evidence: schema fields in schema
/// order, zod defaults applied, unknown keys stripped, trimmed
/// strings. Each value is serialized with serde_json so escaping
/// matches JSON.stringify for the validated shapes.
fn evidence(input: &Value, action: &str) -> String {
    let mut fields: Vec<String> = Vec::new();
    macro_rules! push {
        ($name:expr, $value:expr) => {
            fields.push(format!(
                "\"{}\":{}",
                $name,
                serde_json::to_string(&$value).unwrap_or_default()
            ))
        };
    }
    macro_rules! push_opt_str {
        ($name:expr, $value:expr) => {
            if let Some(value) = $value {
                push!($name, json!(value));
            }
        };
    }
    push!("action", json!(action));
    match action {
        "template.save" => {
            push_opt_str!("departmentId", opt_id(input, "departmentId"));
            push_opt_str!("id", opt_id(input, "id"));
            if let Some(version) = version_of(input, "expectedVersion") {
                push!("expectedVersion", json!(version));
            }
            if let Ok(name) = trimmed(input, "name") {
                push!("name", json!(name));
            }
            push_opt_str!("startTime", opt_id(input, "startTime"));
            push_opt_str!("endTime", opt_id(input, "endTime"));
            if let Some(capacity) = version_of(input, "capacity") {
                push!("capacity", json!(capacity));
            }
            let active = input.get("active").and_then(Value::as_bool).unwrap_or(true);
            push!("active", json!(active));
        }
        "week.create" => {
            push_opt_str!("departmentId", opt_id(input, "departmentId"));
            push_opt_str!("weekStart", opt_id(input, "weekStart"));
            let timezone = field_str(input, "timezone").unwrap_or("Asia/Bangkok");
            push!("timezone", json!(timezone));
            push_opt_str!("copyWeekId", opt_id(input, "copyWeekId"));
        }
        "week.publish" => {
            push_opt_str!("id", opt_id(input, "id"));
            if let Some(version) = version_of(input, "expectedVersion") {
                push!("expectedVersion", json!(version));
            }
        }
        "shift.save" => {
            push_opt_str!("weekId", opt_id(input, "weekId"));
            if let Some(version) = version_of(input, "expectedVersion") {
                push!("expectedVersion", json!(version));
            }
            push_opt_str!("id", opt_id(input, "id"));
            push_opt_str!("templateId", opt_id(input, "templateId"));
            push_opt_str!("date", opt_id(input, "date"));
            if let Ok(name) = trimmed(input, "name") {
                push!("name", json!(name));
            }
            push_opt_str!("startTime", opt_id(input, "startTime"));
            push_opt_str!("endTime", opt_id(input, "endTime"));
            if let Some(capacity) = version_of(input, "capacity") {
                push!("capacity", json!(capacity));
            }
            if let Some(ids) = input.get("personIds") {
                push!("personIds", ids.clone());
            }
            push!("reason", json!(reason_of(input, true)));
        }
        "shift.cancel" => {
            push_opt_str!("id", opt_id(input, "id"));
            if let Some(version) = version_of(input, "expectedVersion") {
                push!("expectedVersion", json!(version));
            }
            push!("reason", json!(reason_of(input, true)));
        }
        "request.create" => {
            push_opt_str!("kind", opt_id(input, "kind"));
            push_opt_str!("sourceAssignmentId", opt_id(input, "sourceAssignmentId"));
            push_opt_str!("targetShiftId", opt_id(input, "targetShiftId"));
            push_opt_str!("targetAssignmentId", opt_id(input, "targetAssignmentId"));
            push!("reason", json!(reason_of(input, true)));
        }
        "request.decide" => {
            push_opt_str!("id", opt_id(input, "id"));
            if let Some(version) = version_of(input, "expectedVersion") {
                push!("expectedVersion", json!(version));
            }
            push_opt_str!("decision", opt_id(input, "decision"));
            push!("reason", json!(reason_of(input, true)));
        }
        _ => {}
    }
    format!("{{{}}}", fields.join(","))
}

struct RequestCheck {
    target: Value,
    source: Option<Value>,
    source_assignment: Option<Value>,
    target_assignment: Option<Value>,
    requester: Value,
    coworker: Option<Value>,
}

fn permission_required() -> BusinessError {
    forbidden(
        "PERMISSION_REQUIRED",
        "Your selected role cannot perform this roster action.",
    )
}

/// TS `self(actor)`: exactly one active-staff row, else `None`
/// (`STAFF_LINK_REQUIRED` maps to null). No header fallback here.
async fn self_staff(
    connection: &mut PgConnection,
    actor: &RosterActor,
) -> Result<Option<Value>, BusinessError> {
    let now = now_ms();
    let rows = rows_json(
        sqlx::query(SQL_ROSTER_ACTIVE_STAFF)
            .bind(&actor.company_id)
            .bind(now)
            .bind(now)
            .bind(&actor.user_id)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?,
    )?;
    Ok((rows.len() == 1).then(|| rows.into_iter().next()).flatten())
}

/// TS `departments(actor, staff, manager)`.
async fn departments_list(
    connection: &mut PgConnection,
    actor: &RosterActor,
    staff: Option<&Value>,
    manager: bool,
) -> Result<Vec<Value>, BusinessError> {
    let staff_department = staff.and_then(|row| text(row, "department_id"));
    rows_json(
        sqlx::query(SQL_ROSTER_DEPARTMENTS)
            .bind(actor.department_id.as_deref())
            .bind(&actor.company_id)
            .bind(&actor.company_id)
            .bind(&actor.company_id)
            .bind(actor.branch_id.as_deref())
            .bind(actor.branch_id.as_deref())
            .bind(actor.department_id.as_deref())
            .bind(manager)
            .bind(staff_department)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?,
    )
}

/// TS `department(actor, id, staff, manager)`: scoped row or
/// `ROSTER_SCOPE` 403.
async fn department_req(
    connection: &mut PgConnection,
    actor: &RosterActor,
    staff: Option<&Value>,
    manager: bool,
    department_id: &str,
) -> Result<Value, BusinessError> {
    let rows = departments_list(connection, actor, staff, manager).await?;
    rows.into_iter()
        .find(|row| text(row, "id") == Some(department_id))
        .ok_or_else(scope_error)
}

/// TS `need(permission)`: snapshot permission and the identity
/// role-allow probe row; a missing role fails closed.
async fn need_perm(
    connection: &mut PgConnection,
    actor: &RosterActor,
    permission: &str,
) -> Result<(), BusinessError> {
    if !actor.has(permission) {
        return Err(permission_required());
    }
    let Some(role) = actor.role.as_deref() else {
        return Err(permission_required());
    };
    let found: Option<i32> = sqlx::query_scalar(SQL_ROSTER_ROLE_ALLOWS)
        .bind(role)
        .bind(&actor.company_id)
        .bind(permission)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    if found.is_none() {
        return Err(permission_required());
    }
    Ok(())
}

/// TS `week(actor, id)` (binds company, id per SQL text).
async fn week_row(
    connection: &mut PgConnection,
    actor: &RosterActor,
    id: &str,
) -> Result<Value, BusinessError> {
    let rows = rows_json(
        sqlx::query(SQL_ROSTER_WEEK_BY_ID)
            .bind(&actor.company_id)
            .bind(id)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?,
    )?;
    rows.into_iter().next().ok_or_else(roster_week_not_found)
}

/// TS `shift(actor, id)` (binds shift id, company).
async fn shift_row(
    connection: &mut PgConnection,
    actor: &RosterActor,
    id: &str,
) -> Result<Value, BusinessError> {
    let rows = rows_json(
        sqlx::query(SQL_ROSTER_SHIFT)
            .bind(id)
            .bind(&actor.company_id)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?,
    )?;
    rows.into_iter().next().ok_or_else(shift_not_found)
}

/// TS `readRequest(actor, id)` (binds company, id per SQL text).
async fn request_row(
    connection: &mut PgConnection,
    actor: &RosterActor,
    id: &str,
) -> Result<Value, BusinessError> {
    let rows = rows_json(
        sqlx::query(SQL_ROSTER_REQUEST_BY_ID)
            .bind(&actor.company_id)
            .bind(id)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?,
    )?;
    rows.into_iter().next().ok_or_else(roster_request_not_found)
}

/// TS `times(date, start, end, timezone)`.
async fn times(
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
        add_days(date, 1).ok_or_else(unavailable)?
    } else {
        date.to_owned()
    };
    let local_start = format!("{date} {start}");
    let local_end = format!("{finish} {end}");
    let row = sqlx::query(SQL_ROSTER_TIMES)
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
    Ok((
        row.try_get("starts_at").map_err(|_| unavailable())?,
        row.try_get("ends_at").map_err(|_| unavailable())?,
    ))
}

/// TS `eligible(week, personId, date)`.
async fn eligible(
    connection: &mut PgConnection,
    week: &Value,
    person_id: &str,
    date: &str,
) -> Result<Value, BusinessError> {
    let company = need_text(week, "company_id")?;
    let department = need_text(week, "department_id")?;
    let rows = staff_people(connection, &company, &department, date, date).await?;
    staff_eligible(&rows, person_id, text(week, "branch_id"))
        .cloned()
        .ok_or_else(|| conflict("ROSTER_STAFF", STAFF_ISSUE))
}

/// TS `validateAssignment(...)`: `ROSTER_CONFLICT` over the retained
/// `assignmentIssues`, then the eligible row re-read.
async fn validate_assignment(
    connection: &mut PgConnection,
    week: &Value,
    shift: &Value,
    person_id: &str,
    exclude: &[String],
    engagement_id: Option<&str>,
) -> Result<Value, BusinessError> {
    let issues =
        assignment_issues(connection, week, shift, person_id, exclude, engagement_id).await?;
    if !issues.is_empty() {
        return Err(conflict("ROSTER_CONFLICT", conflict_message(&issues)));
    }
    let date = need_text(shift, "local_date")?;
    eligible(connection, week, person_id, &date).await
}

/// TS `capacity(shift, exclude)`.
async fn capacity(
    connection: &mut PgConnection,
    shift: &Value,
    exclude: &[String],
) -> Result<(), BusinessError> {
    let shift_id = need_text(shift, "id")?;
    let rows = rows_json(
        sqlx::query(SQL_ROSTER_CAPACITY)
            .bind(&shift_id)
            .bind(id_list(exclude))
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?,
    )?;
    let count = rows.first().and_then(|row| millis(row, "n")).unwrap_or(0);
    if count >= need_millis(shift, "capacity")? {
        return Err(conflict(
            "ROSTER_FULL",
            "This shift has no open slots remaining.",
        ));
    }
    Ok(())
}

/// TS `assign(shift, staffPerson)`.
async fn assign(
    connection: &mut PgConnection,
    shift_id: &str,
    staff: &Value,
) -> Result<(), BusinessError> {
    sqlx::query(SQL_ROSTER_ASSIGN_INSERT)
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(shift_id)
        .bind(need_text(staff, "person_id")?)
        .bind(need_text(staff, "engagement_id")?)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(())
}

/// TS `history(...)` over `people_roster_stmt_2`.
#[allow(clippy::too_many_arguments)]
async fn write_history(
    connection: &mut PgConnection,
    actor: &RosterActor,
    department_id: &str,
    record_id: &str,
    action: &str,
    reason: &str,
    evidence_json: &str,
    week_id: Option<&str>,
    request_id: Option<&str>,
) -> Result<(), BusinessError> {
    sqlx::query(SQL_ROSTER_HISTORY_INSERT)
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(&actor.company_id)
        .bind(department_id)
        .bind(week_id)
        .bind(request_id)
        .bind(record_id)
        .bind(action)
        .bind(&actor.user_id)
        .bind(reason)
        .bind(evidence_json)
        .bind(now_ms())
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(())
}

/// One explicit notification insert (collaboration planner
/// validity gate, then the INSERT).
#[allow(clippy::too_many_arguments)]
async fn notice_insert(
    connection: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    record_type: &str,
    record_id: &str,
    version: i64,
    message: &str,
) -> Result<(), BusinessError> {
    let now = now_ms();
    if company_id.is_empty()
        || user_id.is_empty()
        || record_type.is_empty()
        || record_id.is_empty()
        || message.is_empty()
        || version <= 0
        || now <= 0
    {
        return Err(unavailable());
    }
    sqlx::query(SQL_ROSTER_NOTICE_INSERT)
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(company_id)
        .bind(user_id)
        .bind(record_type)
        .bind(record_id)
        .bind(version)
        .bind(message)
        .bind(now)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(())
}

/// TS `notice(...)`: dedupe recipients, resolve person to user,
/// skip persons with no user.
async fn write_notice(
    connection: &mut PgConnection,
    actor: &RosterActor,
    record_type: &str,
    record_id: &str,
    version: i64,
    message: &str,
    person_ids: &[String],
) -> Result<(), BusinessError> {
    let mut seen: Vec<&str> = Vec::new();
    for person_id in person_ids {
        if seen.contains(&person_id.as_str()) {
            continue;
        }
        seen.push(person_id.as_str());
        let user_id: Option<String> = sqlx::query_scalar(SQL_ROSTER_NOTICE_USER)
            .bind(person_id)
            .bind(&actor.company_id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        if let Some(user_id) = user_id {
            notice_insert(
                connection,
                &actor.company_id,
                &user_id,
                record_type,
                record_id,
                version,
                message,
            )
            .await?;
        }
    }
    Ok(())
}

/// TS `notifyManagers(actor, request-ish, shiftWithWeek)`:
/// approver-scope users except the request participants.
#[allow(clippy::too_many_arguments)]
async fn notify_managers(
    connection: &mut PgConnection,
    actor: &RosterActor,
    request_id: &str,
    request_version: i64,
    requester: Option<&str>,
    coworker: Option<&str>,
    shift_week: &Value,
) -> Result<(), BusinessError> {
    let department = need_text(shift_week, "department_id")?;
    let mut excluded: Vec<String> = Vec::new();
    if let Some(person) = requester {
        excluded.push(person.to_owned());
    }
    if let Some(person) = coworker {
        excluded.push(person.to_owned());
    }
    let now = now_ms();
    let rows = rows_json(
        sqlx::query(SQL_ROSTER_NOTIFY_MANAGERS)
            .bind(&department)
            .bind(&actor.company_id)
            .bind(&actor.company_id)
            .bind(&actor.company_id)
            .bind(now)
            .bind(now)
            .bind(text(shift_week, "branch_id"))
            .bind(id_list(&excluded))
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?,
    )?;
    for row in &rows {
        notice_insert(
            connection,
            &actor.company_id,
            &need_text(row, "user_id")?,
            "roster_request",
            request_id,
            request_version,
            "A roster change needs your review.",
        )
        .await?;
    }
    Ok(())
}

/// TS `invalidate(actor, shiftIds, assignmentIds, except)`.
async fn invalidate(
    connection: &mut PgConnection,
    actor: &RosterActor,
    shift_ids: &[String],
    assignment_ids: &[String],
    except: &str,
) -> Result<(), BusinessError> {
    let rows = rows_json(
        sqlx::query(SQL_ROSTER_INVALIDATE)
            .bind(now_ms())
            .bind(&actor.company_id)
            .bind(except)
            .bind(id_list(shift_ids))
            .bind(id_list(assignment_ids))
            .bind(id_list(assignment_ids))
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?,
    )?;
    for request in &rows {
        let request_id = need_text(request, "id")?;
        let department = need_text(request, "department_id")?;
        let note = text(request, "decision_note")
            .unwrap_or_default()
            .to_owned();
        write_history(
            connection,
            actor,
            &department,
            &request_id,
            "request.invalidated",
            &note,
            "{}",
            None,
            Some(&request_id),
        )
        .await?;
        let mut people = vec![need_text(request, "requester_person_id")?];
        if let Some(coworker) = text(request, "coworker_person_id") {
            people.push(coworker.to_owned());
        }
        write_notice(
            connection,
            actor,
            "roster_request",
            &request_id,
            need_millis(request, "version")?,
            "Your roster request needs to be submitted again because its shift changed.",
            &people,
        )
        .await?;
    }
    Ok(())
}

/// TS `rosterGaps(company, department, weekStart)`.
async fn gaps(
    connection: &mut PgConnection,
    company: &str,
    department: &str,
    week_start: &str,
) -> Result<Vec<Value>, BusinessError> {
    rows_json(
        sqlx::query(SQL_ROSTER_GAPS)
            .bind(week_start)
            .bind(company)
            .bind(department)
            .bind(week_start)
            .bind(week_start)
            .bind(week_start)
            .bind(week_start)
            .bind(week_start)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?,
    )
}

/// TS `requireCoverage(week)`. The retained message names every
/// gap; `BusinessError` messages are `&'static str`, so the bounded
/// joined list is leaked once per rejection (billing precedent).
async fn require_coverage(
    connection: &mut PgConnection,
    week: &Value,
) -> Result<(), BusinessError> {
    let company = need_text(week, "company_id")?;
    let department = need_text(week, "department_id")?;
    let week_start = need_text(week, "week_start")?;
    let rows = gaps(connection, &company, &department, &week_start).await?;
    if !rows.is_empty() {
        let names: Vec<String> = rows
            .iter()
            .map(|row| text(row, "legal_name").unwrap_or_default().to_owned())
            .collect();
        let message: &'static str = Box::leak(
            format!("Assign at least one shift to: {}.", names.join(", ")).into_boxed_str(),
        );
        return Err(conflict("ROSTER_COVERAGE", message));
    }
    Ok(())
}

fn assignment_value(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let text_col = |key: &str| -> Result<Option<String>, BusinessError> {
        row.try_get::<Option<String>, _>(key)
            .map_err(|_| unavailable())
    };
    let state: String = row.try_get("state").map_err(|_| unavailable())?;
    Ok(json!({
        "id": text_col("id")?,
        "shift_id": text_col("shift_id")?,
        "person_id": text_col("person_id")?,
        "engagement_id": text_col("engagement_id")?,
        "state": state,
        "version": row.try_get::<i64, _>("version").unwrap_or(0),
    }))
}

/// Assignment rows from a locked or unlocked shift read.
async fn assignment_rows(rows: Vec<sqlx::postgres::PgRow>) -> Result<Vec<Value>, BusinessError> {
    rows.iter().map(assignment_value).collect()
}

/// TS `rosterAssignmentById` (unlocked point read).
async fn assignment_by_id(
    connection: &mut PgConnection,
    id: &str,
) -> Result<Option<Value>, BusinessError> {
    let rows = rows_json(
        sqlx::query(SQL_ROSTER_ASSIGNMENT_BY_ID)
            .bind(id)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?,
    )?;
    Ok(rows.into_iter().next())
}

/// TS `rosterAssignmentsByShift` (unlocked).
async fn assignments_by_shift(
    connection: &mut PgConnection,
    shift_id: &str,
) -> Result<Vec<Value>, BusinessError> {
    rows_json(
        sqlx::query(SQL_ROSTER_ASSIGNMENT_BY_SHIFT)
            .bind(shift_id)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?,
    )
}

/// TS lock reads of assigned rows (`pp_lock_roster_assignments`).
async fn assignments_locked(
    connection: &mut PgConnection,
    shift_id: &str,
) -> Result<Vec<Value>, BusinessError> {
    let rows = sqlx::query(SQL_ROSTER_LOCK_ASSIGNMENTS)
        .bind(shift_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    assignment_rows(rows).await
}

/// TS `requestParticipants(actor, request)`.
async fn request_participants(
    connection: &mut PgConnection,
    actor: &RosterActor,
    request: &Value,
) -> Result<(bool, bool), BusinessError> {
    let own = is_participant(
        connection,
        &actor.company_id,
        &actor.user_id,
        request.get("requester_person_id"),
    )
    .await?;
    let coworker = is_participant(
        connection,
        &actor.company_id,
        &actor.user_id,
        request.get("coworker_person_id"),
    )
    .await?;
    Ok((own, coworker))
}

/// TS `requestCheck(actor, request)`.
async fn request_check(
    connection: &mut PgConnection,
    actor: &RosterActor,
    request: &Value,
) -> Result<RequestCheck, BusinessError> {
    let target_id = need_text(request, "target_shift_id")?;
    let target = shift_row(connection, actor, &target_id).await?;
    if text(&target, "state") != Some("active") || text(&target, "week_state") != Some("published")
    {
        return Err(conflict(
            "ROSTER_CHANGED",
            "The destination is no longer a published shift.",
        ));
    }
    future(need_millis(&target, "starts_at")?, now_ms())?;
    let requester_id = text(request, "requester_person_id").map(str::to_owned);
    let coworker_id = text(request, "coworker_person_id").map(str::to_owned);
    let mut source: Option<Value> = None;
    let mut source_assignment: Option<Value> = None;
    let mut target_assignment: Option<Value> = None;
    if let Some(source_id) = text(request, "source_assignment_id").map(str::to_owned) {
        let found = assignment_by_id(connection, &source_id).await?;
        let valid = found.as_ref().is_some_and(|row| {
            text(row, "state") == Some("assigned")
                && text(row, "person_id") == requester_id.as_deref()
                && millis(row, "version") == opt_millis(request, "source_version")
        });
        if !valid {
            return Err(conflict(
                "ROSTER_CHANGED",
                "The original assignment changed.",
            ));
        }
        let found = found.expect("validated above");
        let source_shift_id = need_text(&found, "shift_id")?;
        let source_row = shift_row(connection, actor, &source_shift_id).await?;
        if text(&source_row, "department_id") != text(&target, "department_id")
            || text(&source_row, "branch_id") != text(&target, "branch_id")
            || text(&source_row, "state") != Some("active")
            || text(&source_row, "week_state") != Some("published")
            || text(&source_row, "id") == text(&target, "id")
        {
            return Err(forbidden(
                "ROSTER_SCOPE",
                "Choose a different published shift in the same department.",
            ));
        }
        future(need_millis(&source_row, "starts_at")?, now_ms())?;
        source_assignment = Some(found);
        source = Some(source_row);
    }
    if text(request, "kind") == Some("swap") {
        let target_assignment_id = text(request, "target_assignment_id").map(str::to_owned);
        let found = match &target_assignment_id {
            Some(id) => assignment_by_id(connection, id).await?,
            None => None,
        };
        let valid = found.as_ref().is_some_and(|row| {
            text(row, "state") == Some("assigned")
                && text(row, "shift_id") == text(&target, "id")
                && text(row, "person_id") == coworker_id.as_deref()
                && millis(row, "version") == opt_millis(request, "target_version")
                && coworker_id != requester_id
        });
        if !valid {
            return Err(conflict(
                "ROSTER_CHANGED",
                "The coworker's assignment changed.",
            ));
        }
        target_assignment = found;
    }
    let mut exclude: Vec<String> = Vec::new();
    if let Some(row) = &source_assignment {
        exclude.push(need_text(row, "id")?);
    }
    if let Some(row) = &target_assignment {
        exclude.push(need_text(row, "id")?);
    }
    let requester_person = requester_id.clone().ok_or_else(unavailable)?;
    let requester = validate_assignment(
        connection,
        &target,
        &target,
        &requester_person,
        &exclude,
        source_assignment
            .as_ref()
            .and_then(|row| text(row, "engagement_id")),
    )
    .await?;
    capacity(connection, &target, &exclude).await?;
    let mut coworker: Option<Value> = None;
    if let (Some(coworker_person), Some(source_row)) = (&coworker_id, &source) {
        coworker = Some(
            validate_assignment(
                connection,
                source_row,
                source_row,
                coworker_person,
                &exclude,
                target_assignment
                    .as_ref()
                    .and_then(|row| text(row, "engagement_id")),
            )
            .await?,
        );
        capacity(connection, source_row, &exclude).await?;
    }
    Ok(RequestCheck {
        target,
        source,
        source_assignment,
        target_assignment,
        requester,
        coworker,
    })
}

type BranchResult = (Value, String, Option<String>, Option<String>);

async fn template_save(
    connection: &mut PgConnection,
    actor: &RosterActor,
    input: &Value,
    staff: Option<&Value>,
    record_id: &str,
) -> Result<BranchResult, BusinessError> {
    let department_id = req_str(input, "departmentId")?;
    department_req(connection, actor, staff, true, &department_id).await?;
    let start = req_str(input, "startTime")?;
    let end = req_str(input, "endTime")?;
    if start == end {
        return Err(unprocessable(
            "ROSTER_TIME",
            "Start and end times must differ.",
        ));
    }
    let old = match opt_id(input, "id") {
        Some(id) => {
            let rows = rows_json(
                sqlx::query(SQL_ROSTER_TEMPLATE_BY_ID)
                    .bind(&id)
                    .bind(&actor.company_id)
                    .bind(&department_id)
                    .fetch_all(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?,
            )?;
            rows.into_iter().next()
        }
        None => None,
    };
    if opt_id(input, "id").is_some() && old.is_none() {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "NOT_FOUND",
            "Template not found.",
        ));
    }
    if let Some(old_row) = &old {
        expected(
            need_millis(old_row, "version")?,
            version_of(input, "expectedVersion"),
        )?;
    }
    let version = old
        .as_ref()
        .and_then(|row| millis(row, "version"))
        .unwrap_or(0)
        + 1;
    let active = input.get("active").and_then(Value::as_bool).unwrap_or(true);
    sqlx::query(SQL_ROSTER_TEMPLATE_UPSERT)
        .bind(record_id)
        .bind(&actor.company_id)
        .bind(&department_id)
        .bind(trimmed(input, "name")?)
        .bind(&start)
        .bind(&end)
        .bind(version_of(input, "capacity").ok_or_else(unavailable)?)
        .bind(active)
        .bind(version)
        .bind(&actor.user_id)
        .bind(now_ms())
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok((
        json!({"id": record_id, "version": version}),
        department_id,
        None,
        None,
    ))
}

async fn week_create(
    connection: &mut PgConnection,
    actor: &RosterActor,
    input: &Value,
    staff: Option<&Value>,
    record_id: &str,
) -> Result<BranchResult, BusinessError> {
    let department_id_input = req_str(input, "departmentId")?;
    let department = department_req(connection, actor, staff, true, &department_id_input).await?;
    let department_id = need_text(&department, "id")?;
    let week_start = req_str(input, "weekStart")?;
    if !valid_monday(&week_start) {
        return Err(unprocessable(
            "ROSTER_WEEK",
            "Choose the Monday beginning the roster week.",
        ));
    }
    let timezone = field_str(input, "timezone")
        .unwrap_or("Asia/Bangkok")
        .to_owned();
    let known: Option<i32> = sqlx::query_scalar(SQL_ROSTER_TIMEZONE)
        .bind(&timezone)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    if known.is_none() {
        return Err(unprocessable(
            "ROSTER_TIMEZONE",
            "Choose a valid IANA timezone.",
        ));
    }
    let exists: Option<i32> = sqlx::query_scalar(SQL_ROSTER_WEEK_EXISTS)
        .bind(&actor.company_id)
        .bind(&department_id)
        .bind(&week_start)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    if exists.is_some() {
        return Err(conflict(
            "ROSTER_EXISTS",
            "This department already has a roster for that week.",
        ));
    }
    let branch_id = text(&department, "branch_id").map(str::to_owned);
    let now = now_ms();
    sqlx::query(SQL_ROSTER_WEEK_INSERT)
        .bind(record_id)
        .bind(&actor.company_id)
        .bind(branch_id.as_deref())
        .bind(&department_id)
        .bind(&week_start)
        .bind(&timezone)
        .bind(&actor.user_id)
        .bind(now)
        .bind(now)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let week = json!({
        "id": record_id,
        "company_id": actor.company_id,
        "branch_id": branch_id,
        "department_id": department_id,
        "week_start": week_start,
        "timezone": timezone,
        "state": "draft",
        "version": 1,
    });
    if let Some(copy_id) = opt_id(input, "copyWeekId") {
        let source = week_row(connection, actor, &copy_id).await?;
        if text(&source, "department_id") != Some(department_id.as_str()) {
            return Err(forbidden(
                "ROSTER_SCOPE",
                "Copy a week from the same department.",
            ));
        }
        let source_start = need_text(&source, "week_start")?;
        let offset = date_diff_days(&source_start, &week_start).ok_or_else(unavailable)?;
        let source_shifts = rows_json(
            sqlx::query(SQL_ROSTER_SHIFTS_ACTIVE_ORDER)
                .bind(&copy_id)
                .fetch_all(&mut *connection)
                .await
                .map_err(|_| unavailable())?,
        )?;
        for shift in &source_shifts {
            let local_date = need_text(shift, "local_date")?;
            let date = add_days(&local_date, offset).ok_or_else(unavailable)?;
            let start_time = need_text(shift, "start_time")?;
            let end_time = need_text(shift, "end_time")?;
            let (starts_at, ends_at) =
                times(connection, &date, &start_time, &end_time, &timezone).await?;
            let copy_id_new = uuid::Uuid::new_v4().to_string();
            let copy_shift = json!({
                "id": copy_id_new,
                "week_id": record_id,
                "template_id": shift.get("template_id").cloned().unwrap_or(Value::Null),
                "name": text(shift, "name"),
                "local_date": date,
                "start_time": start_time,
                "end_time": end_time,
                "starts_at": starts_at,
                "ends_at": ends_at,
                "capacity": millis(shift, "capacity"),
                "state": "active",
                "version": 1,
            });
            future(starts_at, now_ms())?;
            sqlx::query(SQL_ROSTER_SHIFT_INSERT)
                .bind(&copy_id_new)
                .bind(record_id)
                .bind(text(shift, "template_id"))
                .bind(need_text(shift, "name")?)
                .bind(&date)
                .bind(&start_time)
                .bind(&end_time)
                .bind(starts_at)
                .bind(ends_at)
                .bind(need_millis(shift, "capacity")?)
                .execute(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            let source_id = need_text(shift, "id")?;
            for assignment in assignments_by_shift(connection, &source_id).await? {
                let person = need_text(&assignment, "person_id")?;
                let staff_row =
                    validate_assignment(connection, &week, &copy_shift, &person, &[], None).await?;
                assign(connection, &copy_id_new, &staff_row).await?;
            }
        }
    }
    Ok((
        json!({"id": record_id, "version": 1, "state": "draft"}),
        department_id,
        Some(record_id.to_owned()),
        None,
    ))
}

async fn week_publish(
    connection: &mut PgConnection,
    actor: &RosterActor,
    input: &Value,
    staff: Option<&Value>,
) -> Result<BranchResult, BusinessError> {
    let id = req_str(input, "id")?;
    let week = week_row(connection, actor, &id).await?;
    let department_id = need_text(&week, "department_id")?;
    department_req(connection, actor, staff, true, &department_id).await?;
    expected(
        need_millis(&week, "version")?,
        version_of(input, "expectedVersion"),
    )?;
    if text(&week, "state") != Some("draft") {
        return Err(conflict(
            "ROSTER_CHANGED",
            "This roster is already published.",
        ));
    }
    let shifts = rows_json(
        sqlx::query(SQL_ROSTER_SHIFTS_ACTIVE)
            .bind(&id)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?,
    )?;
    if shifts.is_empty() {
        return Err(conflict(
            "ROSTER_EMPTY",
            "Add at least one shift before publishing.",
        ));
    }
    let mut assigned: Vec<String> = Vec::new();
    for shift in &shifts {
        future(need_millis(shift, "starts_at")?, now_ms())?;
        let shift_id = need_text(shift, "id")?;
        let rows = assignments_by_shift(connection, &shift_id).await?;
        if rows.len() as i64 > need_millis(shift, "capacity")? {
            return Err(conflict(
                "ROSTER_FULL",
                "A shift exceeds its required headcount.",
            ));
        }
        for assignment in &rows {
            let person = need_text(assignment, "person_id")?;
            let assignment_id = need_text(assignment, "id")?;
            validate_assignment(
                connection,
                &week,
                shift,
                &person,
                &[assignment_id],
                text(assignment, "engagement_id"),
            )
            .await?;
            assigned.push(person);
        }
    }
    require_coverage(connection, &week).await?;
    let version = need_millis(&week, "version")? + 1;
    sqlx::query(SQL_ROSTER_WEEK_PUBLISH)
        .bind(&actor.user_id)
        .bind(now_ms())
        .bind(&id)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let week_start = need_text(&week, "week_start")?;
    let week_end = add_days(&week_start, 6).ok_or_else(unavailable)?;
    let people = staff_people(
        connection,
        &actor.company_id,
        &department_id,
        &week_start,
        &week_end,
    )
    .await?;
    let mut recipients = assigned;
    recipients.extend(
        people
            .iter()
            .filter(|row| row.get("roster_required").and_then(Value::as_i64) == Some(1))
            .filter_map(|row| text(row, "person_id").map(str::to_owned)),
    );
    write_notice(
        connection,
        actor,
        "roster_week",
        &id,
        version,
        &format!("The roster for {week_start} is published."),
        &recipients,
    )
    .await?;
    Ok((
        json!({"id": id, "version": version, "state": "published"}),
        department_id,
        Some(id),
        None,
    ))
}

async fn shift_save(
    connection: &mut PgConnection,
    actor: &RosterActor,
    input: &Value,
    staff: Option<&Value>,
    record_id: &str,
) -> Result<BranchResult, BusinessError> {
    let week_id_input = req_str(input, "weekId")?;
    let week = week_row(connection, actor, &week_id_input).await?;
    let department_id = need_text(&week, "department_id")?;
    department_req(connection, actor, staff, true, &department_id).await?;
    expected(
        need_millis(&week, "version")?,
        version_of(input, "expectedVersion"),
    )?;
    let reason = reason_of(input, true);
    published_reason(text(&week, "state").unwrap_or_default(), &reason)?;
    let week_start = need_text(&week, "week_start")?;
    let date = req_str(input, "date")?;
    let week_end = add_days(&week_start, 6).ok_or_else(unavailable)?;
    if date < week_start || date > week_end {
        return Err(unprocessable(
            "ROSTER_DATE",
            "The shift must start within this roster week.",
        ));
    }
    let capacity_value = version_of(input, "capacity").ok_or_else(unavailable)?;
    let person_ids: Vec<String> = input
        .get("personIds")
        .and_then(Value::as_array)
        .map(|ids| {
            ids.iter()
                .filter_map(|value| value.as_str().map(str::to_owned))
                .collect()
        })
        .ok_or_else(unavailable)?;
    let mut seen: Vec<&str> = Vec::new();
    let duplicate = person_ids.iter().any(|person| {
        if seen.contains(&person.as_str()) {
            true
        } else {
            seen.push(person.as_str());
            false
        }
    });
    if duplicate || person_ids.len() as i64 > capacity_value {
        return Err(unprocessable(
            "ROSTER_CAPACITY",
            "Assign each staff member once, within the shift headcount.",
        ));
    }
    if let Some(template_id) = opt_id(input, "templateId") {
        let found: Option<i32> = sqlx::query_scalar(SQL_ROSTER_TEMPLATE_ACTIVE)
            .bind(&template_id)
            .bind(&actor.company_id)
            .bind(&department_id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        if found.is_none() {
            return Err(conflict(
                "ROSTER_TEMPLATE",
                "Choose an active template from this department.",
            ));
        }
    }
    let old = match opt_id(input, "id") {
        Some(id) => Some(shift_row(connection, actor, &id).await?),
        None => None,
    };
    if let Some(old_row) = &old
        && (text(old_row, "week_id") != Some(week_id_input.as_str())
            || text(old_row, "state") != Some("active"))
    {
        return Err(conflict(
            "ROSTER_CHANGED",
            "The shift is unavailable in this week.",
        ));
    }
    if let Some(old_row) = &old {
        future(need_millis(old_row, "starts_at")?, now_ms())?;
    }
    let timezone = need_text(&week, "timezone")?;
    let start_time = req_str(input, "startTime")?;
    let end_time = req_str(input, "endTime")?;
    let (starts_at, ends_at) = times(connection, &date, &start_time, &end_time, &timezone).await?;
    let version = old
        .as_ref()
        .and_then(|row| millis(row, "version"))
        .unwrap_or(0)
        + 1;
    let name = trimmed(input, "name")?;
    let shift = json!({
        "id": record_id,
        "week_id": week_id_input,
        "template_id": opt_id(input, "templateId"),
        "name": name,
        "local_date": date,
        "start_time": start_time,
        "end_time": end_time,
        "starts_at": starts_at,
        "ends_at": ends_at,
        "capacity": capacity_value,
        "state": "active",
        "version": version,
    });
    future(starts_at, now_ms())?;
    let old_assignments = match &old {
        Some(old_row) => {
            let old_id = need_text(old_row, "id")?;
            assignments_locked(connection, &old_id).await?
        }
        None => Vec::new(),
    };
    let old_ids: Vec<String> = old_assignments
        .iter()
        .map(|row| need_text(row, "id"))
        .collect::<Result<_, _>>()?;
    let mut sorted = person_ids.clone();
    sorted.sort();
    let mut people: Vec<Value> = Vec::new();
    for person_id in &sorted {
        sqlx::query(SQL_ROSTER_LOCK_PERSON)
            .bind(person_id)
            .bind(&actor.company_id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        people
            .push(validate_assignment(connection, &week, &shift, person_id, &old_ids, None).await?);
    }
    sqlx::query(SQL_ROSTER_SHIFT_UPSERT)
        .bind(record_id)
        .bind(&week_id_input)
        .bind(opt_id(input, "templateId").as_deref())
        .bind(&name)
        .bind(&date)
        .bind(&start_time)
        .bind(&end_time)
        .bind(starts_at)
        .bind(ends_at)
        .bind(capacity_value)
        .bind(version)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    sqlx::query(SQL_ROSTER_RELEASE_BY_SHIFT)
        .bind(record_id)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    for person in &people {
        assign(connection, record_id, person).await?;
    }
    invalidate(connection, actor, &[record_id.to_owned()], &old_ids, "").await?;
    sqlx::query(SQL_ROSTER_WEEK_BUMP)
        .bind(now_ms())
        .bind(&week_id_input)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    if text(&week, "state") == Some("published") {
        require_coverage(connection, &week).await?;
        let mut recipients = person_ids.clone();
        recipients.extend(
            old_assignments
                .iter()
                .filter_map(|row| text(row, "person_id").map(str::to_owned)),
        );
        write_notice(
            connection,
            actor,
            "roster_week",
            &week_id_input,
            need_millis(&week, "version")? + 1,
            &format!("A published shift changed: {name}, {date}."),
            &recipients,
        )
        .await?;
    }
    Ok((
        json!({"id": record_id, "version": version}),
        department_id,
        Some(week_id_input),
        None,
    ))
}

async fn shift_cancel(
    connection: &mut PgConnection,
    actor: &RosterActor,
    input: &Value,
    staff: Option<&Value>,
) -> Result<BranchResult, BusinessError> {
    let id = req_str(input, "id")?;
    let shift = shift_row(connection, actor, &id).await?;
    let department_id = need_text(&shift, "department_id")?;
    department_req(connection, actor, staff, true, &department_id).await?;
    let week_id = need_text(&shift, "week_id")?;
    expected(
        need_millis(&shift, "version")?,
        version_of(input, "expectedVersion"),
    )?;
    future(need_millis(&shift, "starts_at")?, now_ms())?;
    let reason = reason_of(input, true);
    published_reason(text(&shift, "week_state").unwrap_or_default(), &reason)?;
    if text(&shift, "state") != Some("active") {
        return Err(conflict(
            "ROSTER_CHANGED",
            "The shift was already cancelled.",
        ));
    }
    let assignments = assignments_locked(connection, &id).await?;
    let assignment_ids: Vec<String> = assignments
        .iter()
        .map(|row| need_text(row, "id"))
        .collect::<Result<_, _>>()?;
    sqlx::query(SQL_ROSTER_SHIFT_CANCEL)
        .bind(&id)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    sqlx::query(SQL_ROSTER_RELEASE_BY_SHIFT)
        .bind(&id)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    invalidate(connection, actor, std::slice::from_ref(&id), &assignment_ids, "").await?;
    let bumped = rows_json(
        sqlx::query(SQL_ROSTER_WEEK_BUMP_RETURNING)
            .bind(now_ms())
            .bind(&week_id)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?,
    )?;
    let week = bumped.into_iter().next().ok_or_else(unavailable)?;
    if text(&shift, "week_state") == Some("published") {
        require_coverage(connection, &week).await?;
        let recipients: Vec<String> = assignments
            .iter()
            .filter_map(|row| text(row, "person_id").map(str::to_owned))
            .collect();
        let name = need_text(&shift, "name")?;
        let local_date = need_text(&shift, "local_date")?;
        write_notice(
            connection,
            actor,
            "roster_week",
            &week_id,
            need_millis(&week, "version")?,
            &format!("{name} on {local_date} was cancelled."),
            &recipients,
        )
        .await?;
    }
    Ok((
        json!({"id": id, "version": need_millis(&shift, "version")? + 1, "state": "cancelled"}),
        department_id,
        Some(week_id),
        None,
    ))
}

async fn request_create(
    connection: &mut PgConnection,
    actor: &RosterActor,
    input: &Value,
    staff: Option<&Value>,
    record_id: &str,
) -> Result<BranchResult, BusinessError> {
    let Some(staff_row) = staff else {
        return Err(forbidden(
            "STAFF_LINK_REQUIRED",
            "An active staff profile is required.",
        ));
    };
    if !actor.has("self.roster") {
        return Err(forbidden(
            "STAFF_LINK_REQUIRED",
            "An active staff profile is required.",
        ));
    }
    if millis(staff_row, "roster_required") != Some(1) {
        return Err(forbidden(
            "ROSTER_STAFF",
            "Your Position does not require roster shifts.",
        ));
    }
    let target_shift_id = req_str(input, "targetShiftId")?;
    let target = shift_row(connection, actor, &target_shift_id).await?;
    let department_id = need_text(&target, "department_id")?;
    department_req(connection, actor, staff, false, &department_id).await?;
    let source = match opt_id(input, "sourceAssignmentId") {
        Some(id) => assignment_by_id(connection, &id).await?,
        None => None,
    };
    let dest = match opt_id(input, "targetAssignmentId") {
        Some(id) => assignment_by_id(connection, &id).await?,
        None => None,
    };
    let kind = req_str(input, "kind")?;
    if (kind == "extra" && opt_id(input, "sourceAssignmentId").is_some())
        || (kind != "extra" && source.is_none())
        || (kind == "swap" && dest.is_none())
        || (kind != "swap" && opt_id(input, "targetAssignmentId").is_some())
    {
        return Err(unprocessable(
            "ROSTER_REQUEST",
            "Choose the assignments required for this request.",
        ));
    }
    let requester = need_text(staff_row, "person_id")?;
    let state = if kind == "swap" {
        "pending_coworker"
    } else {
        "pending_manager"
    };
    let request = json!({
        "id": record_id,
        "company_id": actor.company_id,
        "department_id": department_id,
        "kind": kind,
        "requester_person_id": requester,
        "coworker_person_id": dest.as_ref().and_then(|row| text(row, "person_id")),
        "source_assignment_id": source.as_ref().and_then(|row| text(row, "id")),
        "source_version": source.as_ref().and_then(|row| millis(row, "version")),
        "target_shift_id": target_shift_id,
        "target_assignment_id": dest.as_ref().and_then(|row| text(row, "id")),
        "target_version": dest.as_ref().and_then(|row| millis(row, "version")),
        "state": state,
        "reason": reason_of(input, true),
        "decision_note": "",
        "version": 1,
    });
    request_check(connection, actor, &request).await?;
    let duplicate: Option<i32> = sqlx::query_scalar(SQL_ROSTER_REQUEST_PENDING)
        .bind(&actor.company_id)
        .bind(&requester)
        .bind(need_text(&target, "id")?)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    if duplicate.is_some() {
        return Err(conflict(
            "ROSTER_DUPLICATE",
            "You already have a pending request for this shift.",
        ));
    }
    let now = now_ms();
    sqlx::query(SQL_ROSTER_REQUEST_INSERT)
        .bind(record_id)
        .bind(&actor.company_id)
        .bind(&department_id)
        .bind(&kind)
        .bind(&requester)
        .bind(text(&request, "coworker_person_id"))
        .bind(text(&request, "source_assignment_id"))
        .bind(opt_millis(&request, "source_version"))
        .bind(need_text(&request, "target_shift_id")?)
        .bind(text(&request, "target_assignment_id"))
        .bind(opt_millis(&request, "target_version"))
        .bind(state)
        .bind(reason_of(input, true))
        .bind(&actor.user_id)
        .bind(now)
        .bind(now)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    if let Some(coworker) = text(&request, "coworker_person_id").map(str::to_owned) {
        write_notice(
            connection,
            actor,
            "roster_request",
            record_id,
            1,
            "A coworker requested a shift swap with you.",
            &[coworker],
        )
        .await?;
    } else {
        notify_managers(
            connection,
            actor,
            record_id,
            1,
            Some(&requester),
            None,
            &target,
        )
        .await?;
    }
    Ok((
        json!({"id": record_id, "version": 1, "state": state}),
        department_id,
        None,
        Some(record_id.to_owned()),
    ))
}

async fn request_decide(
    connection: &mut PgConnection,
    actor: &RosterActor,
    input: &Value,
    staff: Option<&Value>,
    manager: bool,
) -> Result<BranchResult, BusinessError> {
    let id = req_str(input, "id")?;
    let request = request_row(connection, actor, &id).await?;
    let department_id = need_text(&request, "department_id")?;
    department_req(connection, actor, staff, manager, &department_id).await?;
    expected(
        need_millis(&request, "version")?,
        version_of(input, "expectedVersion"),
    )?;
    let state = text(&request, "state").unwrap_or_default().to_owned();
    if !roster_pending(&state) {
        return Err(conflict(
            "ROSTER_CHANGED",
            "This request is no longer pending.",
        ));
    }
    let (own, coworker) = request_participants(connection, actor, &request).await?;
    let decision = req_str(input, "decision")?;
    let reason = reason_of(input, true);
    let next: &str;
    if decision == "withdraw" {
        if !own {
            return Err(forbidden(
                "ROSTER_PARTICIPANT",
                "Only the requester can withdraw this request.",
            ));
        }
        next = "withdrawn";
    } else if decision == "accept" {
        if !coworker || state != "pending_coworker" {
            return Err(forbidden(
                "ROSTER_PARTICIPANT",
                "Only the selected coworker can accept this swap.",
            ));
        }
        request_check(connection, actor, &request).await?;
        next = "pending_manager";
    } else {
        let peer_reject = decision == "reject" && coworker && state == "pending_coworker";
        if !peer_reject {
            need_perm(connection, actor, "roster.approve").await?;
            if own || coworker {
                return Err(forbidden(
                    "ROSTER_INDEPENDENT_REVIEW",
                    "A manager who is not part of this request must review it.",
                ));
            }
            if state != "pending_manager" {
                return Err(conflict(
                    "ROSTER_COWORKER_REQUIRED",
                    "Wait for the coworker to accept the swap first.",
                ));
            }
        }
        if decision == "reject" {
            if reason.trim().chars().count() < 3 {
                return Err(unprocessable(
                    "ROSTER_REASON",
                    "Give a reason for rejecting the request.",
                ));
            }
            next = "rejected";
        } else {
            let checked = request_check(connection, actor, &request).await?;
            let mut released: Vec<Value> = Vec::new();
            if let Some(row) = &checked.source_assignment {
                released.push(row.clone());
            }
            if let Some(row) = &checked.target_assignment {
                released.push(row.clone());
            }
            let mut lock_ids: Vec<String> = vec![need_text(&checked.target, "id")?];
            if let Some(source) = &checked.source {
                lock_ids.push(need_text(source, "id")?);
            }
            sqlx::query(SQL_ROSTER_LOCK_SHIFTS)
                .bind(id_list(&lock_ids))
                .fetch_all(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            let mut released_ids: Vec<String> = Vec::new();
            for row in &released {
                let assignment_id = need_text(row, "id")?;
                sqlx::query(SQL_ROSTER_RELEASE_BY_ID)
                    .bind(&assignment_id)
                    .execute(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?;
                released_ids.push(assignment_id);
            }
            let target_id = need_text(&checked.target, "id")?;
            assign(connection, &target_id, &checked.requester).await?;
            if let (Some(coworker_staff), Some(source)) = (&checked.coworker, &checked.source) {
                let source_id = need_text(source, "id")?;
                assign(connection, &source_id, coworker_staff).await?;
            }
            invalidate(connection, actor, &[], &released_ids, &id).await?;
            let mut week_ids: Vec<String> = Vec::new();
            for week in [
                text(&checked.target, "week_id").map(str::to_owned),
                checked
                    .source
                    .as_ref()
                    .and_then(|row| text(row, "week_id").map(str::to_owned)),
            ]
            .into_iter()
            .flatten()
            {
                if !week_ids.contains(&week) {
                    week_ids.push(week);
                }
            }
            sqlx::query(SQL_ROSTER_WEEK_BUMP_MANY)
                .bind(now_ms())
                .bind(id_list(&week_ids))
                .execute(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            for week_id in &week_ids {
                let week = week_row(connection, actor, week_id).await?;
                require_coverage(connection, &week).await?;
            }
            next = "approved";
        }
    }
    let version = need_millis(&request, "version")? + 1;
    sqlx::query(SQL_ROSTER_REQUEST_DECIDE)
        .bind(next)
        .bind(&reason)
        .bind(&decision)
        .bind(&actor.user_id)
        .bind(&actor.user_id)
        .bind(now_ms())
        .bind(&id)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let requester = text(&request, "requester_person_id").map(str::to_owned);
    let coworker_person = text(&request, "coworker_person_id").map(str::to_owned);
    let mut recipients: Vec<String> = Vec::new();
    if let Some(person) = &requester {
        recipients.push(person.clone());
    }
    if let Some(person) = &coworker_person {
        recipients.push(person.clone());
    }
    let message = if next == "pending_manager" {
        "The coworker accepted your swap. A manager will review it.".to_owned()
    } else {
        format!("Your roster request was {next}.")
    };
    write_notice(
        connection,
        actor,
        "roster_request",
        &id,
        version,
        &message,
        &recipients,
    )
    .await?;
    if next == "pending_manager" {
        let target_id = need_text(&request, "target_shift_id")?;
        let target = shift_row(connection, actor, &target_id).await?;
        notify_managers(
            connection,
            actor,
            &id,
            version,
            requester.as_deref(),
            coworker_person.as_deref(),
            &target,
        )
        .await?;
    }
    Ok((
        json!({"id": id, "version": version, "state": next}),
        department_id,
        None,
        Some(id),
    ))
}

/// Retained `applyCommand` minus replay/commit. The caller owns
/// the serializable transaction, the purchase-cast boundary and
/// receipt replay/commit; on success it commits with `record_id`,
/// the result version and scope department from this outcome
/// (re-reading the scope department as retained commit did).
pub async fn apply_roster_command_on(
    connection: &mut PgConnection,
    actor: &RosterActor,
    input: &Value,
    key: &str,
) -> Result<RosterCommandOutcome, BusinessError> {
    validate_roster_command(input)?;
    sqlx::query(SQL_ROSTER_LOCK_COMPANY)
        .bind(&actor.company_id)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let staff = self_staff(connection, actor).await?;
    let manager = actor.manager();
    let action = field_str(input, "action").unwrap_or_default().to_owned();
    if !action.starts_with("request.") {
        need_perm(connection, actor, "roster.manage").await?;
    }
    let record_id = record_id(input, &action, key);
    let staff_ref = staff.as_ref();
    let (result, department_id, week_id, request_id) = match action.as_str() {
        "template.save" => template_save(connection, actor, input, staff_ref, &record_id).await?,
        "week.create" => week_create(connection, actor, input, staff_ref, &record_id).await?,
        "week.publish" => week_publish(connection, actor, input, staff_ref).await?,
        "shift.save" => shift_save(connection, actor, input, staff_ref, &record_id).await?,
        "shift.cancel" => shift_cancel(connection, actor, input, staff_ref).await?,
        "request.create" => request_create(connection, actor, input, staff_ref, &record_id).await?,
        _ => request_decide(connection, actor, input, staff_ref, manager).await?,
    };
    let has_reason = matches!(
        action.as_str(),
        "shift.save" | "shift.cancel" | "request.create" | "request.decide"
    );
    let result_id = result
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    write_history(
        connection,
        actor,
        &department_id,
        &result_id,
        &action,
        &reason_of(input, has_reason),
        &evidence(input, &action),
        week_id.as_deref(),
        request_id.as_deref(),
    )
    .await?;
    Ok(RosterCommandOutcome {
        result,
        record_id,
        department_id,
    })
}

#[cfg(test)]
#[path = "../../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Connection as _;

    #[test]
    fn command_statements_keep_registry_shapes() {
        assert!(SQL_ROSTER_WEEK_BY_ID.contains("WHERE company_id=$1 AND id=$2"));
        assert!(SQL_ROSTER_REQUEST_BY_ID.contains("WHERE company_id=$1 AND id=$2"));
        assert!(SQL_ROSTER_CAPACITY.contains("NOT(id=ANY($2::text[]))"));
        assert!(SQL_ROSTER_TEMPLATE_BY_ID.contains("department_id=$3"));
        assert!(SQL_ROSTER_TIMEZONE.contains("pg_timezone_names"));
        assert!(SQL_ROSTER_WEEK_EXISTS.contains("week_start=$3::date"));
        assert!(SQL_ROSTER_WEEK_INSERT.contains("$5::date"));
        assert!(SQL_ROSTER_SHIFT_INSERT.contains("$5::date"));
        assert!(SQL_ROSTER_SHIFT_UPSERT.contains("$5::date"));
        assert!(
            SQL_ROSTER_NOTIFY_MANAGERS
                .contains("iam_role_allows(a.role,a.company_id,'roster.approve')")
        );
        assert!(SQL_ROSTER_LOCK_ASSIGNMENTS.ends_with("FOR UPDATE"));
        assert!(SQL_ROSTER_LOCK_SHIFTS.contains("ORDER BY id FOR UPDATE"));
        assert!(SQL_ROSTER_INVALIDATE.contains("RETURNING *"));
        assert!(SQL_ROSTER_WEEK_BUMP_RETURNING.contains("RETURNING *"));
        assert!(SQL_ROSTER_TEMPLATE_UPSERT.contains("ON CONFLICT(id)"));
        assert!(SQL_ROSTER_SHIFT_UPSERT.contains("ON CONFLICT(id)"));
        assert!(SQL_ROSTER_REQUEST_DECIDE.contains("accepted_by=CASE WHEN $3='accept'"));
        assert!(SQL_ROSTER_NOTICE_INSERT.contains("ON CONFLICT DO NOTHING"));
        for sql in [
            SQL_ROSTER_ROLE_ALLOWS,
            SQL_ROSTER_WEEK_BY_ID,
            SQL_ROSTER_TIMES,
            SQL_ROSTER_CAPACITY,
            SQL_ROSTER_NOTICE_USER,
            SQL_ROSTER_TEMPLATE_BY_ID,
            SQL_ROSTER_TIMEZONE,
            SQL_ROSTER_WEEK_EXISTS,
            SQL_ROSTER_TEMPLATE_ACTIVE,
            SQL_ROSTER_SHIFTS_ACTIVE_ORDER,
            SQL_ROSTER_SHIFTS_ACTIVE,
            SQL_ROSTER_ASSIGNMENT_BY_ID,
            SQL_ROSTER_ASSIGNMENT_BY_SHIFT,
            SQL_ROSTER_REQUEST_BY_ID,
            SQL_ROSTER_REQUEST_PENDING,
            SQL_ROSTER_NOTIFY_MANAGERS,
            SQL_ROSTER_LOCK_ASSIGNMENTS,
            SQL_ROSTER_LOCK_PERSON,
            SQL_ROSTER_LOCK_SHIFTS,
            SQL_ROSTER_LOCK_COMPANY,
            SQL_ROSTER_ASSIGN_INSERT,
            SQL_ROSTER_HISTORY_INSERT,
            SQL_ROSTER_INVALIDATE,
            SQL_ROSTER_TEMPLATE_UPSERT,
            SQL_ROSTER_WEEK_INSERT,
            SQL_ROSTER_SHIFT_INSERT,
            SQL_ROSTER_WEEK_PUBLISH,
            SQL_ROSTER_SHIFT_UPSERT,
            SQL_ROSTER_RELEASE_BY_SHIFT,
            SQL_ROSTER_WEEK_BUMP,
            SQL_ROSTER_WEEK_BUMP_RETURNING,
            SQL_ROSTER_SHIFT_CANCEL,
            SQL_ROSTER_REQUEST_INSERT,
            SQL_ROSTER_RELEASE_BY_ID,
            SQL_ROSTER_WEEK_BUMP_MANY,
            SQL_ROSTER_REQUEST_DECIDE,
            SQL_ROSTER_NOTICE_INSERT,
        ] {
            assert!(!sql.contains('?'), "{sql}");
        }
    }

    #[test]
    fn evidence_applies_defaults_trims_and_strips_unknowns() {
        let template = json!({"action":"template.save","departmentId":"dept-1","name":"  Morning  ","startTime":"08:00","endTime":"16:00","capacity":3,"extra":true});
        assert_eq!(
            evidence(&template, "template.save"),
            "{\"action\":\"template.save\",\"departmentId\":\"dept-1\",\"name\":\"Morning\",\"startTime\":\"08:00\",\"endTime\":\"16:00\",\"capacity\":3,\"active\":true}"
        );
        let week = json!({"action":"week.create","departmentId":"dept-1","weekStart":"2026-11-23"});
        assert_eq!(
            evidence(&week, "week.create"),
            "{\"action\":\"week.create\",\"departmentId\":\"dept-1\",\"weekStart\":\"2026-11-23\",\"timezone\":\"Asia/Bangkok\"}"
        );
        let shift = json!({"action":"shift.save","weekId":"wk-1","expectedVersion":1,"date":"2026-11-23","name":" Shift ","startTime":"08:00","endTime":"16:00","capacity":2,"personIds":["p-1"]});
        assert_eq!(
            evidence(&shift, "shift.save"),
            "{\"action\":\"shift.save\",\"weekId\":\"wk-1\",\"expectedVersion\":1,\"date\":\"2026-11-23\",\"name\":\"Shift\",\"startTime\":\"08:00\",\"endTime\":\"16:00\",\"capacity\":2,\"personIds\":[\"p-1\"],\"reason\":\"\"}"
        );
        let decide = json!({"action":"request.decide","id":"rq-1","expectedVersion":2,"decision":"approve","reason":"  ok  "});
        assert_eq!(
            evidence(&decide, "request.decide"),
            "{\"action\":\"request.decide\",\"id\":\"rq-1\",\"expectedVersion\":2,\"decision\":\"approve\",\"reason\":\"ok\"}"
        );
    }

    #[test]
    fn record_id_mirrors_parsed_input_rule() {
        assert_eq!(
            record_id(&json!({"action":"week.create"}), "week.create", "k1"),
            "roster-k1"
        );
        assert_eq!(
            record_id(&json!({"action":"request.create"}), "request.create", "k1"),
            "roster-k1"
        );
        assert_eq!(
            record_id(
                &json!({"action":"template.save","id":"t-1"}),
                "template.save",
                "k1"
            ),
            "t-1"
        );
        assert_eq!(
            record_id(&json!({"action":"template.save"}), "template.save", "k1"),
            "roster-k1"
        );
        assert_eq!(
            record_id(
                &json!({"action":"shift.save","weekId":"w-1"}),
                "shift.save",
                "k9"
            ),
            "roster-k9"
        );
        assert_eq!(
            record_id(
                &json!({"action":"week.publish","id":"wk-1"}),
                "week.publish",
                "k1"
            ),
            "wk-1"
        );
    }

    #[test]
    fn conflict_message_joins_closed_issue_set() {
        assert_eq!(conflict_message(&[STAFF_ISSUE.to_owned()]), STAFF_ISSUE);
        assert_eq!(
            conflict_message(&[ENGAGEMENT_ISSUE.to_owned(), LEAVE_ISSUE.to_owned()]),
            "The staff engagement changed; reassign this shift. Approved leave overlaps this shift."
        );
        assert_eq!(
            conflict_message(&[
                DATES_ISSUE.to_owned(),
                LEAVE_ISSUE.to_owned(),
                OVERLAP_ISSUE.to_owned()
            ]),
            "Shift falls outside the staff engagement dates. Approved leave overlaps this shift. Another assigned shift overlaps this time."
        );
        assert_eq!(id_list(&[]), "{}");
        assert_eq!(id_list(&["a".to_owned(), "b".to_owned()]), "{a,b}");
    }

    /// PG-gated engine exercise on a minimal schema (iam_* stubs):
    /// template.save create, week.create, then a stale
    /// template.save conflicts. Early-returns when
    /// `ERPX_TEST_ADMIN_URL` is unset (env-unset unit runs).
    #[tokio::test]
    async fn pg_gated_template_and_week_create_run() {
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
                 CREATE TABLE people_roster_weeks(id text PRIMARY KEY,company_id text,branch_id text,department_id text,week_start date,timezone text,state text NOT NULL DEFAULT 'draft',version bigint NOT NULL DEFAULT 1,created_by text,published_by text,created_at bigint,updated_at bigint);\
                 CREATE TABLE people_roster_templates(id text PRIMARY KEY,company_id text,department_id text,name text,start_time text,end_time text,capacity integer,active boolean,version bigint,created_by text,updated_at bigint);\
                 CREATE TABLE people_roster_locks(company_id text PRIMARY KEY,version bigint NOT NULL DEFAULT 1);\
                 CREATE TABLE people_roster_history(id text PRIMARY KEY,company_id text,department_id text,week_id text,request_id text,record_id text,action text,actor_id text,reason text,evidence_json text,created_at bigint);\
                 CREATE FUNCTION iam_role_allows(text,text,text) RETURNS boolean LANGUAGE sql AS $$SELECT true$$;\
                 CREATE FUNCTION iam_assignment_active(text,bigint) RETURNS boolean LANGUAGE sql AS $$SELECT true$$;\
                 CREATE FUNCTION iam_principal_active(text,text,bigint) RETURNS boolean LANGUAGE sql AS $$SELECT true$$;\
                 CREATE FUNCTION iam_same_person(text,text,text) RETURNS boolean LANGUAGE sql AS $$SELECT $1=$2$$;\
                 INSERT INTO hr_people(id,user_id,company_id,legal_name,status,merged_into_id) VALUES('person-actor','actor-1','company-1','Actor One','active',NULL);\
                 INSERT INTO hr_engagements(id,person_id,company_id,department_id,status,start_date,end_date,position_id) VALUES('eng-actor','person-actor','company-1','dept-1','active','2000-01-01',NULL,NULL);\
                 INSERT INTO assignments(id,user_id,company_id,valid_from,valid_until,revoked_at) VALUES('asg-actor','actor-1','company-1',0,4102444800000,NULL);\
                 INSERT INTO organization_nodes(id,company_id,parent_id,status,kind,display_name,branch_id) VALUES('dept-1','company-1',NULL,'active','department','People',NULL)",
            ))
            .execute(&mut *connection)
            .await
            .unwrap();
            let actor = RosterActor {
                company_id: "company-1".into(),
                user_id: "actor-1".into(),
                assignment_id: "asg-actor".into(),
                permissions: vec!["roster.manage".into()],
                role: Some("hr_admin".into()),
                branch_id: None,
                department_id: None,
            };
            let mut tx = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let template = json!({"action":"template.save","departmentId":"dept-1","name":"Morning","startTime":"08:00","endTime":"16:00","capacity":3});
            let outcome = apply_roster_command_on(&mut tx, &actor, &template, "key-t1")
                .await
                .unwrap();
            assert_eq!(outcome.record_id, "roster-key-t1");
            assert_eq!(outcome.result, json!({"id": "roster-key-t1", "version": 1}));
            assert_eq!(outcome.department_id, "dept-1");
            // Stale expectedVersion on the now-existing template.
            let stale = json!({"action":"template.save","departmentId":"dept-1","id":"roster-key-t1","expectedVersion":99,"name":"Morning","startTime":"08:00","endTime":"16:00","capacity":3});
            let error = apply_roster_command_on(&mut tx, &actor, &stale, "key-t2")
                .await
                .unwrap_err();
            assert_eq!(error.code, "ROSTER_CHANGED");
            // A fresh transaction is required after an error in
            // Postgres, so verify the week create on a new unit
            // over the same connection in a follow-up check below
            // by rolling back the aborted one first.
            tx.rollback().await.unwrap();
            let mut tx = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let week = json!({"action":"week.create","departmentId":"dept-1","weekStart":"2027-01-04","timezone":"UTC"});
            let outcome = apply_roster_command_on(&mut tx, &actor, &week, "key-w1")
                .await
                .unwrap();
            assert_eq!(outcome.record_id, "roster-key-w1");
            assert_eq!(outcome.result["state"], json!("draft"));
            let history: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM people_roster_history WHERE record_id='roster-key-w1' AND action='week.create'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(history, 1);
            tx.commit().await.unwrap();
        })
        .await;
    }
}
