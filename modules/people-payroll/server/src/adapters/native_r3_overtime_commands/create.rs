//! Pg binding of [`OvertimeCommandPort::create`]: the retained
//! `createOvertime` / `applyCreate` (`application/overtime.ts`) over
//! one owner unit — replay first, preview computation on the shared
//! connection (its blockers do **not** gate the draft insert, exactly
//! as retained), the setup staff re-read, the commit key-shape gate,
//! `SQL_OVERTIME_INSERT`, then the receipt/audit/outbox ledger.
//!
//! Owner-local divergences, documented for the lead: the purchased
//! **command** gate (`withWorkforcePurchasedCommand`) is not bound —
//! the header actor carries no role/branch/department/authority
//! projection to evaluate it with (same class as slice A's unbound
//! purchased-read gate). The replay fingerprint therefore binds the
//! thin actor (`role: ""`, `authority`/`branch`/`department` null),
//! so a receipt written by the retained TS commit will not replay
//! here (and vice versa) until the header actor is extended. The
//! audit/outbox ids follow the landed leave precedent
//! (`people-overtime-audit-{key}` / `people-overtime-outbox-{key}`,
//! record/aggregate type `overtime`), a lead-visible choice with no
//! landed overtime precedent. The `eligibility` arm (slice D) is
//! the retained `applyEligibility` over one owner unit (see
//! `eligibility::run_eligibility`): replay first, then the inner
//! company-authority gate — fail-closed
//! (`503 PEOPLE_PAYROLL_OVERTIME_AUTHORITY_UNAVAILABLE`) until
//! composition binds [`PgOvertimeCompanyAuthority`] via
//! [`PgOvertimeCreate::with_authority`], never a fabricated grant.
//!
//! The `command` arm (slice C) is the retained `applyCommand`
//! orchestration over one owner unit: replay first, the request-row
//! lock read (`pp_lock_overtime_request_row`), the visible-row or
//! override-record resolution with its permitted-actions assembly,
//! the version/permitted gates, the attachment purpose gates and
//! Files binding guards, then the save/submit/actuals, withdraw or
//! decide branch, the state update, attachment steps, notification,
//! the commit key-shape gate (at the retained commit position) and
//! the same receipt/audit/outbox ledger as `create`. Approval
//! open/prepare/close, attachment binding and notification are
//! cross-owner ports (workflow/files/collaboration have no
//! people-payroll dependency in reverse): [`PgOvertimeCreate::new`]
//! binds fail-closed defaults and [`PgOvertimeCreate::with_ports`]
//! is the composition constructor (the lead binds the real ports;
//! until then every port touch fails `503` with its
//! `OVERTIME_*_PORT_UNAVAILABLE` code instead of fabricating
//! effects, exactly as the landed expense command defaults). The
//! approval view itself is owner-local
//! (`expense_approval::approval_view_for`, kind `overtime`); the
//! actor role it binds is read from the actor's assignment row
//! because the header actor carries none (same thin-actor class as
//! above; permissions ride the header). The decide arm builds the
//! retained TS decision evidence owner-side (plain activeAuthority,
//! or the override shape from the view's current approver) and
//! carries the view `can_override` on the prepare request; the
//! retained `next?.stage` is derived owner-side from the advanced
//! instance's current step after prepare (the workflow port returns
//! only final/phase). Preview/setup is read once
//! per save-branch command (the retained code reads setup inside
//! preview and again for the branch; one read serves both here).

use super::application::{OvertimeCommandPort, OvertimeFuture};
use super::eligibility::{
    NoOvertimeCompanyAuthorityPort, OvertimeCompanyAuthorityPort, eligibility_input,
    run_eligibility,
};
use super::domain::{OvertimeActor, invalid, overtime_not_found, unavailable};
use super::postgres::{
    SQL_OVERTIME_INSERT, SQL_OVERTIME_INSERT_HANDOFF, SQL_OVERTIME_SET_NOTE,
    SQL_OVERTIME_SET_STATE, SQL_OVERTIME_STAGE_SNAPSHOT, SQL_OVERTIME_UPDATE_DETAILS,
};
use super::preview::{SQL_ACTIVE_STAFF, now, preview_input, staff_link};
use crate::adapters::expense_approval::approval_view_for;
use crate::adapters::expense_flow_facts::{
    ExpenseDecisionEvidenceActor, override_decision_evidence_json, plain_decision_evidence_json,
};
use crate::adapters::native_r3_overtime_requests::SQL_OVERTIME_ROW;
use crate::adapters::overtime_flow_facts::{
    OvertimeApprovalClosePort, OvertimeApprovalOpenPort, OvertimeApprovalPreparePort,
    OvertimeCloseRequest, OvertimeFlowFactsActor, OvertimeFlowRouteStepFact,
    OvertimePrepareRequest, OvertimePreviewInput, OvertimePreviewStaffFacts,
    OvertimeSubmissionOpenInput, OvertimeSubmitRowFacts, OvertimeSubmitVerdict,
    PgOvertimeFlowFacts, overtime_decision_next_state, overtime_preview_snapshot_json,
    overtime_submission_open_request,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
use std::sync::Arc;

type TxError = PgTransactionError<BusinessError>;

fn biz(error: BusinessError) -> TxError {
    PgTransactionError::Business(error)
}

fn map_err(error: TxError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Retained preview-time failure when the zone does not exist: the
/// conversion plan itself raises a Postgres error for an unknown
/// zone name, so create checks `pg_timezone_names` first (the
/// leave-admin timezone precedent) and fails with the retained
/// `422 OVERTIME_TIME` instead of surfacing the database error.
fn time_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "OVERTIME_TIME",
        "This local time does not exist in the selected timezone.",
    )
}

fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

fn stale_version() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "STALE_VERSION",
        "This request changed. Reload to review the current version; your entered values are retained.",
    )
}

fn action_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "OVERTIME_ACTION",
        "This action is not available to you at the current stage.",
    )
}

/// Retained `fail('OVERTIME_BLOCKED', p.blockers.join(' '))`: the
/// joined message is request-scoped, so it leaks like the landed
/// roster-command precedent (`BusinessError` messages are static).
fn blocked(blockers: &[String]) -> BusinessError {
    let joined = blockers.join(" ");
    let message: &'static str = Box::leak(joined.into_boxed_str());
    BusinessError::new(FailureKind::Conflict, "OVERTIME_BLOCKED", message)
}

fn port_unavailable(code: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        code,
        "The native People Payroll overtime service is unavailable.",
    )
}

/// Retained `overtimeLabels` (`ui/lib/overtime.ts`), the
/// notification message per resulting state.
fn state_label(state: &str) -> &'static str {
    match state {
        "draft" => "Draft",
        "pending_authorization" => "Manager authorization",
        "authorized" => "Submit actual hours",
        "pending_verification" => "Manager verification",
        "pending_hr" => "HR approval",
        "returned" => "Correct actual hours",
        "rejected" => "Rejected",
        "withdrawn" => "Withdrawn",
        "approved" => "Approved · payroll handoff ready",
        _ => "",
    }
}

/// Retained `getOvertime` permitted actions (`createOvertimeRead`):
/// own draft/rejected `save,submit`; own authorized/returned
/// `save,actuals`; own non-terminal `withdraw`; deciding actions by
/// pending stage.
fn permitted_actions(state: &str, own: bool, can_decide: bool) -> Vec<&'static str> {
    let mut actions = Vec::new();
    if own && ["draft", "rejected"].contains(&state) {
        actions.extend(["save", "submit"]);
    }
    if own && ["authorized", "returned"].contains(&state) {
        actions.extend(["save", "actuals"]);
    }
    if own && !["approved", "withdrawn"].contains(&state) {
        actions.push("withdraw");
    }
    if can_decide {
        match state {
            "pending_authorization" => actions.extend(["authorize", "reject"]),
            "pending_verification" => actions.extend(["verify", "return"]),
            "pending_hr" => actions.extend(["approve", "return"]),
            _ => {}
        }
    }
    actions
}

/// Retained override-branch permitted actions (`applyCommand`): the
/// deciding pairs by pending stage, only when the view grants
/// override; never the requester's own actions.
fn override_permitted(state: &str, can_override: bool) -> Vec<&'static str> {
    if !can_override {
        return Vec::new();
    }
    match state {
        "pending_authorization" => vec!["authorize", "reject"],
        "pending_verification" => vec!["verify", "return"],
        "pending_hr" => vec!["approve", "return"],
        _ => Vec::new(),
    }
}

/// Retained commit key gate (`nativePpCommit`):
/// `/^[a-zA-Z0-9:_.-]{8,180}$/`.
fn valid_commit_key(key: &str) -> bool {
    (8..=180).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
}

fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn quoted(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

/// The parsed input object in schema order (the order the retained
/// fingerprint and ledger consume, never the raw body key order).
fn parsed_input_json(input: &OvertimePreviewInput) -> String {
    let roster = match &input.roster_shift_id {
        Some(value) => quoted(value),
        None => "null".to_owned(),
    };
    format!(
        "{{\"mode\":{},\"startLocal\":{},\"endLocal\":{},\"timezone\":{},\"breakMinutes\":{},\"reason\":{},\"lateExplanation\":{},\"rosterShiftId\":{}}}",
        quoted(&input.mode),
        quoted(&input.start_local),
        quoted(&input.end_local),
        quoted(&input.timezone),
        input.break_minutes,
        quoted(&input.reason),
        quoted(&input.late_explanation),
        roster,
    )
}

/// Retained workflow fingerprint payload (`commands.ts`): actor,
/// assignment, role, authority, company, branch, department,
/// operation, recordId, input — with the thin header actor's empty
/// role and null authority/branch/department (see module docs).
fn fingerprint_payload(actor: &OvertimeActor, input: &OvertimePreviewInput, id: &str) -> String {
    format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":\"\",\"authority\":null,\"company\":{},\"branch\":null,\"department\":null,\"operation\":\"overtime.create\",\"recordId\":{},\"input\":{}}}",
        quoted(&actor.user_id),
        quoted(&actor.assignment_id),
        quoted(&actor.company_id),
        quoted(id),
        parsed_input_json(input),
    )
}

fn request_hash(actor: &OvertimeActor, input: &OvertimePreviewInput, id: &str) -> String {
    sha256_hex(&fingerprint_payload(actor, input, id))
}

/// Retained `overtimeCommandSchema` mapping (`applyCommand` input):
/// zod defaults and trims (`note` trimmed, `override` false,
/// `attachmentSetIds` empty, `details` optional). The transport
/// already bounded the shape; a mistyped field fails exactly as
/// `preview_input` does for details.
#[derive(Clone)]
struct CommandInput {
    action: String,
    expected_version: i64,
    note: String,
    override_flag: bool,
    attachment_ids: Vec<String>,
    details: Option<OvertimePreviewInput>,
}

fn parse_command(body: &Value) -> Result<CommandInput, BusinessError> {
    let bad = || invalid("VALIDATION_FAILED", "Invalid overtime command.");
    let action = body
        .get("action")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(bad)?
        .to_owned();
    let expected_version = body
        .get("expectedVersion")
        .and_then(Value::as_i64)
        .ok_or_else(bad)?;
    let note = match body.get("note") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(value)) => value.trim().to_owned(),
        Some(_) => return Err(bad()),
    };
    let override_flag = match body.get("override") {
        None => false,
        Some(value) => value.as_bool().ok_or_else(bad)?,
    };
    let attachment_ids = match body.get("attachmentSetIds") {
        None => Vec::new(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| item.as_str().map(str::to_owned).ok_or_else(bad))
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => return Err(bad()),
    };
    let details = match body.get("details") {
        None | Some(Value::Null) => None,
        Some(value) => Some(preview_input(value)?),
    };
    Ok(CommandInput {
        action,
        expected_version,
        note,
        override_flag,
        attachment_ids,
        details,
    })
}

/// Parsed command input in schema order (the order the retained
/// fingerprint consumes); an absent `details` key is omitted
/// exactly as `JSON.stringify` omits `undefined`.
fn command_input_json(input: &CommandInput) -> String {
    let details = match &input.details {
        Some(value) => format!(",\"details\":{}", parsed_input_json(value)),
        None => String::new(),
    };
    let ids = input
        .attachment_ids
        .iter()
        .map(|id| quoted(id))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{{\"action\":{},\"expectedVersion\":{}{},\"note\":{},\"override\":{},\"attachmentSetIds\":[{}]}}",
        quoted(&input.action),
        input.expected_version,
        details,
        quoted(&input.note),
        input.override_flag,
        ids,
    )
}

fn command_fingerprint_payload(
    actor: &OvertimeActor,
    operation: &str,
    id: &str,
    input_json: &str,
) -> String {
    format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":\"\",\"authority\":null,\"company\":{},\"branch\":null,\"department\":null,\"operation\":{},\"recordId\":{},\"input\":{}}}",
        quoted(&actor.user_id),
        quoted(&actor.assignment_id),
        quoted(&actor.company_id),
        quoted(operation),
        quoted(id),
        input_json,
    )
}

fn command_request_hash(
    actor: &OvertimeActor,
    operation: &str,
    id: &str,
    input_json: &str,
) -> String {
    sha256_hex(&command_fingerprint_payload(
        actor, operation, id, input_json,
    ))
}

/// `pp_lock_overtime_request_row` (`native_lock_sql`, binds: id,
/// company): the retained discarded lock-first read.
const SQL_LOCK_ROW: &str =
    "SELECT id FROM overtime_requests WHERE id=$1 AND company_id=$2 FOR UPDATE";

/// `people_payroll_rd_overtime_record` projection without the
/// visible-row filter (binds: id, company), spelled like
/// `SQL_OVERTIME_ROW`.
const SQL_RECORD_ROW: &str = "SELECT o.id,o.company_id,o.engagement_id,o.person_id,o.branch_id,o.department_id,o.created_by,o.mode,o.state,o.timezone,o.start_local,o.end_local,o.starts_at,o.ends_at,o.break_minutes,o.minutes,o.reason,o.late_explanation,o.roster_shift_id,o.planned_snapshot::text planned_snapshot,o.actuals_snapshot::text actuals_snapshot,o.decision_note,o.version,o.created_at,o.updated_at FROM overtime_requests o WHERE o.id=$1 AND o.company_id=$2";

/// `RD_OVERTIME_EVIDENCE_SETS` verbatim (binds: company, JSON array
/// of set ids).
const SQL_EVIDENCE_SETS: &str = "SELECT id,purpose_key,component_kind FROM attachment_sets WHERE company_id=$1 AND id = ANY(ARRAY(SELECT jsonb_array_elements_text($2::jsonb)))";

/// `people_payroll_rd_overtime_time_conflict` verbatim (binds:
/// company, engagement, from date, to date).
const SQL_TIME_CONFLICT: &str = "SELECT id FROM hr_time_entries WHERE company_id=$1 AND engagement_id=$2 AND work_date BETWEEN $3 AND $4 AND overtime_hours>0 AND status IN ('draft','submitted','approved') LIMIT 1";

/// Stage of the advanced instance's current step (binds: record
/// id, company) — the retained `decision.next?.stage` after the
/// workflow advance lands `current_step` on the next pending step.
const SQL_NEXT_STAGE: &str = "SELECT s.stage FROM approval_steps s JOIN approval_instances i ON i.id=s.instance_id WHERE i.record_type='overtime' AND i.record_id=$1 AND i.company_id=$2 AND s.ordinal=i.current_step ORDER BY i.insertion_order DESC LIMIT 1";

/// The overtime row subset `applyCommand` gates and writes on
/// (`OvertimeRow`).
struct CommandRow {
    company_id: String,
    engagement_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    created_by: String,
    mode: String,
    state: String,
    timezone: String,
    start_local: String,
    end_local: String,
    ends_at: i64,
    minutes: i64,
    break_minutes: i64,
    reason: String,
    late_explanation: String,
    roster_shift_id: Option<String>,
    actuals_snapshot: Option<String>,
    version: i64,
}

fn row_integer(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, TxError> {
    row.try_get::<Option<i64>, _>(column)
        .ok()
        .flatten()
        .or_else(|| {
            row.try_get::<Option<i32>, _>(column)
                .ok()
                .flatten()
                .map(i64::from)
        })
        .ok_or_else(|| biz(unavailable()))
}

fn pack_command_row(row: &sqlx::postgres::PgRow) -> Result<CommandRow, TxError> {
    let text = |column: &str| {
        row.try_get::<String, _>(column)
            .map_err(|_| biz(unavailable()))
    };
    let opt = |column: &str| {
        row.try_get::<Option<String>, _>(column)
            .map_err(|_| biz(unavailable()))
    };
    Ok(CommandRow {
        company_id: text("company_id")?,
        engagement_id: text("engagement_id")?,
        branch_id: opt("branch_id")?,
        department_id: opt("department_id")?,
        created_by: text("created_by")?,
        mode: text("mode")?,
        state: text("state")?,
        timezone: text("timezone")?,
        start_local: text("start_local")?,
        end_local: text("end_local")?,
        ends_at: row_integer(row, "ends_at")?,
        minutes: row_integer(row, "minutes")?,
        break_minutes: row_integer(row, "break_minutes")?,
        reason: text("reason")?,
        late_explanation: text("late_explanation")?,
        roster_shift_id: opt("roster_shift_id")?,
        actuals_snapshot: opt("actuals_snapshot")?,
        version: row_integer(row, "version")?,
    })
}

impl CommandRow {
    /// Retained `detailsOf(row)`.
    fn details(&self) -> OvertimePreviewInput {
        OvertimePreviewInput {
            mode: self.mode.clone(),
            start_local: self.start_local.clone(),
            end_local: self.end_local.clone(),
            timezone: self.timezone.clone(),
            break_minutes: self.break_minutes,
            reason: self.reason.clone(),
            late_explanation: self.late_explanation.clone(),
            roster_shift_id: self.roster_shift_id.clone(),
        }
    }

    fn submit_facts(&self) -> OvertimeSubmitRowFacts {
        OvertimeSubmitRowFacts {
            mode: self.mode.clone(),
            state: self.state.clone(),
            created_by: self.created_by.clone(),
            engagement_id: self.engagement_id.clone(),
        }
    }
}

fn flow_actor(actor: &OvertimeActor) -> OvertimeFlowFactsActor {
    OvertimeFlowFactsActor {
        user_id: actor.user_id.clone(),
        company_id: actor.company_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role: String::new(),
        branch_id: None,
        department_id: None,
        has_inventory_read: false,
        has_commerce_read: false,
        has_leave_evidence_read: false,
        has_authority_context: false,
        session_id: None,
        authority_revision: None,
        assignment_version: None,
        role_revision: None,
        identity_version: None,
        emergency_until: None,
        hr_appointment_version: None,
    }
}

/// One active-staff read: the preview facts plus the person/scope
/// columns the draft insert binds.
struct CreateStaff {
    preview: OvertimePreviewStaffFacts,
    person_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
}

async fn read_staff(
    connection: &mut PgConnection,
    actor: &OvertimeActor,
    now: TimestampMillis,
) -> Result<CreateStaff, TxError> {
    let rows = sqlx::query(SQL_ACTIVE_STAFF)
        .bind(actor.company_id.as_str())
        .bind(now.get())
        .bind(now.get())
        .bind(actor.user_id.as_str())
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    match rows.as_slice() {
        [] => Err(biz(staff_link(
            "An active employee or contractor engagement and account are required in this company.",
        ))),
        [one] => Ok(CreateStaff {
            person_id: one.try_get("person_id").map_err(|_| biz(unavailable()))?,
            branch_id: one
                .try_get::<Option<String>, _>("branch_id")
                .map_err(|_| biz(unavailable()))?,
            department_id: one
                .try_get::<Option<String>, _>("department_id")
                .map_err(|_| biz(unavailable()))?,
            preview: OvertimePreviewStaffFacts {
                engagement_id: one
                    .try_get("engagement_id")
                    .map_err(|_| biz(unavailable()))?,
                worker_type: one.try_get("worker_type").map_err(|_| biz(unavailable()))?,
                start_date: one.try_get("start_date").map_err(|_| biz(unavailable()))?,
                end_date: one
                    .try_get::<Option<String>, _>("end_date")
                    .map_err(|_| biz(unavailable()))?,
            },
        }),
        _ => Err(biz(staff_link(
            "Multiple active engagements need correction before this action.",
        ))),
    }
}

fn result_json(id: &str) -> String {
    format!(
        "{{\"id\":{},\"version\":1,\"state\":\"draft\"}}",
        quoted(id)
    )
}

#[allow(clippy::too_many_arguments)]
async fn insert_ledger(
    connection: &mut PgConnection,
    actor: &OvertimeActor,
    branch_id: &Option<String>,
    department_id: &Option<String>,
    key: &str,
    operation: &str,
    id: &str,
    version: i64,
    state: &str,
    request_hash: &str,
    result: &Value,
    now: TimestampMillis,
) -> Result<(), TxError> {
    let authority = serde_json::json!({
        "role": "",
        "assignmentId": actor.assignment_id,
        "companyId": actor.company_id,
        "branchId": branch_id,
        "departmentId": department_id,
        "userId": actor.user_id,
    });
    let authority_json = authority.to_string();
    let changed = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,\
         result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) \
         ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key)
    .bind(operation)
    .bind(&actor.user_id)
    .bind(request_hash)
    .bind(id)
    .bind(result.to_string())
    .bind(now.get())
    .bind(&authority_json)
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?
    .rows_affected();
    if changed != 1 {
        return Err(biz(conflict()));
    }
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,\
         record_id,record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,$10) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("people-overtime-audit-{key}"))
    .bind(key)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind(operation)
    .bind("overtime")
    .bind(id)
    .bind(version)
    .bind(now.get())
    .bind(&authority_json)
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?;
    let payload = serde_json::json!({
        "authority": authority,
        "id": id,
        "state": state,
        "companyId": actor.company_id,
        "version": version,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,\
         aggregate_version,payload_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("people-overtime-outbox-{key}"))
    .bind(key)
    .bind(operation)
    .bind("overtime")
    .bind(id)
    .bind(version)
    .bind(&payload)
    .bind(now.get())
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?;
    Ok(())
}

async fn replay_receipt(
    connection: &mut PgConnection,
    actor: &OvertimeActor,
    operation: &str,
    id: &str,
    key: &str,
    hash: &str,
) -> Result<Option<Value>, TxError> {
    let prior = sqlx::query(
        "SELECT request_hash,result_json FROM command_receipts WHERE command_id=$1 \
         AND operation=$2 AND actor_id=$3 AND record_id=$4 \
         AND authority_json::jsonb->>'companyId'=$5 \
         AND authority_json::jsonb->>'assignmentId'=$6 \
         AND authority_json::jsonb->>'userId'=$7",
    )
    .bind(key)
    .bind(operation)
    .bind(&actor.user_id)
    .bind(id)
    .bind(&actor.company_id)
    .bind(&actor.assignment_id)
    .bind(&actor.user_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?;
    if let Some(row) = prior {
        let stored: String = row
            .try_get("request_hash")
            .map_err(|_| biz(unavailable()))?;
        if stored != hash {
            return Err(biz(conflict()));
        }
        let raw: Option<String> = row.try_get("result_json").map_err(|_| biz(unavailable()))?;
        let result = raw
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .ok_or_else(|| biz(unavailable()))?;
        return Ok(Some(result));
    }
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM command_receipts WHERE command_id=$1)")
            .bind(key)
            .fetch_one(&mut *connection)
            .await
            .map_err(|_| biz(unavailable()))?;
    if exists {
        return Err(biz(conflict()));
    }
    Ok(None)
}

/// One binding context (`prepareAttachmentBinding` contract
/// context; `componentKind` is always `"action"` on this path).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimeBindingContext {
    pub purpose_key: String,
    pub component_ref: String,
}

/// Retained `prepareAttachmentBinding` inputs for one overtime
/// command (`bindingContract.targetType` is `"overtime_request"`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimeBindingRequest {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub attachment_set_ids: Vec<String>,
    pub binding_type: String,
    pub contexts: Vec<OvertimeBindingContext>,
    pub target_id: String,
    pub expected_target_version: i64,
    pub command_id: String,
    pub binding_id: String,
    pub now: i64,
}

/// One Files bind step: `$n`-numbered SQL plus its ordered binds
/// (the retained TS step statement shape), executed verbatim by
/// composition's `apply_steps` on the caller's connection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimeBindingStep {
    pub sql: String,
    pub binds: Vec<Value>,
}

/// Files binding outcome: the guard statements were executed by
/// `prepare` on the caller's connection (retained guards-first
/// order); `step_statements` execute at the retained tail position
/// (after the state update, before notification). Composition's
/// adapter maps the Files overtime-evidence plan onto this shape.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct OvertimePreparedBinding {
    pub step_statements: Vec<OvertimeBindingStep>,
}

/// Files-owned attachment binding port (composition binds the real
/// Files assembly; errors propagate unchanged).
pub trait OvertimeAttachmentBindingPort: Send + Sync {
    fn prepare<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a OvertimeBindingRequest,
    ) -> PgWorkFuture<'a, OvertimePreparedBinding, BusinessError>;

    fn apply_steps<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a OvertimeBindingRequest,
        prepared: &'a OvertimePreparedBinding,
    ) -> PgWorkFuture<'a, (), BusinessError>;
}

/// Collaboration-owned system notification port (composition binds
/// the real planner + execute; the retained statement is
/// `nativeOvertimeNotification` over company scope, recipient the
/// row creator, key `overtime-{id}-{version}`).
pub struct OvertimeNotifyRequest<'a> {
    pub company_id: &'a str,
    pub user_id: &'a str,
    pub record_type: &'a str,
    pub record_id: &'a str,
    pub record_version: i64,
    pub message: &'a str,
    pub now: i64,
}

pub trait OvertimeNotificationPort: Send + Sync {
    fn notify<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a OvertimeNotifyRequest<'a>,
    ) -> PgWorkFuture<'a, (), BusinessError>;
}

struct UnavailableOpen;

impl OvertimeApprovalOpenPort for UnavailableOpen {
    fn open_submission<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _request: &'a crate::adapters::overtime_flow_facts::OvertimeSubmissionOpenRequest,
    ) -> PgWorkFuture<'a, String, BusinessError> {
        Box::pin(
            async move { Err(port_unavailable("OVERTIME_APPROVAL_OPEN_PORT_UNAVAILABLE").into()) },
        )
    }
}

struct UnavailablePrepare;

impl OvertimeApprovalPreparePort for UnavailablePrepare {
    fn prepare_decision<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _request: &'a OvertimePrepareRequest,
    ) -> PgWorkFuture<'a, crate::adapters::overtime_flow_facts::OvertimePrepareOutcome, BusinessError>
    {
        Box::pin(async move {
            Err(port_unavailable("OVERTIME_APPROVAL_PREPARE_PORT_UNAVAILABLE").into())
        })
    }
}

struct UnavailableClose;

impl OvertimeApprovalClosePort for UnavailableClose {
    fn close_approvals<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _request: &'a OvertimeCloseRequest,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(
            async move { Err(port_unavailable("OVERTIME_APPROVAL_CLOSE_PORT_UNAVAILABLE").into()) },
        )
    }
}

struct UnavailableBinding;

impl OvertimeAttachmentBindingPort for UnavailableBinding {
    fn prepare<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _request: &'a OvertimeBindingRequest,
    ) -> PgWorkFuture<'a, OvertimePreparedBinding, BusinessError> {
        Box::pin(async move {
            Err(port_unavailable("OVERTIME_ATTACHMENT_BINDING_PORT_UNAVAILABLE").into())
        })
    }

    fn apply_steps<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _request: &'a OvertimeBindingRequest,
        _prepared: &'a OvertimePreparedBinding,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            Err(port_unavailable("OVERTIME_ATTACHMENT_BINDING_PORT_UNAVAILABLE").into())
        })
    }
}

struct UnavailableNotification;

impl OvertimeNotificationPort for UnavailableNotification {
    fn notify<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _request: &'a OvertimeNotifyRequest<'a>,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(
            async move { Err(port_unavailable("OVERTIME_NOTIFICATION_PORT_UNAVAILABLE").into()) },
        )
    }
}

/// Owner Pg create/command port: composition binds it per Holding
/// pool (lead wiring, f42 piece E). `new` keeps the landed
/// pool-only shape with fail-closed cross-owner ports; `with_ports`
/// binds the real workflow/files/collaboration ports.
pub struct PgOvertimeCreate {
    pool: DatabasePool,
    open: Arc<dyn OvertimeApprovalOpenPort>,
    prepare: Arc<dyn OvertimeApprovalPreparePort>,
    close: Arc<dyn OvertimeApprovalClosePort>,
    binding: Arc<dyn OvertimeAttachmentBindingPort>,
    notification: Arc<dyn OvertimeNotificationPort>,
    authority: Arc<dyn OvertimeCompanyAuthorityPort>,
}

impl PgOvertimeCreate {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            pool,
            open: Arc::new(UnavailableOpen),
            prepare: Arc::new(UnavailablePrepare),
            close: Arc::new(UnavailableClose),
            binding: Arc::new(UnavailableBinding),
            notification: Arc::new(UnavailableNotification),
            authority: Arc::new(NoOvertimeCompanyAuthorityPort),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn with_ports(
        pool: DatabasePool,
        open: Arc<dyn OvertimeApprovalOpenPort>,
        prepare: Arc<dyn OvertimeApprovalPreparePort>,
        close: Arc<dyn OvertimeApprovalClosePort>,
        binding: Arc<dyn OvertimeAttachmentBindingPort>,
        notification: Arc<dyn OvertimeNotificationPort>,
    ) -> Self {
        Self {
            pool,
            open,
            prepare,
            close,
            binding,
            notification,
            authority: Arc::new(NoOvertimeCompanyAuthorityPort),
        }
    }

    /// Bind the eligibility company-authority port (slice D;
    /// composition passes `PgOvertimeCompanyAuthority`). Until
    /// bound, `eligibility` fails closed after replay with
    /// `503 PEOPLE_PAYROLL_OVERTIME_AUTHORITY_UNAVAILABLE`.
    pub fn with_authority(
        mut self,
        authority: Arc<dyn OvertimeCompanyAuthorityPort>,
    ) -> Self {
        self.authority = authority;
        self
    }
}

/// Retained `applyCommand` over the caller's transaction, in
/// exact TS order (see module docs). Branch writes execute here;
/// the commit key-shape gate still precedes the ledger insert, so
/// a bad key rolls the whole unit back exactly as the retained
/// staged commit discards it.
#[allow(clippy::too_many_arguments)]
async fn run_command(
    connection: &mut PgConnection,
    actor: &OvertimeActor,
    id: &str,
    input: &CommandInput,
    operation: &str,
    key: &str,
    hash: &str,
    now: TimestampMillis,
    open: &Arc<dyn OvertimeApprovalOpenPort>,
    prepare: &Arc<dyn OvertimeApprovalPreparePort>,
    close: &Arc<dyn OvertimeApprovalClosePort>,
    binding: &Arc<dyn OvertimeAttachmentBindingPort>,
    notification: &Arc<dyn OvertimeNotificationPort>,
) -> Result<Value, TxError> {
    if let Some(result) = replay_receipt(connection, actor, operation, id, key, hash).await? {
        return Ok(result);
    }
    // Retained discarded lock-first read.
    sqlx::query(SQL_LOCK_ROW)
        .bind(id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    // Actor role for the approval view (header carries none; read
    // the assignment row, missing reads deny-by-default `""`).
    let role: String = sqlx::query_scalar("SELECT role FROM assignments WHERE id=$1")
        .bind(&actor.assignment_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?
        .unwrap_or_default();
    let (row, can_override, current_approver_id) = if input.override_flag {
        let found = sqlx::query(SQL_RECORD_ROW)
            .bind(id)
            .bind(&actor.company_id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| biz(unavailable()))?;
        let Some(found) = found else {
            return Err(biz(overtime_not_found()));
        };
        let packed = pack_command_row(&found)?;
        let view = approval_view_for(
            &mut *connection,
            &actor.user_id,
            &actor.assignment_id,
            &role,
            &actor.company_id,
            &actor.permissions,
            "overtime",
            id,
        )
        .await?;
        let permitted = override_permitted(&packed.state, view.can_override);
        if packed.version != input.expected_version {
            return Err(biz(stale_version()));
        }
        if !permitted.iter().any(|action| *action == input.action) {
            return Err(biz(action_denied()));
        }
        (packed, view.can_override, view.current_approver_id)
    } else {
        let found = sqlx::query(SQL_OVERTIME_ROW)
            .bind(id)
            .bind(&actor.company_id)
            .bind(&actor.user_id)
            .bind(&actor.user_id)
            .bind(&actor.assignment_id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| biz(unavailable()))?;
        let Some(found) = found else {
            return Err(biz(overtime_not_found()));
        };
        let packed = pack_command_row(&found)?;
        let view = approval_view_for(
            &mut *connection,
            &actor.user_id,
            &actor.assignment_id,
            &role,
            &actor.company_id,
            &actor.permissions,
            "overtime",
            id,
        )
        .await?;
        let own = packed.created_by == actor.user_id;
        let permitted = permitted_actions(&packed.state, own, view.can_decide);
        if packed.version != input.expected_version {
            return Err(biz(stale_version()));
        }
        if !permitted.iter().any(|action| *action == input.action) {
            return Err(biz(action_denied()));
        }
        (packed, view.can_override, view.current_approver_id)
    };
    let allowed_purposes: Vec<&'static str> = if input.action == "submit" {
        if row.mode == "advance" {
            vec!["planned_evidence"]
        } else {
            vec!["actual_evidence", "exception_evidence"]
        }
    } else if input.action == "actuals" {
        vec!["actual_evidence", "exception_evidence"]
    } else {
        Vec::new()
    };
    if !input.attachment_ids.is_empty() && allowed_purposes.is_empty() {
        return Err(biz(invalid(
            "OVERTIME_ATTACHMENT_ACTION",
            "Evidence can be bound only when planned or actual hours are submitted.",
        )));
    }
    if !input.attachment_ids.is_empty() {
        let binds = json!(input.attachment_ids).to_string();
        let sets = sqlx::query(SQL_EVIDENCE_SETS)
            .bind(&actor.company_id)
            .bind(&binds)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| biz(unavailable()))?;
        let unique: std::collections::HashSet<&str> =
            input.attachment_ids.iter().map(String::as_str).collect();
        let purpose_bad = sets.iter().any(|set| {
            let kind: String = set.try_get("component_kind").unwrap_or_default();
            let purpose: String = set.try_get("purpose_key").unwrap_or_default();
            kind != "action" || !allowed_purposes.contains(&purpose.as_str())
        });
        if sets.len() != unique.len() || purpose_bad {
            return Err(biz(invalid(
                "OVERTIME_ATTACHMENT_PURPOSE",
                "Choose only the evidence purpose allowed for this overtime submission.",
            )));
        }
    }
    let binding_request = if input.attachment_ids.is_empty() {
        None
    } else {
        Some(OvertimeBindingRequest {
            company_id: actor.company_id.clone(),
            user_id: actor.user_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            attachment_set_ids: input.attachment_ids.clone(),
            binding_type: if input.action == "submit" {
                "overtime_submission".to_owned()
            } else {
                "overtime_actuals".to_owned()
            },
            contexts: allowed_purposes
                .iter()
                .map(|purpose| OvertimeBindingContext {
                    purpose_key: (*purpose).to_owned(),
                    component_ref: if input.action == "actuals" {
                        "actual-hours".to_owned()
                    } else {
                        "request-submission".to_owned()
                    },
                })
                .collect(),
            target_id: id.to_owned(),
            expected_target_version: input.expected_version,
            command_id: key.to_owned(),
            binding_id: format!("{id}:{}:{}", input.action, input.expected_version + 1),
            now: now.get(),
        })
    };
    let prepared_binding = match &binding_request {
        Some(request) => Some(binding.prepare(&mut *connection, request).await?),
        None => None,
    };
    let new_version = row.version + 1;
    let state: String = if ["save", "submit", "actuals"].contains(&input.action.as_str()) {
        let details = input.details.clone().unwrap_or_else(|| row.details());
        if details.mode != row.mode {
            return Err(biz(BusinessError::new(
                FailureKind::Conflict,
                "OVERTIME_MODE",
                "Start a new request to change between advance and retrospective.",
            )));
        }
        let actual =
            input.action == "actuals" || ["authorized", "returned"].contains(&row.state.as_str());
        let staff = read_staff(&mut *connection, actor, now).await?;
        let outcome = PgOvertimeFlowFacts
            .overtime_preview(
                &mut *connection,
                &flow_actor(actor),
                &staff.preview,
                &details,
                actual,
                Some(id),
                now,
            )
            .await?;
        if staff.preview.engagement_id != row.engagement_id {
            return Err(biz(BusinessError::new(
                FailureKind::Conflict,
                "ENGAGEMENT_CHANGED",
                "This request belongs to a previous engagement. Start a new request.",
            )));
        }
        if input.action != "save" && !outcome.blockers.is_empty() {
            return Err(biz(blocked(&outcome.blockers)));
        }
        sqlx::query(SQL_OVERTIME_UPDATE_DETAILS)
            .bind(&details.start_local)
            .bind(&details.end_local)
            .bind(&details.timezone)
            .bind(outcome.starts_at)
            .bind(outcome.ends_at)
            .bind(details.break_minutes)
            .bind(outcome.minutes)
            .bind(&details.reason)
            .bind(&details.late_explanation)
            .bind(&details.roster_shift_id)
            .bind(id)
            .execute(&mut *connection)
            .await
            .map_err(|_| biz(unavailable()))?;
        if input.action == "save" {
            row.state.clone()
        } else {
            // Verdict steps 5 of `overtime_submit_decision` /
            // `overtime_actuals_decision` (permitted/mode/
            // engagement/blockers already gated above in TS order).
            let authorization = row.mode == "advance" && !actual;
            let steps: Vec<OvertimeFlowRouteStepFact> = if authorization {
                outcome
                    .route
                    .steps
                    .iter()
                    .filter(|step| step.stage.as_deref() == Some("department_approval"))
                    .cloned()
                    .collect()
            } else {
                outcome.route.steps.clone()
            };
            let verdict = OvertimeSubmitVerdict {
                authorization,
                phase: if authorization { "start" } else { "request" },
                next_state: if authorization {
                    "pending_authorization"
                } else {
                    "pending_verification"
                },
                steps,
            };
            let request = overtime_submission_open_request(OvertimeSubmissionOpenInput {
                key,
                actor: &flow_actor(actor),
                record_id: id,
                branch_id: row.branch_id.as_deref(),
                department_id: row.department_id.as_deref(),
                row: &row.submit_facts(),
                record_version: new_version,
                verdict: &verdict,
                now,
            });
            open.open_submission(&mut *connection, &request).await?;
            sqlx::query(SQL_OVERTIME_STAGE_SNAPSHOT)
                .bind(overtime_preview_snapshot_json(&details, &outcome))
                .bind(id)
                .bind(authorization)
                .execute(&mut *connection)
                .await
                .map_err(|_| biz(unavailable()))?;
            verdict.next_state.to_owned()
        }
    } else if input.action == "withdraw" {
        close
            .close_approvals(
                &mut *connection,
                &OvertimeCloseRequest {
                    key: key.to_owned(),
                    company_id: actor.company_id.clone(),
                    record_id: id.to_owned(),
                    user_id: actor.user_id.clone(),
                    reason: input.note.clone(),
                    expected_version: row.version,
                    now: now.get(),
                },
            )
            .await?;
        "withdrawn".to_owned()
    } else {
        let approve = !["return", "reject"].contains(&input.action.as_str());
        // Retained TS `decisionEvidence` (workflow `prepareDecision`):
        // override shape on the override arm, plain activeAuthority
        // otherwise — owner-built from the thin header actor (role
        // from the assignment row, scope from the overtime row, no
        // authority object; same thin-actor class as the ledger
        // fingerprint). `can_override` is the view eligibility the
        // workflow override guard consumes.
        let evidence_actor = ExpenseDecisionEvidenceActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            role: role.clone(),
            branch_id: row.branch_id.clone(),
            department_id: row.department_id.clone(),
            authority_entries: Vec::new(),
        };
        let evidence_json = if input.override_flag {
            override_decision_evidence_json(
                &evidence_actor,
                approve,
                current_approver_id.as_deref().unwrap_or_default(),
            )
        } else {
            plain_decision_evidence_json(&evidence_actor)
        };
        let prepared = prepare
            .prepare_decision(
                &mut *connection,
                &OvertimePrepareRequest {
                    key: key.to_owned(),
                    company_id: actor.company_id.clone(),
                    user_id: actor.user_id.clone(),
                    assignment_id: actor.assignment_id.clone(),
                    role: role.clone(),
                    record_id: id.to_owned(),
                    approve,
                    note: input.note.clone(),
                    expected_version: row.version,
                    override_decision: input.override_flag,
                    can_override,
                    evidence_json,
                    now: now.get(),
                },
            )
            .await?;
        // Retained `decision.next?.stage`: the workflow port returns
        // only final/phase, so an approving non-final decision
        // derives the stage owner-side from the advanced instance's
        // current step (the workflow advance lands there).
        let next_stage = if approve && !prepared.final_decision {
            let derived: Option<Option<String>> = sqlx::query_scalar(SQL_NEXT_STAGE)
                .bind(id)
                .bind(&actor.company_id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| biz(unavailable()))?;
            derived.flatten().or_else(|| prepared.next_stage.clone())
        } else {
            prepared.next_stage.clone()
        };
        let next_state = overtime_decision_next_state(
            &row.state,
            approve,
            prepared.final_decision,
            next_stage.as_deref(),
        );
        if next_state == "approved" {
            if !prepared.final_decision || row.actuals_snapshot.is_none() || row.ends_at > now.get()
            {
                return Err(biz(BusinessError::new(
                    FailureKind::Conflict,
                    "OVERTIME_REVIEW",
                    "Complete independent actual-hours reviews before handoff.",
                )));
            }
            let start_date = row.start_local.get(..10).unwrap_or(&row.start_local);
            let end_date = row.end_local.get(..10).unwrap_or(&row.end_local);
            let conflict_row: Option<String> = sqlx::query_scalar(SQL_TIME_CONFLICT)
                .bind(&row.company_id)
                .bind(&row.engagement_id)
                .bind(start_date)
                .bind(end_date)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| biz(unavailable()))?;
            if conflict_row.is_some() {
                return Err(biz(BusinessError::new(
                    FailureKind::Conflict,
                    "OVERTIME_RECONCILIATION",
                    "Manual overtime exists on these dates. Ask Payroll to reconcile that entry before final approval; an approved time entry cannot be overwritten.",
                )));
            }
            sqlx::query(SQL_OVERTIME_INSERT_HANDOFF)
                .bind(format!("handoff-{id}"))
                .bind(id)
                .bind(&row.company_id)
                .bind(&row.engagement_id)
                .bind(new_version)
                .bind(start_date)
                .bind(row.minutes)
                .bind(&row.timezone)
                .bind(&actor.user_id)
                .bind(now.get())
                .execute(&mut *connection)
                .await
                .map_err(|_| biz(unavailable()))?;
        }
        sqlx::query(SQL_OVERTIME_SET_NOTE)
            .bind(&input.note)
            .bind(id)
            .execute(&mut *connection)
            .await
            .map_err(|_| biz(unavailable()))?;
        next_state.to_owned()
    };
    sqlx::query(SQL_OVERTIME_SET_STATE)
        .bind(&state)
        .bind(new_version)
        .bind(now.get())
        .bind(id)
        .execute(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    if let (Some(request), Some(prepared)) = (&binding_request, &prepared_binding) {
        binding
            .apply_steps(&mut *connection, request, prepared)
            .await?;
    }
    notification
        .notify(
            &mut *connection,
            &OvertimeNotifyRequest {
                company_id: &row.company_id,
                user_id: &row.created_by,
                record_type: "overtime",
                record_id: id,
                record_version: new_version,
                message: state_label(&state),
                now: now.get(),
            },
        )
        .await?;
    // Commit key-shape gate, at the retained commit position.
    if !valid_commit_key(key) {
        return Err(biz(invalid(
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key for this action.",
        )));
    }
    let result = json!({"id": id, "state": state, "version": new_version});
    insert_ledger(
        &mut *connection,
        actor,
        &row.branch_id,
        &row.department_id,
        key,
        operation,
        id,
        new_version,
        &state,
        hash,
        &result,
        now,
    )
    .await?;
    Ok(result)
}

impl OvertimeCommandPort for PgOvertimeCreate {
    fn create<'a>(
        &'a self,
        actor: &'a OvertimeActor,
        details: &'a Value,
        key: &'a str,
    ) -> OvertimeFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let actor = actor.clone();
        let details = details.clone();
        let key = key.to_owned();
        Box::pin(async move {
            let input = preview_input(&details)?;
            let now = now()?;
            let id = format!("ot-{key}");
            let hash = request_hash(&actor, &input, &id);
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let key = key.clone();
                let id = id.clone();
                let hash = hash.clone();
                Box::pin(async move {
                    if let Some(result) =
                        replay_receipt(&mut *connection, &actor, "overtime.create", &id, &key, &hash)
                            .await?
                    {
                        return Ok(result);
                    }
                    let staff = read_staff(&mut *connection, &actor, now).await?;
                    let zone: Option<i32> =
                        sqlx::query_scalar("SELECT 1 FROM pg_timezone_names WHERE name=$1")
                            .bind(&input.timezone)
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| biz(unavailable()))?;
                    if zone.is_none() {
                        return Err(biz(time_invalid()));
                    }
                    let outcome = PgOvertimeFlowFacts
                        .overtime_preview(
                            &mut *connection,
                            &flow_actor(&actor),
                            &staff.preview,
                            &input,
                            false,
                            None,
                            now,
                        )
                        .await?;
                    // Blockers do not gate create (retained
                    // `applyCreate` never checks them); only thrown
                    // errors above abort. The setup re-read supplies
                    // the insert binds.
                    let staff = read_staff(&mut *connection, &actor, now).await?;
                    // Commit key-shape gate, at the retained commit
                    // position: after preview/setup, before any write.
                    if !valid_commit_key(&key) {
                        return Err(biz(invalid(
                            "COMMAND_KEY_REQUIRED",
                            "Use a valid Idempotency-Key for this action.",
                        )));
                    }
                    sqlx::query(SQL_OVERTIME_INSERT)
                        .bind(&id)
                        .bind(&actor.company_id)
                        .bind(&staff.preview.engagement_id)
                        .bind(&staff.person_id)
                        .bind(&staff.branch_id)
                        .bind(&staff.department_id)
                        .bind(&actor.user_id)
                        .bind(&input.mode)
                        .bind(&input.timezone)
                        .bind(&input.start_local)
                        .bind(&input.end_local)
                        .bind(outcome.starts_at)
                        .bind(outcome.ends_at)
                        .bind(input.break_minutes)
                        .bind(outcome.minutes)
                        .bind(&input.reason)
                        .bind(&input.late_explanation)
                        .bind(&input.roster_shift_id)
                        .bind(now.get())
                        .bind(now.get())
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let result: Value =
                        serde_json::from_str(&result_json(&id)).map_err(|_| biz(unavailable()))?;
                    insert_ledger(
                        &mut *connection,
                        &actor,
                        &staff.branch_id,
                        &staff.department_id,
                        &key,
                        "overtime.create",
                        &id,
                        1,
                        "draft",
                        &hash,
                        &result,
                        now,
                    )
                    .await?;
                    Ok(result)
                })
            })
            .await
            .map_err(map_err)
        })
    }

    fn command<'a>(
        &'a self,
        actor: &'a OvertimeActor,
        id: &'a str,
        body: &'a Value,
        key: &'a str,
    ) -> OvertimeFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let actor = actor.clone();
        let id = id.to_owned();
        let body = body.clone();
        let key = key.to_owned();
        let open = self.open.clone();
        let prepare = self.prepare.clone();
        let close = self.close.clone();
        let binding = self.binding.clone();
        let notification = self.notification.clone();
        Box::pin(async move {
            let input = parse_command(&body)?;
            let now = now()?;
            let operation = format!("overtime.{}", input.action);
            let hash = command_request_hash(&actor, &operation, &id, &command_input_json(&input));
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let id = id.clone();
                let input = input.clone();
                let operation = operation.clone();
                let key = key.clone();
                let hash = hash.clone();
                let open = open.clone();
                let prepare = prepare.clone();
                let close = close.clone();
                let binding = binding.clone();
                let notification = notification.clone();
                Box::pin(async move {
                    run_command(
                        &mut *connection,
                        &actor,
                        &id,
                        &input,
                        &operation,
                        &key,
                        &hash,
                        now,
                        &open,
                        &prepare,
                        &close,
                        &binding,
                        &notification,
                    )
                    .await
                })
            })
            .await
            .map_err(map_err)
        })
    }

    fn eligibility<'a>(
        &'a self,
        actor: &'a OvertimeActor,
        body: &'a Value,
        key: &'a str,
    ) -> OvertimeFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let actor = actor.clone();
        let body = body.clone();
        let key = key.to_owned();
        let authority = self.authority.clone();
        Box::pin(async move {
            // Retained order: schema parse first (route-level
            // `valid_eligibility` already bounded the body; this
            // re-mapping fails closed on any mistype), then the
            // transaction whose first read is replay.
            let input = eligibility_input(&body)?;
            let now = now()?;
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let key = key.clone();
                let authority = authority.clone();
                Box::pin(async move {
                    run_eligibility(
                        &mut *connection,
                        authority.as_ref(),
                        &actor,
                        &input,
                        &key,
                        now,
                    )
                    .await
                })
            })
            .await
            .map_err(map_err)
        })
    }
}

#[cfg(test)]
#[path = "../../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, PoolLimits, connect_pool_lazy, load_migrations,
        migrate_database,
    };
    use serde_json::json;
    use std::str::FromStr;

    fn actor() -> OvertimeActor {
        OvertimeActor {
            company_id: "company".into(),
            user_id: "requester-user".into(),
            assignment_id: "a-req".into(),
            permissions: Vec::new(),
        }
    }

    fn details() -> Value {
        json!({
            "mode": "advance",
            "startLocal": "2999-02-01T09:00",
            "endLocal": "2999-02-01T11:00",
            "timezone": "UTC",
            "breakMinutes": 30,
            "reason": " Release work ",
            "lateExplanation": " ",
            "rosterShiftId": null
        })
    }

    #[test]
    fn create_input_reuses_preview_mapping() {
        let mut body = details();
        body.as_object_mut().unwrap().remove("breakMinutes");
        body.as_object_mut().unwrap().remove("lateExplanation");
        let input = preview_input(&body).unwrap();
        assert_eq!(input.break_minutes, 0);
        assert_eq!(input.late_explanation, "");
        assert_eq!(input.reason, "Release work");
        assert_eq!(input.roster_shift_id, None);
    }

    #[test]
    fn fingerprint_uses_schema_ordered_input() {
        // Raw body key order must not affect the parsed input or hash.
        let shuffled = json!({
            "rosterShiftId": null,
            "reason": " Release work ",
            "timezone": "UTC",
            "endLocal": "2999-02-01T11:00",
            "breakMinutes": 30,
            "mode": "advance",
            "lateExplanation": " ",
            "startLocal": "2999-02-01T09:00"
        });
        let input = preview_input(&shuffled).unwrap();
        assert_eq!(
            parsed_input_json(&input),
            "{\"mode\":\"advance\",\"startLocal\":\"2999-02-01T09:00\",\"endLocal\":\"2999-02-01T11:00\",\"timezone\":\"UTC\",\"breakMinutes\":30,\"reason\":\"Release work\",\"lateExplanation\":\"\",\"rosterShiftId\":null}"
        );
        assert_eq!(format!("ot-{}", "create-key-0001"), "ot-create-key-0001");
        let payload = fingerprint_payload(&actor(), &input, "ot-create-key-0001");
        assert_eq!(
            payload,
            "{\"actor\":\"requester-user\",\"assignment\":\"a-req\",\"role\":\"\",\"authority\":null,\"company\":\"company\",\"branch\":null,\"department\":null,\"operation\":\"overtime.create\",\"recordId\":\"ot-create-key-0001\",\"input\":{\"mode\":\"advance\",\"startLocal\":\"2999-02-01T09:00\",\"endLocal\":\"2999-02-01T11:00\",\"timezone\":\"UTC\",\"breakMinutes\":30,\"reason\":\"Release work\",\"lateExplanation\":\"\",\"rosterShiftId\":null}}"
        );
        assert_eq!(
            request_hash(&actor(), &input, "ot-create-key-0001"),
            sha256_hex(&payload)
        );
    }

    #[test]
    fn commit_key_shape_gate() {
        assert!(valid_commit_key("create-key-0001"));
        assert!(valid_commit_key("Ab3:_.-xyz"));
        assert!(!valid_commit_key("short"));
        assert!(!valid_commit_key("has space in key"));
        assert!(!valid_commit_key("slash/key-0001"));
        assert!(!valid_commit_key(&"a".repeat(181)));
    }

    #[tokio::test]
    async fn eligibility_and_command_parse_gate_before_any_port_touch() {
        let options = sqlx::postgres::PgConnectOptions::from_str(
            "postgres://erpx_test_admin@127.0.0.1:5432/postgres",
        )
        .unwrap();
        let config =
            erpx_platform_runtime_server::public::postgres::DatabaseConfig::from_options(options)
                .unwrap();
        let pool = connect_pool_lazy(&config, PoolLimits::default()).unwrap();
        let port = PgOvertimeCreate::new(pool);
        let who = actor();
        // Slice D: eligibility parses before any database or
        // authority-port touch, exactly as retained (zod parse
        // precedes the transaction). A valid body against the
        // default fail-closed authority is covered owner-side in
        // `eligibility` (503 `..._AUTHORITY_UNAVAILABLE` after
        // replay); composition binds the real Pg authority.
        let error = port
            .eligibility(&who, &json!({}), "create-key-0001")
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "VALIDATION_FAILED");
        assert_eq!(error.message, "Invalid overtime eligibility.");
        // Command bodies missing the retained schema fields fail at
        // the owner-local parse, before any database or port touch.
        let error = port
            .command(
                &who,
                "ot-1",
                &json!({"action": "submit"}),
                "create-key-0001",
            )
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "VALIDATION_FAILED");
    }

    #[test]
    fn command_parse_defaults_and_fingerprint_order() {
        let input = parse_command(&json!({
            "action": "withdraw",
            "expectedVersion": 3,
            "note": "  Changed mind  "
        }))
        .unwrap();
        assert_eq!(input.action, "withdraw");
        assert_eq!(input.expected_version, 3);
        assert_eq!(input.note, "Changed mind");
        assert!(!input.override_flag);
        assert!(input.attachment_ids.is_empty());
        assert!(input.details.is_none());
        assert_eq!(
            command_input_json(&input),
            "{\"action\":\"withdraw\",\"expectedVersion\":3,\"note\":\"Changed mind\",\"override\":false,\"attachmentSetIds\":[]}"
        );
        let payload = command_fingerprint_payload(
            &actor(),
            "overtime.withdraw",
            "ot-1",
            &command_input_json(&input),
        );
        assert_eq!(
            payload,
            "{\"actor\":\"requester-user\",\"assignment\":\"a-req\",\"role\":\"\",\"authority\":null,\"company\":\"company\",\"branch\":null,\"department\":null,\"operation\":\"overtime.withdraw\",\"recordId\":\"ot-1\",\"input\":{\"action\":\"withdraw\",\"expectedVersion\":3,\"note\":\"Changed mind\",\"override\":false,\"attachmentSetIds\":[]}}"
        );
        let with_details = parse_command(&json!({
            "action": "save",
            "expectedVersion": 1,
            "details": details()
        }))
        .unwrap();
        assert_eq!(
            command_input_json(&with_details),
            "{\"action\":\"save\",\"expectedVersion\":1,\"details\":{\"mode\":\"advance\",\"startLocal\":\"2999-02-01T09:00\",\"endLocal\":\"2999-02-01T11:00\",\"timezone\":\"UTC\",\"breakMinutes\":30,\"reason\":\"Release work\",\"lateExplanation\":\"\",\"rosterShiftId\":null},\"note\":\"\",\"override\":false,\"attachmentSetIds\":[]}"
        );
        assert!(parse_command(&json!({"action": "submit", "expectedVersion": 0})).is_ok());
        assert!(parse_command(&json!({"action": "submit"})).is_err());
        assert!(
            parse_command(&json!({"action": "submit", "expectedVersion": 1, "note": 7})).is_err()
        );
    }

    #[test]
    fn permitted_actions_and_labels_match_the_retained_read() {
        assert_eq!(
            permitted_actions("draft", true, false),
            vec!["save", "submit", "withdraw"]
        );
        assert_eq!(
            permitted_actions("rejected", true, false),
            vec!["save", "submit", "withdraw"]
        );
        assert_eq!(
            permitted_actions("authorized", true, false),
            vec!["save", "actuals", "withdraw"]
        );
        assert_eq!(
            permitted_actions("returned", true, false),
            vec!["save", "actuals", "withdraw"]
        );
        assert_eq!(
            permitted_actions("withdrawn", true, false),
            Vec::<&str>::new()
        );
        assert_eq!(
            permitted_actions("approved", true, false),
            Vec::<&str>::new()
        );
        assert_eq!(
            permitted_actions("pending_authorization", false, true),
            vec!["authorize", "reject"]
        );
        assert_eq!(
            permitted_actions("pending_verification", false, true),
            vec!["verify", "return"]
        );
        assert_eq!(
            permitted_actions("pending_hr", false, true),
            vec!["approve", "return"]
        );
        assert_eq!(
            permitted_actions("pending_hr", false, false),
            Vec::<&str>::new()
        );
        assert_eq!(
            override_permitted("pending_hr", true),
            vec!["approve", "return"]
        );
        assert_eq!(override_permitted("pending_hr", false), Vec::<&str>::new());
        assert_eq!(override_permitted("draft", true), Vec::<&str>::new());
        assert_eq!(
            state_label("pending_authorization"),
            "Manager authorization"
        );
        assert_eq!(state_label("approved"), "Approved · payroll handoff ready");
        assert_eq!(state_label("withdrawn"), "Withdrawn");
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('branch-1','branch','main','Main branch','company','branch-1'),\
             ('dept-a','department','dept-a','Department A','company','branch-1');\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','plain-role','Plain',true,1,'active'),\
             ('*','hr-role','HR',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','plain-role',1,'[]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0),\
             ('*','hr-role',1,'[\"workflow.hr_admin\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-head','head-user','company','Head User','TH','active',1,'fixture',0,0),\
             ('p-hr','hr-user','company','HR User','TH','active',1,'fixture',0,0),\
             ('p-req','requester-user','company','Requester User','TH','active',1,'fixture',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,level_id,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-head','p-head','company','branch-1','dept-a','employee','salaried','active','2000-01-01','2999-12-31',NULL,NULL,'Staff','THB',1,'fixture',0,0),\
             ('e-hr','p-hr','company','branch-1','dept-a','employee','salaried','active','2000-01-01','2999-12-31','p-head',NULL,'Staff','THB',1,'fixture',0,0),\
             ('e-req','p-req','company','branch-1','dept-a','employee','salaried','active','2000-01-01','2999-12-31','p-head',NULL,'Staff','THB',1,'fixture',0,0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-head','head-user','plain-role','[]','company','branch-1',0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-hr','hr-user','hr-role','[]','company','branch-1',0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-req','requester-user','plain-role','[]','company','branch-1',0,9000000000000,NULL,1,'branch','branch-1',NULL,'manual',NULL);\
             INSERT INTO authority_seats(company_id,kind,scope_id,person_id,effective_at) VALUES \
             ('company','head','dept-a','p-head',0),\
             ('company','hr','company','p-hr',0),\
             ('company','ceo','company','p-head',0) ON CONFLICT (company_id,kind,scope_id) DO UPDATE SET person_id=EXCLUDED.person_id,effective_at=EXCLUDED.effective_at;\
             INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES \
             ('company','head-user','local:head-user','p-head','active','local',1),\
             ('company','hr-user','local:hr-user','p-hr','active','local',1),\
             ('company','requester-user','local:requester-user','p-req','active','local',1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    async fn count(pool: &DatabasePool, sql: String) -> i64 {
        // Test-only counts over fixed literal fragments and the
        // closed key/id constants above.
        sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql))
            .fetch_one(pool.raw())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn create_clean_replay_and_blocked_draft() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let port = PgOvertimeCreate::new(pool.clone());
            let who = actor();
            let body = details();
            let key = "create-key-0001";
            let id = "ot-create-key-0001";

            // Happy path: draft row + receipt/audit/outbox ledger.
            let result = port.create(&who, &body, key).await.unwrap();
            assert_eq!(result, json!({"id": id, "version": 1, "state": "draft"}));
            let row = sqlx::query(
                "SELECT company_id,engagement_id,person_id,branch_id,department_id,created_by,mode,timezone,start_local,end_local,starts_at,ends_at,break_minutes,minutes,reason,late_explanation,roster_shift_id,state,version,created_at,updated_at FROM overtime_requests WHERE id=$1",
            )
            .bind(id)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(row.try_get::<String, _>("company_id").unwrap(), "company");
            assert_eq!(row.try_get::<String, _>("engagement_id").unwrap(), "e-req");
            assert_eq!(row.try_get::<String, _>("person_id").unwrap(), "p-req");
            assert_eq!(row.try_get::<String, _>("branch_id").unwrap(), "branch-1");
            assert_eq!(row.try_get::<String, _>("department_id").unwrap(), "dept-a");
            assert_eq!(row.try_get::<String, _>("created_by").unwrap(), "requester-user");
            assert_eq!(row.try_get::<String, _>("mode").unwrap(), "advance");
            assert_eq!(row.try_get::<String, _>("timezone").unwrap(), "UTC");
            assert_eq!(row.try_get::<String, _>("start_local").unwrap(), "2999-02-01T09:00");
            assert_eq!(row.try_get::<String, _>("end_local").unwrap(), "2999-02-01T11:00");
            assert_eq!(row.try_get::<i64, _>("starts_at").unwrap(), 32474854800000);
            assert_eq!(row.try_get::<i64, _>("ends_at").unwrap(), 32474862000000);
            assert_eq!(row.try_get::<i32, _>("break_minutes").unwrap(), 30);
            assert_eq!(row.try_get::<i32, _>("minutes").unwrap(), 90);
            assert_eq!(row.try_get::<String, _>("reason").unwrap(), "Release work");
            assert_eq!(row.try_get::<String, _>("late_explanation").unwrap(), "");
            assert_eq!(row.try_get::<Option<String>, _>("roster_shift_id").unwrap(), None);
            assert_eq!(row.try_get::<String, _>("state").unwrap(), "draft");
            assert_eq!(row.try_get::<i32, _>("version").unwrap(), 1);
            let created_at = row.try_get::<i64, _>("created_at").unwrap();
            assert_eq!(created_at, row.try_get::<i64, _>("updated_at").unwrap());

            let receipt = sqlx::query(
                "SELECT operation,actor_id,record_id,result_json FROM command_receipts WHERE command_id=$1",
            )
            .bind(key)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(receipt.try_get::<String, _>("operation").unwrap(), "overtime.create");
            assert_eq!(receipt.try_get::<String, _>("actor_id").unwrap(), "requester-user");
            assert_eq!(receipt.try_get::<String, _>("record_id").unwrap(), id);
            let stored: Value = serde_json::from_str(&receipt.try_get::<String, _>("result_json").unwrap()).unwrap();
            assert_eq!(stored, result);
            assert_eq!(count(&pool, format!("SELECT count(*) FROM audit_events WHERE command_id='{key}'")).await, 1);
            assert_eq!(count(&pool, format!("SELECT count(*) FROM outbox_events WHERE command_id='{key}'")).await, 1);

            // Replay: same result, no new row/receipt, stamps unchanged.
            let replay = port.create(&who, &body, key).await.unwrap();
            assert_eq!(replay, result);
            assert_eq!(count(&pool, format!("SELECT count(*) FROM overtime_requests WHERE id='{id}'")).await, 1);
            assert_eq!(count(&pool, format!("SELECT count(*) FROM command_receipts WHERE command_id='{key}'")).await, 1);
            let again: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT created_at FROM overtime_requests WHERE id='{id}'")))
                .fetch_one(pool.raw())
                .await
                .unwrap();
            assert_eq!(again, created_at);

            // Same key, different input: retained conflict wording.
            let mut changed = body.clone();
            changed["reason"] = json!("Other work");
            let error = port.create(&who, &changed, key).await.unwrap_err();
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
            assert_eq!(error.message, "This command key belongs to a different request.");
            assert_eq!(count(&pool, format!("SELECT count(*) FROM overtime_requests WHERE id='{id}'")).await, 1);

            // Replay precedes staff reads: with the requester
            // assignment gone, the prior result still returns.
            sqlx::raw_sql("DELETE FROM assignments WHERE id='a-req'")
                .execute(pool.raw())
                .await
                .unwrap();
            let replay = port.create(&who, &body, key).await.unwrap();
            assert_eq!(replay, result);
            sqlx::raw_sql(
                "INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES ('a-req','requester-user','plain-role','[]','company','branch-1',0,9000000000000,NULL,1,'branch','branch-1',NULL,'manual',NULL)",
            )
            .execute(pool.raw())
            .await
            .unwrap();

            // Preview blockers do not block the draft insert.
            sqlx::raw_sql(
                "INSERT INTO overtime_eligibility(company_id,engagement_id,eligible,reason,updated_by,updated_at,version) VALUES ('company','e-req',false,'x','system',0,1)",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let blocked_key = "create-key-blocked";
            let blocked = port.create(&who, &body, blocked_key).await.unwrap();
            assert_eq!(blocked, json!({"id": "ot-create-key-blocked", "version": 1, "state": "draft"}));

            // Bad commit key shape fails at the commit gate, no rows.
            let error = port.create(&who, &body, "short").await.unwrap_err();
            assert_eq!(error.code, "COMMAND_KEY_REQUIRED");
            assert_eq!(error.message, "Use a valid Idempotency-Key for this action.");
            assert_eq!(count(&pool, "SELECT count(*) FROM overtime_requests WHERE id='ot-short'".to_owned()).await, 0);

            // Nonexistent timezone rolls back row and receipt.
            let mut bad_time = body.clone();
            bad_time["timezone"] = json!("Nowhere/Nope");
            let time_key = "create-key-badtime";
            let error = port.create(&who, &bad_time, time_key).await.unwrap_err();
            assert_eq!(error.code, "OVERTIME_TIME");
            assert_eq!(count(&pool, format!("SELECT count(*) FROM overtime_requests WHERE id='ot-{time_key}'")).await, 0);
            assert_eq!(count(&pool, format!("SELECT count(*) FROM command_receipts WHERE command_id='{time_key}'")).await, 0);

            // Unknown user hits the active-staff gate.
            let ghost = OvertimeActor {
                user_id: "ghost-user".into(),
                ..actor()
            };
            let error = port.create(&ghost, &body, "create-key-ghost").await.unwrap_err();
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "STAFF_LINK_REQUIRED");
            assert_eq!(
                error.message,
                "An active employee or contractor engagement and account are required in this company."
            );
        })
        .await;
    }

    async fn seed_receipt(
        pool: &DatabasePool,
        key: &str,
        operation: &str,
        actor_id: &str,
        assignment_id: &str,
        company_id: &str,
        hash: &str,
        record_id: &str,
    ) {
        let authority = format!(
            "{{\"role\":\"\",\"assignmentId\":\"{assignment_id}\",\"companyId\":\"{company_id}\",\"branchId\":null,\"departmentId\":null,\"userId\":\"{actor_id}\"}}"
        );
        let result = json!({"id": record_id, "version": 1, "state": "draft"}).to_string();
        sqlx::query(
            "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(key)
        .bind(operation)
        .bind(actor_id)
        .bind(hash)
        .bind(record_id)
        .bind(result)
        .bind(0_i64)
        .bind(authority)
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn replay_requires_persisted_receipt_context() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let port = PgOvertimeCreate::new(pool.clone());
            let who = actor();
            let body = details();
            let key = "replay-context-001";
            let id = "ot-replay-context-001";
            let hash = request_hash(&who, &preview_input(&body).unwrap(), &id);
            seed_receipt(
                &pool, key, "overtime.create", "other-user", "a-other", "company", &hash, &id,
            )
            .await;
            let error = port.create(&who, &body, key).await.unwrap_err();
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
            assert_eq!(error.message, "This command key belongs to a different request.");
            assert_eq!(count(&pool, format!("SELECT count(*) FROM overtime_requests WHERE id='{id}'")).await, 0);
            let op_key = "replay-context-002";
            let op_id = "ot-replay-context-002";
            let op_hash = request_hash(&who, &preview_input(&body).unwrap(), &op_id);
            seed_receipt(
                &pool, op_key, "overtime.save", "requester-user", "a-req", "other-company",
                &op_hash, &op_id,
            )
            .await;
            let error = port.create(&who, &body, op_key).await.unwrap_err();
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
            let cmd_key = "replay-context-003";
            let save_body = json!({"action": "save", "expectedVersion": 1, "details": details()});
            let cmd_input = parse_command(&save_body).unwrap();
            let cmd_hash = command_request_hash(
                &who,
                "overtime.save",
                "ot-save",
                &command_input_json(&cmd_input),
            );
            seed_receipt(
                &pool, cmd_key, "overtime.save", "other-user", "a-other", "company", &cmd_hash,
                "ot-save",
            )
            .await;
            let error = port.command(&who, "ot-save", &save_body, cmd_key).await.unwrap_err();
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
        })
        .await;
    }

    #[derive(Clone, Default)]
    struct FakeOpen(
        std::sync::Arc<
            std::sync::Mutex<
                Vec<crate::adapters::overtime_flow_facts::OvertimeSubmissionOpenRequest>,
            >,
        >,
    );

    impl OvertimeApprovalOpenPort for FakeOpen {
        fn open_submission<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            request: &'a crate::adapters::overtime_flow_facts::OvertimeSubmissionOpenRequest,
        ) -> PgWorkFuture<'a, String, BusinessError> {
            self.0.lock().unwrap().push(request.clone());
            Box::pin(async move { Ok("approval-fake".to_owned()) })
        }
    }

    #[derive(Clone, Default)]
    struct FakePrepare(std::sync::Arc<std::sync::Mutex<Vec<OvertimePrepareRequest>>>);

    impl OvertimeApprovalPreparePort for FakePrepare {
        fn prepare_decision<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            request: &'a OvertimePrepareRequest,
        ) -> PgWorkFuture<
            'a,
            crate::adapters::overtime_flow_facts::OvertimePrepareOutcome,
            BusinessError,
        > {
            self.0.lock().unwrap().push(request.clone());
            Box::pin(async move {
                Ok(
                    crate::adapters::overtime_flow_facts::OvertimePrepareOutcome {
                        final_decision: true,
                        next_stage: None,
                        phase: "request".to_owned(),
                    },
                )
            })
        }
    }

    #[derive(Clone, Default)]
    struct FakeClose(std::sync::Arc<std::sync::Mutex<Vec<OvertimeCloseRequest>>>);

    impl OvertimeApprovalClosePort for FakeClose {
        fn close_approvals<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            request: &'a OvertimeCloseRequest,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            self.0.lock().unwrap().push(request.clone());
            Box::pin(async move { Ok(()) })
        }
    }

    #[derive(Clone, Default)]
    struct FakeBinding(std::sync::Arc<std::sync::Mutex<Vec<OvertimeBindingRequest>>>);

    impl OvertimeAttachmentBindingPort for FakeBinding {
        fn prepare<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            request: &'a OvertimeBindingRequest,
        ) -> PgWorkFuture<'a, OvertimePreparedBinding, BusinessError> {
            self.0.lock().unwrap().push(request.clone());
            Box::pin(async move {
                Ok(OvertimePreparedBinding {
                    step_statements: Vec::new(),
                })
            })
        }

        fn apply_steps<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _request: &'a OvertimeBindingRequest,
            _prepared: &'a OvertimePreparedBinding,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move { Ok(()) })
        }
    }

    #[derive(Clone, Default)]
    struct FakeNotify(std::sync::Arc<std::sync::Mutex<Vec<(String, String, i64, String)>>>);

    impl OvertimeNotificationPort for FakeNotify {
        fn notify<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            request: &'a OvertimeNotifyRequest<'a>,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            self.0.lock().unwrap().push((
                request.company_id.to_owned(),
                request.user_id.to_owned(),
                request.record_version,
                request.message.to_owned(),
            ));
            Box::pin(async move { Ok(()) })
        }
    }

    #[tokio::test]
    async fn command_transitions_replay_and_gates() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            sqlx::raw_sql(
                "INSERT INTO overtime_requests(id,company_id,engagement_id,person_id,branch_id,department_id,created_by,mode,state,timezone,start_local,end_local,starts_at,ends_at,break_minutes,minutes,reason,version,created_at,updated_at) VALUES \
                 ('ot-save','company','e-req','p-req','branch-1','dept-a','requester-user','advance','draft','UTC','2999-02-01T09:00','2999-02-01T11:00',32474854800000,32474862000000,30,90,'Release work',1,0,0),\
                 ('ot-attach','company','e-req','p-req','branch-1','dept-a','requester-user','advance','draft','UTC','2999-02-01T09:00','2999-02-01T11:00',32474854800000,32474862000000,30,90,'Release work',1,0,0),\
                 ('ot-decide','company','e-req','p-req','branch-1','dept-a','requester-user','retrospective','pending_verification','UTC','2020-02-01T09:00','2020-02-01T11:00',1580547600000,1580554800000,0,120,'Release work',1,0,0);\
                 UPDATE overtime_requests SET actuals_snapshot='{}'::jsonb WHERE id='ot-decide';\
                 INSERT INTO approval_instances(id,company_id,branch_id,department_id,record_type,record_id,phase,cycle,requester_user_id,assignee_user_id,state,current_step,blocked_reason,version,created_at,updated_at) VALUES \
                 ('inst-decide','company','branch-1','dept-a','overtime','ot-decide','request',1,'requester-user',NULL,'pending',0,NULL,1,0,0);\
                 INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state,approver_pool_json,required_role,stage,route_snapshot_json) VALUES \
                 ('step-decide','inst-decide',0,'head-user','department','pending',NULL,NULL,'department_approval','{}');\
                 INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES ('*','manager-role','Manager',true,1,'active');\
                 INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES ('*','manager-role',1,'[\"workflow.people_manager\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
                 INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES ('a-head-mgr','head-user','manager-role','[]','company','branch-1',0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL)",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let open = FakeOpen::default();
            let prepare = FakePrepare::default();
            let close = FakeClose::default();
            let binding = FakeBinding::default();
            let notify = FakeNotify::default();
            let port = PgOvertimeCreate::with_ports(
                pool.clone(),
                Arc::new(open.clone()),
                Arc::new(prepare.clone()),
                Arc::new(close.clone()),
                Arc::new(binding.clone()),
                Arc::new(notify.clone()),
            );
            let who = actor();
            let save_body = json!({"action": "save", "expectedVersion": 1, "details": details()});

            // save: details update + version bump, state stays draft.
            let saved = port.command(&who, "ot-save", &save_body, "cmd-save-key-001").await.unwrap();
            assert_eq!(saved, json!({"id": "ot-save", "state": "draft", "version": 2}));
            assert_eq!(count(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='cmd-save-key-001' AND operation='overtime.save' AND record_id='ot-save'".to_owned()).await, 1);
            assert_eq!(count(&pool, "SELECT count(*) FROM audit_events WHERE command_id='cmd-save-key-001'".to_owned()).await, 1);
            assert_eq!(count(&pool, "SELECT count(*) FROM outbox_events WHERE command_id='cmd-save-key-001'".to_owned()).await, 1);
            assert_eq!(
                notify.0.lock().unwrap().last().cloned(),
                Some(("company".to_owned(), "requester-user".to_owned(), 2, "Draft".to_owned()))
            );

            // Replay: same result, no version move, one receipt.
            let replay = port.command(&who, "ot-save", &save_body, "cmd-save-key-001").await.unwrap();
            assert_eq!(replay, saved);
            assert_eq!(count(&pool, "SELECT count(*) FROM overtime_requests WHERE id='ot-save' AND version=2".to_owned()).await, 1);
            assert_eq!(count(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='cmd-save-key-001'".to_owned()).await, 1);

            // submit (advance, draft): authorization opens phase
            // `start` with department steps only; planned snapshot.
            let submitted = port
                .command(&who, "ot-save", &json!({"action": "submit", "expectedVersion": 2, "details": details()}), "cmd-submit-0001")
                .await
                .unwrap();
            assert_eq!(submitted, json!({"id": "ot-save", "state": "pending_authorization", "version": 3}));
            {
                let opened = open.0.lock().unwrap();
                assert_eq!(opened.len(), 1);
                assert_eq!(opened[0].phase, "start");
                assert_eq!(opened[0].record_version, 3);
                assert_eq!(opened[0].requester_user_id, "requester-user");
                assert!(!opened[0].steps.is_empty());
                assert!(opened[0].steps.iter().all(|step| step.stage.as_deref() == Some("department_approval")));
            }
            assert_eq!(count(&pool, "SELECT count(*) FROM overtime_requests WHERE id='ot-save' AND planned_snapshot IS NOT NULL AND actuals_snapshot IS NULL".to_owned()).await, 1);

            // withdraw: close port with trimmed note, then withdrawn.
            let withdrawn = port
                .command(&who, "ot-save", &json!({"action": "withdraw", "expectedVersion": 3, "note": "  Changed mind  "}), "cmd-withdraw-01")
                .await
                .unwrap();
            assert_eq!(withdrawn, json!({"id": "ot-save", "state": "withdrawn", "version": 4}));
            {
                let closed = close.0.lock().unwrap();
                assert_eq!(closed.len(), 1);
                assert_eq!(closed[0].reason, "Changed mind");
                assert_eq!(closed[0].expected_version, 3);
                assert_eq!(closed[0].user_id, "requester-user");
            }

            // Stale version precedes the permitted gate.
            let error = port
                .command(&who, "ot-save", &json!({"action": "withdraw", "expectedVersion": 1}), "cmd-stale-0001")
                .await
                .unwrap_err();
            assert_eq!(error.code, "STALE_VERSION");

            // Terminal row: approve is not permitted for the owner.
            let error = port
                .command(&who, "ot-save", &json!({"action": "approve", "expectedVersion": 4}), "cmd-approve-01")
                .await
                .unwrap_err();
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "OVERTIME_ACTION");

            // Unknown id: retained getOvertime 404 wording.
            let error = port
                .command(&who, "ot-absent", &json!({"action": "save", "expectedVersion": 1}), "cmd-absent-001")
                .await
                .unwrap_err();
            assert_eq!(error.code, "NOT_FOUND");
            assert_eq!(error.message, "Overtime request not found.");

            // Override resolution reads the record without the
            // visibility filter: a stranger reaches the permitted
            // gate (no override grant) instead of the 404.
            let ghost = OvertimeActor {
                user_id: "ghost-user".into(),
                assignment_id: "a-ghost".into(),
                ..actor()
            };
            let error = port
                .command(&ghost, "ot-save", &json!({"action": "save", "expectedVersion": 4, "override": true}), "cmd-ghost-ovr-1")
                .await
                .unwrap_err();
            assert_eq!(error.code, "OVERTIME_ACTION");

            // Attachments on a non-evidence action fail the
            // purpose gate before any set read.
            let error = port
                .command(&who, "ot-attach", &json!({"action": "withdraw", "expectedVersion": 1, "attachmentSetIds": ["set-1"]}), "cmd-attach-001")
                .await
                .unwrap_err();
            assert_eq!(error.kind, FailureKind::InvalidInput);
            assert_eq!(error.code, "OVERTIME_ATTACHMENT_ACTION");

            // Bad commit-key shape fails at the commit gate and
            // rolls the save back.
            let error = port
                .command(&who, "ot-attach", &json!({"action": "save", "expectedVersion": 1}), "short")
                .await
                .unwrap_err();
            assert_eq!(error.code, "COMMAND_KEY_REQUIRED");
            assert_eq!(count(&pool, "SELECT count(*) FROM overtime_requests WHERE id='ot-attach' AND version=1".to_owned()).await, 1);
            assert_eq!(count(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='short'".to_owned()).await, 0);

            // Decide: final approval writes the handoff and note.
            let head = OvertimeActor {
                user_id: "head-user".into(),
                assignment_id: "a-head-mgr".into(),
                permissions: vec!["workflow.people_manager".to_owned()],
                ..actor()
            };
            let approved = port
                .command(&head, "ot-decide", &json!({"action": "verify", "expectedVersion": 1, "note": "Verified"}), "cmd-decide-0001")
                .await
                .unwrap();
            assert_eq!(approved, json!({"id": "ot-decide", "state": "approved", "version": 2}));
            {
                let prepared = prepare.0.lock().unwrap();
                assert_eq!(prepared.len(), 1);
                assert!(prepared[0].approve);
                assert_eq!(prepared[0].expected_version, 1);
                assert!(!prepared[0].can_override);
                assert_eq!(
                    prepared[0].evidence_json,
                    "{\"activeAuthority\":{\"role\":\"manager-role\",\"assignmentId\":\"a-head-mgr\",\"companyId\":\"company\",\"branchId\":\"branch-1\",\"departmentId\":\"dept-a\"}}"
                );
            }
            assert_eq!(count(&pool, "SELECT count(*) FROM overtime_payroll_handoffs WHERE id='handoff-ot-decide' AND request_version=2".to_owned()).await, 1);
            let note: String = sqlx::query_scalar(sqlx::AssertSqlSafe("SELECT decision_note FROM overtime_requests WHERE id='ot-decide'".to_owned()))
                .fetch_one(pool.raw())
                .await
                .unwrap();
            assert_eq!(note, "Verified");
            assert_eq!(
                notify.0.lock().unwrap().last().cloned(),
                Some(("company".to_owned(), "requester-user".to_owned(), 2, "Approved · payroll handoff ready".to_owned()))
            );
        })
        .await;
    }
}
