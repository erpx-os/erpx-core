//! Native Finance due-draft schedule command.
//!
//! This mirrors the retained TypeScript schedule path in
//! `modules/finance/server/src/adapters/finance-due-drafts.ts`
//! (`commitSchedule` via `createFinanceDueDrafts(...).scheduleFinanceDraft`):
//! a Holding Finance assignment schedules one Company draft from the current
//! active source edition, keyed idempotently by the caller idempotency key.
//!
//! The adapter runs on the caller-owned serializable connection and writes
//! the draft row plus the command receipt, audit event and outbox event in
//! that same unit. It never opens a pool, commits, retries or mints
//! authority: the composition supplies the authorized Holding actor and
//! enforces the purchase capability named by
//! [`crate::domain::due_draft_schedule::DueDraftKind::capability`].
//!
//! Faithful-mirror notes (documented, not silent): the TypeScript
//! `requirePermission` JWT-static half of the read is subsumed by the
//! composition-supplied actor; the database-current half (the delegated
//! assignment row) is rechecked here exactly like
//! `financeDelegatedAssignment`. The input hash is sha256 over the
//! canonical JSON payload; key order follows serde (sorted), while the
//! TypeScript hash follows zod schema order, so hashes are stable within
//! each path but not byte-identical across them. Replay identity is the
//! caller idempotency key in both paths.
use crate::domain::due_draft_schedule::{
    DueDraftKind, DueDraftScheduleInput, ScheduleRefusal, check_decision_state, holding_required,
    resolve_expected_version, schedule_changed, source_mismatch, validate_decision,
    validate_schedule,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Current command identity. The composition supplies this after the retained
/// Holding proof; the adapter never constructs or widens authority.
#[derive(Clone, Debug)]
pub struct DueDraftCommandActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub company_id: String,
    pub holding_id: String,
    /// Must be `"holding"`. Branch/department assignments cannot schedule
    /// Company-wide drafts, exactly like the TypeScript `holding()` guard.
    pub scope_kind: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DueDraftScheduleResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

fn refusal(value: ScheduleRefusal) -> Error {
    let status = value.status;
    let failure = match status {
        403 => FailureKind::Forbidden,
        404 => FailureKind::NotFound,
        409 => FailureKind::Conflict,
        422 => FailureKind::InvalidInput,
        _ => FailureKind::Unavailable,
    };
    BusinessError::new(failure, value.code, value.message).into()
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_DUE_DRAFT_UNAVAILABLE",
        "The Finance draft could not be scheduled.",
    )
    .into()
}

fn conflict_idempotency() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
    .into()
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FINANCE_OWNER_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("FINANCE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

fn hash(value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into())
}

/// Work fingerprint over the exact retained authority fields, mirroring the
/// TypeScript `replayCommand` identity inputs (actor, assignment, role,
/// operation, record, canonical input).
fn fingerprint(actor: &DueDraftCommandActor, operation: &str, record: &str, input: &str) -> String {
    hash(&format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":{},\"company\":{},\"holding\":{},\"operation\":{},\"recordId\":{},\"input\":{}}}",
        string(&actor.user_id),
        string(&actor.assignment_id),
        string(&actor.role),
        string(&actor.company_id),
        string(&actor.holding_id),
        string(operation),
        string(record),
        input
    ))
}

fn schedule_input_json(input: &DueDraftScheduleInput) -> String {
    format!(
        "{{\"input\":{},\"kind\":{},\"reason\":{},\"runOn\":{},\"sourceId\":{}}}",
        input.payload_json,
        string(input.kind.as_str()),
        string(&input.reason),
        string(&input.run_on),
        string(&input.source_id)
    )
}

fn payload_invalid(message: &'static str) -> ScheduleRefusal {
    ScheduleRefusal {
        status: 422,
        code: "FINANCE_SCHEDULE_INPUT",
        message,
    }
}

fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |from: usize, to: usize| -> Option<u32> {
        let part = value.get(from..to)?;
        if part.chars().count() != to - from || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        part.parse::<u32>().ok()
    };
    let (Some(year), Some(month), Some(day)) =
        (digits(0, 4), digits(5, 7), digits(8, 10))
    else {
        return false;
    };
    if !(1..=12).contains(&month) || day < 1 {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max_day = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    day <= max_day
}

fn valid_month(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 7 || bytes[4] != b'-' {
        return false;
    }
    if !bytes[..4].iter().all(|byte| byte.is_ascii_digit())
        || !bytes[5..].iter().all(|byte| byte.is_ascii_digit())
    {
        return false;
    }
    let month = (bytes[5] - b'0') * 10 + (bytes[6] - b'0');
    (1..=12).contains(&month)
}

fn int_value(value: &Value) -> Option<i64> {
    if let Some(v) = value.as_i64() {
        return Some(v);
    }
    if let Some(v) = value.as_u64() {
        return i64::try_from(v).ok();
    }
    let v = value.as_f64()?;
    if v.fract() != 0.0
        || !(-9_007_199_254_740_991.0..=9_007_199_254_740_991.0).contains(&v)
    {
        return None;
    }
    Some(v as i64)
}

fn opt_pos_int(object: &Value, key: &str) -> Result<Option<i64>, ScheduleRefusal> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => int_value(v)
            .filter(|n| *n > 0)
            .map(Some)
            .ok_or_else(|| payload_invalid("Choose the current source version.")),
    }
}

fn bounded_int_field(object: &Value, key: &str, default: i64) -> Result<i64, ScheduleRefusal> {
    match object.get(key) {
        None => Ok(default),
        Some(v) => int_value(v)
            .filter(|n| (0..=1_000_000_000).contains(n))
            .ok_or_else(|| payload_invalid("Choose the current source version.")),
    }
}

fn opt_string(object: &Value, key: &str) -> Result<Option<String>, ScheduleRefusal> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .map(Some)
            .ok_or_else(|| payload_invalid("Choose a draft source.")),
    }
}

fn trimmed_field(value: &str, min: usize, max: usize) -> Result<String, ScheduleRefusal> {
    let trimmed = value.trim();
    if trimmed.chars().count() < min || trimmed.chars().count() > max {
        return Err(payload_invalid("State the draft reason."));
    }
    Ok(trimmed.to_owned())
}

fn opt_trimmed_present(object: &Value, key: &str) -> Result<Option<String>, ScheduleRefusal> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let raw = v
                .as_str()
                .ok_or_else(|| payload_invalid("State the draft reason."))?;
            trimmed_field(raw, 3, 2000).map(Some)
        }
    }
}

fn opt_trimmed(
    object: &Value,
    key: &str,
    min: usize,
    max: usize,
) -> Result<Option<String>, ScheduleRefusal> {
    match object.get(key) {
        None => Ok(None),
        Some(v) => {
            let raw = v
                .as_str()
                .ok_or_else(|| payload_invalid("State the draft reason."))?;
            trimmed_field(raw, min, max).map(Some)
        }
    }
}

fn opt_date_field(object: &Value, key: &str) -> Result<Option<String>, ScheduleRefusal> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_str()
            .filter(|s| valid_date(s))
            .map(str::to_owned)
            .map(Some)
            .ok_or_else(|| payload_invalid("Choose a valid run date.")),
    }
}

fn opt_month_field(object: &Value, key: &str) -> Result<Option<String>, ScheduleRefusal> {
    match object.get(key) {
        None => Ok(None),
        Some(v) => match v.as_str().filter(|raw| valid_month(raw)) {
            Some(raw) => Ok(Some(raw.to_owned())),
            None => Err(payload_invalid("Choose a valid run date.")),
        },
    }
}

fn materialize_payload(kind: DueDraftKind, payload_json: &str) -> Result<String, ScheduleRefusal> {
    let payload: Value = serde_json::from_str(payload_json)
        .map_err(|_| payload_invalid("The draft input must be valid JSON."))?;
    if !payload.is_object() {
        return Err(payload_invalid("The draft input must be valid JSON."));
    }
    let mut parts: Vec<String> = Vec::new();
    match kind {
        DueDraftKind::Billing => {
            if let Some(v) = opt_pos_int(&payload, "expectedVersion")? {
                parts.push(format!("\"expectedVersion\":{v}"));
            }
            if let Some(month) = opt_month_field(&payload, "month")? {
                parts.push(format!("\"month\":{}", string(&month)));
            }
            if let Some(v) = opt_date_field(&payload, "invoiceDate")? {
                parts.push(format!("\"invoiceDate\":{}", string(&v)));
            }
            if let Some(v) = opt_date_field(&payload, "dueDate")? {
                parts.push(format!("\"dueDate\":{}", string(&v)));
            }
            parts.push(format!(
                "\"usageUnits\":{}",
                bounded_int_field(&payload, "usageUnits", 0)?
            ));
            let evidence = match payload.get("usageEvidence") {
                None => String::new(),
                Some(v) => {
                    let raw = v
                        .as_str()
                        .ok_or_else(|| payload_invalid("State the draft reason."))?;
                    trimmed_field(raw, 0, 2000)?
                }
            };
            parts.push(format!("\"usageEvidence\":{}", string(&evidence)));
        }
        DueDraftKind::Recognition => {
            if let Some(v) = opt_string(&payload, "billingRunId")? {
                parts.push(format!("\"billingRunId\":{}", string(&v)));
            }
            if let Some(v) = opt_string(&payload, "itemKey")? {
                parts.push(format!("\"itemKey\":{}", string(&v)));
            }
            if let Some(v) = opt_string(&payload, "periodId")? {
                parts.push(format!("\"periodId\":{}", string(&v)));
            }
            if let Some(v) = opt_date_field(&payload, "entryDate")? {
                parts.push(format!("\"entryDate\":{}", string(&v)));
            }
            if let Some(v) = opt_trimmed_present(&payload, "reason")? {
                parts.push(format!("\"reason\":{}", string(&v)));
            }
        }
        DueDraftKind::AssetDepreciation => {
            if let Some(v) = opt_pos_int(&payload, "expectedVersion")? {
                parts.push(format!("\"expectedVersion\":{v}"));
            }
            if let Some(v) = opt_string(&payload, "periodId")? {
                parts.push(format!("\"periodId\":{}", string(&v)));
            }
            if let Some(v) = opt_date_field(&payload, "entryDate")? {
                parts.push(format!("\"entryDate\":{}", string(&v)));
            }
            if let Some(month) = opt_month_field(&payload, "depreciationMonth")? {
                parts.push(format!("\"depreciationMonth\":{}", string(&month)));
            }
            parts.push(format!(
                "\"units\":{}",
                bounded_int_field(&payload, "units", 0)?
            ));
            if let Some(evidence) = opt_trimmed(&payload, "usageEvidence", 3, 2000)? {
                parts.push(format!("\"usageEvidence\":{}", string(&evidence)));
            }
            if let Some(v) = opt_trimmed_present(&payload, "reason")? {
                parts.push(format!("\"reason\":{}", string(&v)));
            }
        }
        DueDraftKind::InstrumentPayment => {
            if let Some(v) = opt_pos_int(&payload, "expectedVersion")? {
                parts.push(format!("\"expectedVersion\":{v}"));
            }
            let run_kind = match payload.get("kind") {
                None => "payment".to_owned(),
                Some(v) => match v.as_str() {
                    Some("payment") => "payment".to_owned(),
                    Some("payoff") => "payoff".to_owned(),
                    _ => return Err(payload_invalid("Choose a supported draft workflow.")),
                },
            };
            parts.push(format!("\"kind\":{}", string(&run_kind)));
            if let Some(v) = opt_string(&payload, "periodId")? {
                parts.push(format!("\"periodId\":{}", string(&v)));
            }
            if let Some(v) = opt_date_field(&payload, "entryDate")? {
                parts.push(format!("\"entryDate\":{}", string(&v)));
            }
            if let Some(v) = opt_string(&payload, "bankTransactionId")? {
                parts.push(format!("\"bankTransactionId\":{}", string(&v)));
            }
            if let Some(v) = opt_pos_int(&payload, "bankVersion")? {
                parts.push(format!("\"bankVersion\":{v}"));
            }
            if let Some(v) = opt_trimmed_present(&payload, "reason")? {
                parts.push(format!("\"reason\":{}", string(&v)));
            }
        }
    }
    Ok(format!("{{{}}}", parts.join(",")))
}

fn schedule_stored_matches(
    input: &DueDraftScheduleInput,
    actor: &DueDraftCommandActor,
    kind: &str,
    source_id: &str,
    run_on: &str,
    payload_json: &str,
    reason: &str,
    assignment_id: &str,
    role: &str,
    delegated_by: &str,
) -> bool {
    input.kind.as_str() == kind
        && input.source_id == source_id
        && input.run_on == run_on
        && input.reason == reason
        && actor.assignment_id == assignment_id
        && actor.role == role
        && actor.user_id == delegated_by
        && materialize_payload(input.kind, payload_json)
            .is_ok_and(|materialized| materialized == input.payload_json)
}

async fn stored_schedule_matches(
    c: &mut PgConnection,
    input: &DueDraftScheduleInput,
    actor: &DueDraftCommandActor,
    record: &str,
    company_id: &str,
) -> Result<bool, Error> {
    let row = sqlx::query(
        "SELECT kind,source_id,run_on,input_json,reason,assignment_id,role,delegated_by FROM finance_due_drafts WHERE id=$1 AND company_id=$2",
    )
    .bind(record)
    .bind(company_id)
    .fetch_optional(&mut *c)
    .await?;
    let Some(row) = row else {
        return Ok(false);
    };
    let fields = (
        row.try_get::<String, _>("kind"),
        row.try_get::<String, _>("source_id"),
        row.try_get::<String, _>("run_on"),
        row.try_get::<String, _>("input_json"),
        row.try_get::<String, _>("reason"),
        row.try_get::<String, _>("assignment_id"),
        row.try_get::<String, _>("role"),
        row.try_get::<String, _>("delegated_by"),
    );
    Ok(match fields {
        (Ok(kind), Ok(source_id), Ok(run_on), Ok(payload_json), Ok(reason), Ok(assignment_id), Ok(role), Ok(delegated_by)) => {
            schedule_stored_matches(
                input,
                actor,
                &kind,
                &source_id,
                &run_on,
                &payload_json,
                &reason,
                &assignment_id,
                &role,
                &delegated_by,
            )
        }
        _ => false,
    })
}

fn decide_stored_matches(
    result: &DueDraftScheduleResult,
    id: &str,
    status: &str,
    expected_version: i64,
    row_status: &str,
    row_version: i64,
) -> bool {
    result.id == id
        && result.status == status
        && Some(result.version) == expected_version.checked_add(1)
        && row_status == result.status
        && row_version == result.version
}

async fn stored_decide_matches(
    c: &mut PgConnection,
    company_id: &str,
    id: &str,
    status: &str,
    expected_version: i64,
    raw: Option<&str>,
) -> Result<bool, Error> {
    let Some(result) =
        raw.and_then(|value| serde_json::from_str::<DueDraftScheduleResult>(value).ok())
    else {
        return Ok(false);
    };
    let row = sqlx::query(
        "SELECT status,version FROM finance_due_drafts WHERE id=$1 AND company_id=$2",
    )
        .bind(id)
        .bind(company_id)
        .fetch_optional(&mut *c)
        .await?;
    let Some(row) = row else {
        return Ok(false);
    };
    let fields = (
        row.try_get::<String, _>("status"),
        row.try_get::<i64, _>("version"),
    );
    Ok(match fields {
        (Ok(row_status), Ok(row_version)) => {
            decide_stored_matches(
                &result,
                id,
                status,
                expected_version,
                &row_status,
                row_version,
            )
        }
        _ => false,
    })
}

fn authority_json(actor: &DueDraftCommandActor, assignment_version: i64) -> String {
    json!({
        "role": actor.role,
        "assignmentId": actor.assignment_id,
        "assignmentVersion": assignment_version,
        "companyId": actor.company_id,
        "holdingId": actor.holding_id,
        "branchId": Value::Null,
        "departmentId": Value::Null,
        "scopeKind": actor.scope_kind,
    })
    .to_string()
}

/// Retained source-edition fact for one draft kind.
struct SourceEdition {
    version: i64,
    active: bool,
}

/// Retained source-edition read. Each kind uses its own static statement over
/// its retained table (never caller text); recognition billing runs carry no
/// status column, so every run counts as eligible and only existence plus the
/// version gate decide, exactly like the TypeScript oracle.
async fn source_edition(
    c: &mut PgConnection,
    kind: DueDraftKind,
    company_id: &str,
    source_id: &str,
) -> Result<Option<SourceEdition>, Error> {
    match kind {
        DueDraftKind::Billing => {
            sqlx::query(
                "SELECT version,status FROM finance_business_contracts WHERE id=$1 AND company_id=$2 FOR SHARE",
            )
            .bind(source_id)
            .bind(company_id)
            .fetch_optional(&mut *c)
            .await?
            .map(|row| {
                let version: i64 = row.try_get("version").map_err(|_| unavailable())?;
                let status: String = row.try_get("status").map_err(|_| unavailable())?;
                Ok(SourceEdition { version, active: status == "active" })
            })
            .transpose()
        }
        DueDraftKind::Recognition => {
            sqlx::query(
                "SELECT version FROM finance_business_billing_runs WHERE id=$1 AND company_id=$2 FOR SHARE",
            )
            .bind(source_id)
            .bind(company_id)
            .fetch_optional(&mut *c)
            .await?
            .map(|row| {
                let version: i64 = row.try_get("version").map_err(|_| unavailable())?;
                Ok(SourceEdition { version, active: true })
            })
            .transpose()
        }
        DueDraftKind::AssetDepreciation => {
            sqlx::query(
                "SELECT version,status FROM finance_asset_policy_editions WHERE id=$1 AND company_id=$2 FOR SHARE",
            )
            .bind(source_id)
            .bind(company_id)
            .fetch_optional(&mut *c)
            .await?
            .map(|row| {
                let version: i64 = row.try_get("version").map_err(|_| unavailable())?;
                let status: String = row.try_get("status").map_err(|_| unavailable())?;
                Ok(SourceEdition { version, active: status == "active" })
            })
            .transpose()
        }
        DueDraftKind::InstrumentPayment => {
            sqlx::query(
                "SELECT version,status FROM finance_instrument_editions WHERE id=$1 AND company_id=$2 FOR SHARE",
            )
            .bind(source_id)
            .bind(company_id)
            .fetch_optional(&mut *c)
            .await?
            .map(|row| {
                let version: i64 = row.try_get("version").map_err(|_| unavailable())?;
                let status: String = row.try_get("status").map_err(|_| unavailable())?;
                Ok(SourceEdition { version, active: status == "active" })
            })
            .transpose()
        }
    }
}

/// Native mirror of `financeDelegatedAssignment`: the reader's current Holding
/// assignment over the same Company/role must still be valid. The static JWT
/// `requirePermission` half of the oracle is subsumed by the
/// composition-supplied actor.
async fn delegated_assignment_version(
    c: &mut PgConnection,
    actor: &DueDraftCommandActor,
    now: i64,
) -> Result<Option<i64>, Error> {
    sqlx::query_scalar(
        "SELECT version FROM assignments WHERE id=$1 AND user_id=$2 AND company_id=$3 AND role=$4 \
         AND scope_kind='holding' AND revoked_at IS NULL AND valid_from<=$5 AND valid_until>$5",
    )
    .bind(&actor.assignment_id)
    .bind(&actor.user_id)
    .bind(&actor.company_id)
    .bind(&actor.role)
    .bind(now)
    .fetch_optional(&mut *c)
    .await
    .map_err(|_| unavailable())
}

/// Lock named shared writers before the first row read, mirroring the
/// command-side transaction discipline of the sibling Finance writers.
pub async fn lock_due_draft_schedule_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query("LOCK TABLE finance_due_drafts,command_receipts IN ROW EXCLUSIVE MODE")
        .execute(&mut *c)
        .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn retain(
    c: &mut PgConnection,
    actor: &DueDraftCommandActor,
    authority: &str,
    command: &str,
    operation: &str,
    request_hash: &str,
    record: &str,
    result: &Value,
    version: i64,
    now: i64,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(command)
    .bind(operation)
    .bind(&actor.user_id)
    .bind(request_hash)
    .bind(record)
    .bind(result.to_string())
    .bind(now)
    .bind(authority)
    .execute(&mut *c)
    .await?;
    let record_type = operation.split('.').take(2).collect::<Vec<_>>().join("_");
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
         VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$9,$4,$7,$8)",
    )
    .bind(command)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind(operation)
    .bind(&record_type)
    .bind(record)
    .bind(now)
    .bind(authority)
    .bind(version)
    .execute(&mut *c)
    .await?;
    let payload = json!({
        "authority": serde_json::from_str::<Value>(authority).unwrap_or(Value::Null),
        "id": record,
        "state": result.get("status").cloned().unwrap_or(Value::Null),
        "companyId": actor.company_id,
        "branchId": Value::Null,
        "departmentId": Value::Null,
        "version": version,
    });
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
         VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$7,$5,$6)",
    )
    .bind(command)
    .bind(operation)
    .bind(&record_type)
    .bind(record)
    .bind(payload.to_string())
    .bind(now)
    .bind(version)
    .execute(&mut *c)
    .await?;
    Ok(())
}

pub struct Schedule<'a> {
    pub key: &'a CommandKey,
    pub kind: &'a str,
    pub source_id: &'a str,
    pub run_on: &'a str,
    pub payload_json: &'a str,
    pub reason: &'a str,
    pub now: i64,
}

/// Schedule one Finance due draft. `key` is the caller idempotency key; the
/// draft id is the retained `finance-due-{key}` derivation and the receipt
/// key is the idempotency key itself, exactly like the TypeScript commit.
pub async fn schedule_due_draft(
    c: &mut PgConnection,
    actor: &DueDraftCommandActor,
    args: Schedule<'_>,
) -> Result<DueDraftScheduleResult, Error> {
    let Schedule {
        key,
        kind,
        source_id,
        run_on,
        payload_json,
        reason,
        now,
    } = args;
    serializable(c).await?;
    if actor.scope_kind != "holding"
        || actor.company_id.is_empty()
        || actor.holding_id.is_empty()
        || actor.user_id.is_empty()
        || actor.assignment_id.is_empty()
        || actor.role.is_empty()
    {
        return Err(refusal(holding_required()));
    }
    let mut input: DueDraftScheduleInput =
        validate_schedule(kind, source_id, run_on, payload_json, reason).map_err(refusal)?;
    let materialized = materialize_payload(input.kind, &input.payload_json).map_err(refusal)?;
    input.payload_json = materialized;
    let operation = "finance.due-draft.schedule";
    let record = format!("finance-due-{}", key.as_str());
    let request_hash = fingerprint(actor, operation, &record, &schedule_input_json(&input));

    // Idempotent replay on the caller transaction: the same key returns the
    // retained result, a reused key with different inputs conflicts.
    let existing = sqlx::query(
        "SELECT operation,actor_id,record_id,request_hash,result_json FROM command_receipts WHERE command_id=$1 FOR UPDATE",
    )
    .bind(key.as_str())
    .fetch_optional(&mut *c)
    .await?;
    if let Some(row) = existing {
        let saved: String = row.try_get("request_hash").map_err(|_| unavailable())?;
        let saved_operation: String = row.try_get("operation").map_err(|_| unavailable())?;
        let saved_actor: String = row.try_get("actor_id").map_err(|_| unavailable())?;
        let saved_record: String = row.try_get("record_id").map_err(|_| unavailable())?;
        let bound =
            saved_operation == operation && saved_actor == actor.user_id && saved_record == record;
        let accepted = bound
            && (saved == request_hash
                || stored_schedule_matches(c, &input, actor, &record, &actor.company_id).await?);
        if !accepted {
            return Err(conflict_idempotency());
        }
        let raw: Option<String> = row.try_get("result_json").map_err(|_| unavailable())?;
        return raw
            .and_then(|value| serde_json::from_str::<DueDraftScheduleResult>(&value).ok())
            .ok_or_else(unavailable);
    }

    let Some(edition) = source_edition(c, input.kind, &actor.company_id, &input.source_id).await?
    else {
        return Err(refusal(source_mismatch()));
    };
    if !edition.active {
        return Err(refusal(source_mismatch()));
    }
    let expected =
        resolve_expected_version(&input.payload_json, edition.version).map_err(refusal)?;
    if expected != edition.version {
        return Err(refusal(source_mismatch()));
    }
    let Some(assignment_version) = delegated_assignment_version(c, actor, now).await? else {
        return Err(refusal(source_mismatch()));
    };
    let input_hash = hash(&input.payload_json);
    sqlx::query(
        "INSERT INTO finance_due_drafts(id,company_id,holding_id,kind,source_id,run_on,source_version,input_json,input_hash, \
         delegated_by,assignment_id,assignment_version,role,reason,created_at,updated_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$15)",
    )
    .bind(&record)
    .bind(&actor.company_id)
    .bind(&actor.holding_id)
    .bind(input.kind.as_str())
    .bind(&input.source_id)
    .bind(&input.run_on)
    .bind(edition.version)
    .bind(&input.payload_json)
    .bind(&input_hash)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind(assignment_version)
    .bind(&actor.role)
    .bind(&input.reason)
    .bind(now)
    .execute(&mut *c)
    .await?;
    let result = DueDraftScheduleResult {
        id: record.clone(),
        status: "scheduled".to_owned(),
        version: 1,
    };
    let result_json = serde_json::to_value(&result).map_err(|_| unavailable())?;
    retain(
        c,
        actor,
        &authority_json(actor, assignment_version),
        key.as_str(),
        operation,
        &request_hash,
        &record,
        &result_json,
        1,
        now,
    )
    .await?;
    Ok(result)
}

/// Retained decide write, mirroring the native `finance_due_draft_decide`
/// statement: both actions clear the block state (`next_attempt_at=0`,
/// `last_code`/`last_message` NULL) so a reopened blocked draft is
/// immediately candidate-eligible with no stale failure text. The version
/// bind is the checked `expected_version + 1`, equal to the retained
/// `version=version+1` under the row lock and version gate above.
const DECIDE_DUE_DRAFT_SQL: &str = "UPDATE finance_due_drafts SET status=$1,version=$2,next_attempt_at=0,last_code=NULL,last_message=NULL,updated_at=$3 WHERE id=$4 AND company_id=$5";

pub struct Decide<'a> {
    pub key: &'a CommandKey,
    pub id: &'a str,
    pub action: &'a str,
    pub expected_version: i64,
    pub reason: &'a str,
    pub now: i64,
}

/// Decide a pending Finance due draft. `key` is the caller idempotency key;
/// the receipt key is the idempotency key itself, exactly like the TypeScript
/// commit. Retry reopens the draft as `scheduled`, cancel closes it as
/// `cancelled`, both at `expected_version + 1` behind the retained
/// version assertion.
pub async fn decide_due_draft(
    c: &mut PgConnection,
    actor: &DueDraftCommandActor,
    args: Decide<'_>,
) -> Result<DueDraftScheduleResult, Error> {
    let Decide {
        key,
        id,
        action,
        expected_version,
        reason,
        now,
    } = args;
    serializable(c).await?;
    if actor.scope_kind != "holding"
        || actor.company_id.is_empty()
        || actor.holding_id.is_empty()
        || actor.user_id.is_empty()
        || actor.assignment_id.is_empty()
        || actor.role.is_empty()
    {
        return Err(refusal(holding_required()));
    }
    let input = validate_decision(action, expected_version, reason).map_err(refusal)?;
    let operation = input.action.operation();
    let input_json =
        json!({"expectedVersion": input.expected_version, "reason": input.reason}).to_string();
    let request_hash = fingerprint(actor, operation, id, &input_json);
    let existing = sqlx::query(
        "SELECT operation,actor_id,record_id,request_hash,result_json FROM command_receipts WHERE command_id=$1 FOR UPDATE",
    )
    .bind(key.as_str())
    .fetch_optional(&mut *c)
    .await?;
    if let Some(row) = existing {
        let saved: String = row.try_get("request_hash").map_err(|_| unavailable())?;
        let saved_operation: String = row.try_get("operation").map_err(|_| unavailable())?;
        let saved_actor: String = row.try_get("actor_id").map_err(|_| unavailable())?;
        let saved_record: String = row.try_get("record_id").map_err(|_| unavailable())?;
        let bound =
            saved_operation == operation && saved_actor == actor.user_id && saved_record == id;
        let raw: Option<String> = row.try_get("result_json").map_err(|_| unavailable())?;
        let accepted = bound
            && (saved == request_hash
                || stored_decide_matches(
                    c,
                    &actor.company_id,
                    id,
                    input.action.status(),
                    input.expected_version,
                    raw.as_deref(),
                )
                .await?);
        if !accepted {
            return Err(conflict_idempotency());
        }
        return raw
            .and_then(|value| serde_json::from_str::<DueDraftScheduleResult>(&value).ok())
            .ok_or_else(unavailable);
    }
    let row = sqlx::query(
        "SELECT version,status FROM finance_due_drafts WHERE id=$1 AND company_id=$2 FOR UPDATE",
    )
    .bind(id)
    .bind(&actor.company_id)
    .fetch_optional(&mut *c)
    .await?;
    let Some(row) = row else {
        return Err(refusal(schedule_changed()));
    };
    let row_version: i64 = row.try_get("version").map_err(|_| unavailable())?;
    let row_status: String = row.try_get("status").map_err(|_| unavailable())?;
    check_decision_state(row_version, &row_status, input.expected_version).map_err(refusal)?;
    let next_version = input.expected_version + 1;
    let next_status = input.action.status();
    sqlx::query(DECIDE_DUE_DRAFT_SQL)
        .bind(next_status)
        .bind(next_version)
        .bind(now)
        .bind(id)
        .bind(&actor.company_id)
        .execute(&mut *c)
        .await?;
    // Authority document pins the current delegation when the grant is
    // still live (0 when it lapsed). Unlike schedule, the retained decide
    // path performs no delegation gate — the TypeScript commit replays under
    // the JWT-time authority — so a lapsed grant does not fail the decision
    // here; execution still rechecks authority at drain time.
    let assignment_version = delegated_assignment_version(c, actor, now)
        .await?
        .unwrap_or(0);
    let result = DueDraftScheduleResult {
        id: id.to_owned(),
        status: next_status.to_owned(),
        version: next_version,
    };
    let result_json = serde_json::to_value(&result).map_err(|_| unavailable())?;
    retain(
        c,
        actor,
        &authority_json(actor, assignment_version),
        key.as_str(),
        operation,
        &request_hash,
        id,
        &result_json,
        next_version,
        now,
    )
    .await?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> DueDraftCommandActor {
        DueDraftCommandActor {
            user_id: "user-1".to_owned(),
            assignment_id: "grant-1".to_owned(),
            role: "finance_writer".to_owned(),
            company_id: "co".to_owned(),
            holding_id: "holding-1".to_owned(),
            scope_kind: "holding".to_owned(),
        }
    }

    #[test]
    fn record_id_derives_from_the_idempotency_key() {
        let key = CommandKey::new("key-abc-123").unwrap();
        assert_eq!(
            format!("finance-due-{}", key.as_str()),
            "finance-due-key-abc-123"
        );
    }

    #[test]
    fn fingerprint_is_stable_and_input_sensitive() {
        let actor = actor();
        let first = fingerprint(&actor, "finance.due-draft.schedule", "finance-due-k", "{}");
        let again = fingerprint(&actor, "finance.due-draft.schedule", "finance-due-k", "{}");
        assert_eq!(first, again);
        assert_eq!(first.len(), 64);
        assert_ne!(
            first,
            fingerprint(
                &actor,
                "finance.due-draft.schedule",
                "finance-due-k",
                r#"{"a":1}"#
            )
        );
    }

    #[test]
    fn capability_names_follow_the_retained_purchase_boundary() {
        assert_eq!(
            DueDraftKind::InstrumentPayment.capability(),
            "finance.advanced"
        );
        assert_eq!(DueDraftKind::Billing.capability(), "finance.accounting");
        assert_eq!(DueDraftKind::Recognition.capability(), "finance.accounting");
        assert_eq!(
            DueDraftKind::AssetDepreciation.capability(),
            "finance.accounting"
        );
    }

    #[test]
    fn hash_matches_the_retained_sha256_vectors() {
        assert_eq!(
            hash(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hash("{}"),
            "44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a"
        );
    }

    #[test]
    fn fingerprint_covers_every_retained_authority_field() {
        let base = fingerprint(
            &actor(),
            "finance.due-draft.schedule",
            "finance-due-k",
            "{}",
        );
        let mutations: Vec<DueDraftCommandActor> = vec![
            DueDraftCommandActor {
                user_id: "user-2".into(),
                ..actor()
            },
            DueDraftCommandActor {
                assignment_id: "grant-2".into(),
                ..actor()
            },
            DueDraftCommandActor {
                role: "viewer".into(),
                ..actor()
            },
            DueDraftCommandActor {
                company_id: "co-2".into(),
                ..actor()
            },
            DueDraftCommandActor {
                holding_id: "holding-2".into(),
                ..actor()
            },
        ];
        for mutated in mutations {
            assert_ne!(
                fingerprint(
                    &mutated,
                    "finance.due-draft.schedule",
                    "finance-due-k",
                    "{}"
                ),
                base
            );
        }
        assert_ne!(
            fingerprint(&actor(), "finance.due-draft.retry", "finance-due-k", "{}"),
            base
        );
        assert_ne!(
            fingerprint(
                &actor(),
                "finance.due-draft.schedule",
                "finance-due-other",
                "{}"
            ),
            base
        );
    }

    #[test]
    fn schedule_input_binds_every_request_field() {
        let base = DueDraftScheduleInput {
            kind: DueDraftKind::Billing,
            source_id: "src-1".to_owned(),
            run_on: "2026-11-30".to_owned(),
            payload_json: "{}".to_owned(),
            reason: "Quarter close draft".to_owned(),
        };
        let bound = fingerprint(
            &actor(),
            "finance.due-draft.schedule",
            "finance-due-k",
            &schedule_input_json(&base),
        );
        assert_eq!(
            bound,
            fingerprint(
                &actor(),
                "finance.due-draft.schedule",
                "finance-due-k",
                &schedule_input_json(&base)
            )
        );
        let mutations = [
            DueDraftScheduleInput {
                kind: DueDraftKind::InstrumentPayment,
                ..base.clone()
            },
            DueDraftScheduleInput {
                source_id: "src-2".to_owned(),
                ..base.clone()
            },
            DueDraftScheduleInput {
                run_on: "2026-12-31".to_owned(),
                ..base.clone()
            },
            DueDraftScheduleInput {
                payload_json: "{\"a\":1}".to_owned(),
                ..base.clone()
            },
            DueDraftScheduleInput {
                reason: "Another valid reason".to_owned(),
                ..base.clone()
            },
        ];
        for mutated in mutations {
            assert_ne!(
                fingerprint(
                    &actor(),
                    "finance.due-draft.schedule",
                    "finance-due-k",
                    &schedule_input_json(&mutated)
                ),
                bound
            );
        }
        assert_ne!(
            bound,
            fingerprint(
                &actor(),
                "finance.due-draft.schedule",
                "finance-due-k",
                &base.payload_json
            )
        );
    }

    #[test]
    fn stored_schedule_match_is_json_value_based_and_bound_to_the_actor() {
        let payload = materialize_payload(
            DueDraftKind::Billing,
            r#"{"expectedVersion":5,"invoiceDate":"2026-12-01","dueDate":"2026-12-31"}"#,
        )
        .unwrap();
        let input = DueDraftScheduleInput {
            kind: DueDraftKind::Billing,
            source_id: "src-1".to_owned(),
            run_on: "2026-11-30".to_owned(),
            payload_json: payload,
            reason: "Quarter close draft".to_owned(),
        };
        let actor = actor();
        let stored_payload =
            r#"{"usageEvidence":"","usageUnits":0,"dueDate":"2026-12-31","invoiceDate":"2026-12-01","expectedVersion":5}"#;
        assert!(schedule_stored_matches(
            &input,
            &actor,
            "billing",
            "src-1",
            "2026-11-30",
            stored_payload,
            "Quarter close draft",
            "grant-1",
            "finance_writer",
            "user-1"
        ));
        for stored in [
            ("recognition", "src-1", "2026-11-30", stored_payload, "Quarter close draft", "grant-1", "finance_writer", "user-1"),
            ("billing", "src-2", "2026-11-30", stored_payload, "Quarter close draft", "grant-1", "finance_writer", "user-1"),
            ("billing", "src-1", "2026-12-31", stored_payload, "Quarter close draft", "grant-1", "finance_writer", "user-1"),
            ("billing", "src-1", "2026-11-30", r#"{"expectedVersion":6,"invoiceDate":"2026-12-01","dueDate":"2026-12-31"}"#, "Quarter close draft", "grant-1", "finance_writer", "user-1"),
            ("billing", "src-1", "2026-11-30", stored_payload, "Another valid reason", "grant-1", "finance_writer", "user-1"),
            ("billing", "src-1", "2026-11-30", stored_payload, "Quarter close draft", "grant-2", "finance_writer", "user-1"),
            ("billing", "src-1", "2026-11-30", stored_payload, "Quarter close draft", "grant-1", "viewer", "user-1"),
            ("billing", "src-1", "2026-11-30", stored_payload, "Quarter close draft", "grant-1", "finance_writer", "user-2"),
            ("billing", "src-1", "2026-11-30", "{}", "Quarter close draft", "grant-1", "finance_writer", "user-1"),
        ] {
            assert!(!schedule_stored_matches(
                &input, &actor, stored.0, stored.1, stored.2, stored.3, stored.4, stored.5,
                stored.6, stored.7
            ));
        }
    }

    #[test]
    fn stored_decide_match_is_bound_to_the_result_and_the_row() {
        let retried = DueDraftScheduleResult {
            id: "finance-due-k".to_owned(),
            status: "scheduled".to_owned(),
            version: 2,
        };
        assert!(decide_stored_matches(
            &retried, "finance-due-k", "scheduled", 1, "scheduled", 2
        ));
        let cancelled = DueDraftScheduleResult {
            status: "cancelled".to_owned(),
            ..retried.clone()
        };
        assert!(decide_stored_matches(
            &cancelled, "finance-due-k", "cancelled", 1, "cancelled", 2
        ));
        for (result, id, status, expected, row_status, row_version) in [
            (&retried, "finance-due-other", "scheduled", 1, "scheduled", 2),
            (&retried, "finance-due-k", "cancelled", 1, "scheduled", 2),
            (&retried, "finance-due-k", "scheduled", 2, "scheduled", 2),
            (&retried, "finance-due-k", "scheduled", 1, "cancelled", 2),
            (&retried, "finance-due-k", "scheduled", 1, "blocked", 2),
            (&retried, "finance-due-k", "scheduled", 1, "scheduled", 1),
            (&retried, "finance-due-k", "scheduled", 1, "scheduled", 3),
            (&cancelled, "finance-due-k", "scheduled", 1, "cancelled", 2),
        ] {
            assert!(!decide_stored_matches(
                result, id, status, expected, row_status, row_version
            ));
        }
    }

    #[test]
    fn billing_payload_materializes_defaults_and_strips_unknown_keys() {
        let materialized = materialize_payload(
            DueDraftKind::Billing,
            r#"{"dueDate":"2026-12-31","extra":1,"expectedVersion":5,"invoiceDate":"2026-12-01","usageEvidence":"  meter 7  "}"#,
        )
        .unwrap();
        assert_eq!(
            materialized,
            r#"{"expectedVersion":5,"invoiceDate":"2026-12-01","dueDate":"2026-12-31","usageUnits":0,"usageEvidence":"meter 7"}"#
        );
        assert_eq!(
            materialize_payload(DueDraftKind::Billing, "{}").unwrap(),
            r#"{"usageUnits":0,"usageEvidence":""}"#
        );
        for invalid in [
            r#"{"expectedVersion":0,"invoiceDate":"2026-12-01","dueDate":"2026-12-31"}"#,
            r#"{"expectedVersion":5,"invoiceDate":"2026-02-30","dueDate":"2026-12-31"}"#,
            r#"{"expectedVersion":5,"invoiceDate":"2026-12-01","dueDate":"2026-12-31","usageUnits":-1}"#,
            r#"{"expectedVersion":5,"invoiceDate":"2026-12-01","dueDate":"2026-12-31","usageUnits":1.5}"#,
            r#"{"expectedVersion":5,"invoiceDate":"2026-12-01","dueDate":"2026-12-31","month":"2026-13"}"#,
        ] {
            let refusal = materialize_payload(DueDraftKind::Billing, invalid)
                .expect_err("invalid billing payload must fail");
            assert_eq!(refusal.code, "FINANCE_SCHEDULE_INPUT");
            assert_eq!(refusal.status, 422);
        }
    }

    #[test]
    fn recognition_payload_strips_expected_version_and_trims_reason() {
        let materialized = materialize_payload(
            DueDraftKind::Recognition,
            r#"{"billingRunId":"run-7","expectedVersion":99,"itemKey":"item-1","periodId":"period-1","entryDate":"2026-11-30","reason":"  Recognize November revenue  "}"#,
        )
        .unwrap();
        assert_eq!(
            materialized,
            r#"{"billingRunId":"run-7","itemKey":"item-1","periodId":"period-1","entryDate":"2026-11-30","reason":"Recognize November revenue"}"#
        );
        assert_eq!(resolve_expected_version(&materialized, 9).unwrap(), 9);
        assert_eq!(
            materialize_payload(
                DueDraftKind::Recognition,
                r#"{"billingRunId":"run-7","periodId":"period-1","entryDate":"2026-11-30","reason":"Recognize November revenue"}"#
            )
            .unwrap(),
            r#"{"billingRunId":"run-7","periodId":"period-1","entryDate":"2026-11-30","reason":"Recognize November revenue"}"#
        );
    }

    #[test]
    fn asset_and_instrument_payloads_apply_their_retained_defaults() {
        let asset = materialize_payload(
            DueDraftKind::AssetDepreciation,
            r#"{"expectedVersion":3,"periodId":"period-1","entryDate":"2026-11-30","reason":"Depreciate November assets"}"#,
        )
        .unwrap();
        assert_eq!(
            asset,
            r#"{"expectedVersion":3,"periodId":"period-1","entryDate":"2026-11-30","units":0,"reason":"Depreciate November assets"}"#
        );
        assert_eq!(
            materialize_payload(
                DueDraftKind::AssetDepreciation,
                r#"{"periodId":"period-1","entryDate":"2026-11-30","reason":"Depreciate November assets"}"#
            )
            .unwrap(),
            r#"{"periodId":"period-1","entryDate":"2026-11-30","units":0,"reason":"Depreciate November assets"}"#
        );
        let instrument = materialize_payload(
            DueDraftKind::InstrumentPayment,
            r#"{"expectedVersion":2,"periodId":"period-1","entryDate":"2026-11-30","bankTransactionId":"bank-1","bankVersion":4,"reason":"Pay November instrument"}"#,
        )
        .unwrap();
        assert_eq!(
            instrument,
            r#"{"expectedVersion":2,"kind":"payment","periodId":"period-1","entryDate":"2026-11-30","bankTransactionId":"bank-1","bankVersion":4,"reason":"Pay November instrument"}"#
        );
        assert!(materialize_payload(
            DueDraftKind::InstrumentPayment,
            r#"{"expectedVersion":2,"kind":"refund","periodId":"period-1","entryDate":"2026-11-30","bankTransactionId":"bank-1","bankVersion":4,"reason":"Pay November instrument"}"#
        )
        .is_err());
        assert_eq!(
            materialize_payload(
                DueDraftKind::InstrumentPayment,
                r#"{"expectedVersion":2,"periodId":"period-1","entryDate":"2026-11-30","bankTransactionId":"bank-1","reason":"Pay November instrument"}"#
            )
            .unwrap(),
            r#"{"expectedVersion":2,"kind":"payment","periodId":"period-1","entryDate":"2026-11-30","bankTransactionId":"bank-1","reason":"Pay November instrument"}"#
        );
    }

    #[test]
    fn authority_document_pins_the_assignment_version() {
        let parsed: Value = serde_json::from_str(&authority_json(&actor(), 7)).unwrap();
        assert_eq!(parsed["assignmentVersion"], json!(7));
        assert_eq!(parsed["assignmentId"], json!("grant-1"));
        assert_eq!(parsed["companyId"], json!("co"));
        assert_eq!(parsed["holdingId"], json!("holding-1"));
        assert_eq!(parsed["role"], json!("finance_writer"));
        assert_eq!(parsed["branchId"], Value::Null);
        assert_eq!(parsed["departmentId"], Value::Null);
        assert_eq!(parsed["scopeKind"], json!("holding"));
    }

    #[test]
    fn decide_write_clears_the_retained_block_state() {
        assert!(DECIDE_DUE_DRAFT_SQL.contains("next_attempt_at=0"));
        assert!(DECIDE_DUE_DRAFT_SQL.contains("last_code=NULL"));
        assert!(DECIDE_DUE_DRAFT_SQL.contains("last_message=NULL"));
        assert!(DECIDE_DUE_DRAFT_SQL.contains("status=$1,version=$2"));
        assert!(DECIDE_DUE_DRAFT_SQL.contains("updated_at=$3 WHERE id=$4 AND company_id=$5"));
    }

    #[test]
    fn refusals_map_statuses_to_the_retained_failure_kinds() {
        let business = |error: Error| match error {
            PgTransactionError::Business(inner) => inner,
            PgTransactionError::Persistence(_) => panic!("business refusal expected"),
        };
        let held = business(refusal(holding_required()));
        assert_eq!(held.kind, FailureKind::Forbidden);
        assert_eq!(held.code, "FINANCE_SCHEDULE_HOLDING_REQUIRED");
        let changed = business(refusal(source_mismatch()));
        assert_eq!(changed.kind, FailureKind::Conflict);
        assert_eq!(changed.code, "FINANCE_SCHEDULE_SOURCE_CHANGED");
        for (status, kind) in [
            (404, FailureKind::NotFound),
            (422, FailureKind::InvalidInput),
            (500, FailureKind::Unavailable),
        ] {
            let mapped = business(refusal(ScheduleRefusal {
                status,
                code: "X",
                message: "m",
            }));
            assert_eq!(mapped.kind, kind);
        }
        let conflict = business(conflict_idempotency());
        assert_eq!(conflict.kind, FailureKind::Conflict);
        assert_eq!(conflict.code, "IDEMPOTENCY_CONFLICT");
        let unavailable = business(unavailable());
        assert_eq!(unavailable.kind, FailureKind::Unavailable);
        assert_eq!(unavailable.code, "FINANCE_DUE_DRAFT_UNAVAILABLE");
    }
}
