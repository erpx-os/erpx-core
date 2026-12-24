//! Application ports and production port implementations for
//! `GET|POST /api/v1/holdings/{holdingSlug}/people/roster`.
//!
//! Rust mirror of the retained TS application/adapter wiring:
//! `modules/people-payroll/server/src/application/people-roster.ts`
//! (`createPeopleRosterApplication`, `RosterCommands.replay/commit`)
//! and `modules/people-payroll/server/src/adapters/people-roster.ts`
//! (`context(...)` transaction port, `rosterData` purchase attach,
//! `rosterCommand` parsed-input purchase context), with the purchase
//! gates from `modules/people-payroll/server/src/adapters/roster-purchases.ts`
//! (`rosterPurchasedAccess`, `rosterPurchasePurpose`,
//! `requireCurrentRosterAuthority`, `withRosterPurchasedTransaction`).
//!
//! Bound here, owner-locally, with SQL executed in Rust:
//! - GET purchase gate (`PgRosterPurchasePort`): enforcement mode,
//!   `people.workforce`/`history` capability check and access read
//!   (`PgCapabilityDecisionReader`, Commercial), and the roster
//!   assignment authority lock (`PP_LOCK_ROSTER_ASSIGNMENT_AUTHORITY`).
//! - POST command port (`PgRosterCommandPort`): serializable unit of
//!   work, receipt replay before the engine, the committed owner
//!   engine (`apply_roster_command_on`, every `applyCommand` branch),
//!   and receipt commit after it, inside the same transaction.
//! - Disabled enforcement mode (the default) runs the plain
//!   transaction exactly as retained (`roster-purchases.ts:58`).
//!
//! Production receipt/guard ports are owner-local:
//! - [`PgRosterReceiptPort`] ([`RosterReceiptPort`]): workflow
//!   `replayCommand` + `nativePpCommit` parity on the caller's
//!   connection — `command_receipts` replay with the retained
//!   fingerprint (mismatch surfaces the retained 409
//!   `IDEMPOTENCY_CONFLICT`), then guard staging, the
//!   receipt/audit/outbox ledger and assertion clearing at commit.
//! - [`PgRosterGuardPort`] ([`RosterGuardPort`]):
//!   `workContextGuards + iamMutationGuards +
//!   clearWorkflowCommandAssertions` parity, staged and executed on
//!   the caller's connection (the composition
//!   `flow_http_bind` staging shape). The guard SQL is restated
//!   owner-locally, byte for byte, because this crate's dependency
//!   graph carries no Workflow/Identity crate (searched 2026-12-15;
//!   the identity planner restates the workflow template the same
//!   way for the same reason).
//!
//! Thin-actor waiver (same class as the overtime slice): the
//! header-derived [`RosterActor`] carries no WorkContext
//! `authority`/`iam` envelope, so the fingerprint binds
//! `"authority":null`, the work-context guard pair stages nothing
//! (the retained planner's empty-authority branch), and the IAM
//! fence binds null versions/session. A receipt written by the
//! retained TS commit (full authority envelope) will not replay
//! here, and vice versa, until the HTTP layer carries the envelope
//! (see the lane report followup).
//!
//! Not bound anywhere in Rust yet (fail-closed 503 below, never
//! skipped): the purchase-boundary prime/run pair
//! (`primePurchaseBoundary`/`runPurchaseBoundary`) and the company
//! purchase read locks of `withRosterPurchasedTransaction` in
//! non-disabled modes. See the lane report section (g).

use crate::adapters::leave_flow_guard::people_enforcement_mode;
use crate::domain::native_r3_roster::{
    RosterActor, forbidden, invalid, roster_purchase_purpose, scope_error, unavailable,
    validate_roster_command,
};
use erpx_commercial_server::public::capability_decision::PgCapabilityDecisionReader;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, current_package_catalogue,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, PgConnection, Row};
use std::sync::{Arc, OnceLock};

#[allow(unused_imports)]
pub use crate::adapters::native_r3_roster::{
    RosterCommandPort, RosterFuture, RosterPurchasePort, RosterRead,
};

/// Retained `rosterPurchasedAccess` capability.
pub const ROSTER_CAPABILITY: &str = "people.workforce";

/// `PP_LOCK_ROSTER_ASSIGNMENT_AUTHORITY` (`native_lock_sql.rs`),
/// `?` renumbered to `$1..$8` (assignment, user, role, company, now,
/// now, branch, branch). `FOR SHARE` current-assignment lock.
pub const SQL_ROSTER_AUTHORITY_LOCK: &str = "SELECT id FROM assignments WHERE id=$1 AND user_id=$2 AND role=$3 AND company_id=$4 AND valid_from<=$5 AND valid_until>$6 AND revoked_at IS NULL AND ($7::text IS NULL OR branch_id IS NULL OR branch_id=$8) FOR SHARE";

/// `PP_TX_CONSTRAINTS_IMMEDIATE` (`native_lock_sql.rs`).
#[allow(dead_code)]
pub const SQL_ROSTER_CONSTRAINTS_IMMEDIATE: &str = "SET CONSTRAINTS ALL IMMEDIATE";

/// Branch lookup for the receipt-commit scope. The retained commit
/// scope re-reads the department through `department()` (TS
/// `application/people-roster.ts:478`); the engine already enforced
/// that scope on this transaction, so the commit only needs the
/// resolved branch for the same department row.
pub const SQL_ROSTER_DEPARTMENT_BRANCH: &str = "SELECT branch_id FROM organization_nodes WHERE id=$1 AND company_id=$2 AND kind='department' AND status='active'";

/// Receipt-commit scope (TS `nativePpCommit` scope argument).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RosterReceiptScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: String,
}

/// Retained `operation = roster.{action}` derivation (TS
/// `application/people-roster.ts:247`).
pub fn roster_operation(input: &Value) -> String {
    let action = input
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or_default();
    format!("roster.{action}")
}

/// Retained `recordId = input.id ?? roster-{key}` derivation (TS
/// `application/people-roster.ts:248`); the engine recomputes the
/// same value and the commit uses the engine outcome.
pub fn roster_record_id(input: &Value, key: &str) -> String {
    let action = input
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let has_id = matches!(
        action,
        "template.save" | "week.publish" | "shift.save" | "shift.cancel" | "request.decide"
    );
    if has_id {
        if let Some(id) = input.get("id").and_then(Value::as_str) {
            if !id.is_empty() {
                return id.to_owned();
            }
        }
    }
    format!("roster-{key}")
}

/// Retained `rosterPurchasePurpose` mapped to the Commercial enum
/// (`settle-existing` only for `shift.cancel`/`request.decide`).
pub fn roster_capability_purpose(action: &str) -> CapabilityPurpose {
    match roster_purchase_purpose(action) {
        "settle-existing" => CapabilityPurpose::SettleExisting,
        _ => CapabilityPurpose::NewWork,
    }
}

fn now_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or_default()
}

fn catalogue() -> Result<&'static CommercialCatalogue, BusinessError> {
    static CATALOGUE: OnceLock<Result<CommercialCatalogue, String>> = OnceLock::new();
    CATALOGUE
        .get_or_init(|| current_package_catalogue().map_err(|error| error.code.to_owned()))
        .as_ref()
        .map_err(|_| {
            BusinessError::new(
                erpx_platform_shared_server::public::FailureKind::Unavailable,
                "PACKAGE_CATALOGUE_UNAVAILABLE",
                "The package catalogue is unavailable.",
            )
        })
}

fn company_id(actor: &RosterActor) -> Result<CompanyId, BusinessError> {
    CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())
}

/// Retained `requireCurrentRosterAuthority` lock half (TS
/// `roster-purchases.ts:25-30`): a missing current assignment is
/// 403 `ROSTER_ACCESS_CHANGED`. The guard-effects half is the
/// composition [`RosterGuardPort`], invoked by callers with the
/// retained keys (`roster-read:{uuid}` / `roster-purchase:{uuid}`).
pub async fn require_roster_authority_lock(
    connection: &mut PgConnection,
    actor: &RosterActor,
    now: i64,
) -> Result<(), BusinessError> {
    let assignment: Option<String> = sqlx::query_scalar(SQL_ROSTER_AUTHORITY_LOCK)
        .bind(&actor.assignment_id)
        .bind(&actor.user_id)
        .bind(actor.role.as_deref())
        .bind(&actor.company_id)
        .bind(now)
        .bind(now)
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    if assignment.is_none() {
        return Err(forbidden(
            "ROSTER_ACCESS_CHANGED",
            "Choose a current roster assignment.",
        ));
    }
    Ok(())
}

/// Future type for the composition-supplied receipt/guard ports.
pub type RosterPortFuture<'a, T> =
    std::pin::Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct RosterCommitRequest<'a> {
    pub actor: &'a RosterActor,
    pub key: &'a str,
    pub operation: &'a str,
    pub input: &'a Value,
    pub record_id: &'a str,
    pub version: i64,
    pub result: &'a Value,
    pub scope: &'a RosterReceiptScope,
}

/// Workflow receipt replay/commit (`replayCommand` + `nativePpCommit`
/// parity), composition-supplied. Runs on the caller's transaction
/// connection; the fingerprint/authority envelope is composition's
/// (it owns the workflow ledger route).
pub trait RosterReceiptPort: Send + Sync {
    fn replay<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a RosterActor,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        input: &'a Value,
    ) -> RosterPortFuture<'a, Option<Value>>;

    fn commit<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: RosterCommitRequest<'a>,
    ) -> RosterPortFuture<'a, ()>;
}

/// Workflow guard-effects batch (`workContextGuards +
/// iamMutationGuards + clearWorkflowCommandAssertions` parity),
/// composition-supplied through the native workflow write transport.
pub trait RosterGuardPort: Send + Sync {
    fn authority_guards<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a RosterActor,
        key: &'a str,
    ) -> RosterPortFuture<'a, ()>;
}

/// `command_receipts` replay lookup (`replayCommand` port receipt).
pub const SQL_ROSTER_RECEIPT_SELECT: &str = "SELECT request_hash,result_json FROM command_receipts WHERE command_id=$1 AND operation=$2 AND actor_id=$3 AND record_id=$4 AND authority_json::jsonb->>'companyId'=$5 AND authority_json::jsonb->>'assignmentId'=$6";

const SQL_ROSTER_RECEIPT_EXISTS: &str = "SELECT 1 FROM command_receipts WHERE command_id=$1";

/// Receipt ledger insert (`nativePpLedger` shape, overtime mirror).
pub const SQL_ROSTER_RECEIPT_INSERT: &str = "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING";

/// Audit ledger insert (`pp-native-audit-{key}`, `purpose=operation`).
pub const SQL_ROSTER_AUDIT_INSERT: &str = "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,$10) ON CONFLICT(id) DO NOTHING";

/// Outbox ledger insert (`pp-native-outbox-{key}`; payload is the
/// result JSON, as in the retained caller-unit ledger plan).
pub const SQL_ROSTER_OUTBOX_INSERT: &str = "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING";

/// Retained `clearWorkflowCommandAssertions` statement.
pub const SQL_ROSTER_ASSERTION_CLEAR: &str = "DELETE FROM command_assertions WHERE command_id=$1";

/// Retained work-context row lock (`pc_workflow_active_context_lock`).
#[allow(dead_code)]
pub const SQL_ROSTER_WORK_CONTEXT_LOCK: &str =
    "SELECT session_id FROM active_work_contexts WHERE session_id=? AND company_id=? FOR UPDATE";

/// Retained `work-context` assertion condition
/// (`pc_workflow_context_guard`); staged only with an authority
/// envelope, which the thin header actor does not carry.
#[allow(dead_code)]
pub const SQL_ROSTER_WORK_CONTEXT_CONDITION: &str = "EXISTS(SELECT 1 FROM active_work_contexts WHERE session_id=? AND company_id=? AND user_id=? AND assignment_id=? AND revision=? AND assignment_version=? AND expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";

/// Retained assignment row lock (`pc_assignment_share`).
#[allow(dead_code)]
pub const SQL_ROSTER_ASSIGNMENT_LOCK: &str = "SELECT id FROM assignments WHERE id=? FOR SHARE";

/// Retained `assignment-version` assertion condition
/// (`pc_workflow_assignment_version_guard`), with the owner
/// projection fragments for `c`, `n` and `b`.
#[allow(dead_code)]
pub const SQL_ROSTER_ASSIGNMENT_VERSION_CONDITION: &str = concat!(
    "EXISTS(SELECT 1 FROM assignments a WHERE a.id=? AND a.version=? AND a.user_id=? AND a.role=? AND a.company_id=?\n",
    "         AND a.revoked_at IS NULL AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n",
    "         AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=?) OR (a.scope_kind='department' AND a.scope_node_id=?))\n",
    "         AND EXISTS(SELECT 1 FROM (SELECT \"id\", \"kind\", \"slug\", \"display_name\", \"parent_id\", \"company_id\", \"branch_id\", \"status\", \"hierarchy_revision\" FROM organization_nodes) c WHERE c.id=a.company_id AND c.status='active')\n",
    "         AND (a.scope_kind='holding' OR EXISTS(SELECT 1 FROM (SELECT \"id\", \"kind\", \"slug\", \"display_name\", \"parent_id\", \"company_id\", \"branch_id\", \"status\", \"hierarchy_revision\" FROM organization_nodes) n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.status='active'\n",
    "           AND (n.branch_id IS NULL OR EXISTS(SELECT 1 FROM (SELECT \"id\", \"kind\", \"slug\", \"display_name\", \"parent_id\", \"company_id\", \"branch_id\", \"status\", \"hierarchy_revision\" FROM organization_nodes) b WHERE b.id=n.branch_id AND b.company_id=a.company_id AND b.status='active')))))"
);

/// Retained `iam-current-authority` assertion condition
/// (`iamMutationGuards`, 21 predicate binds; version/session binds
/// are null on the thin header actor, exactly the retained
/// `?? null` branches).
pub const SQL_ROSTER_IAM_CONDITION: &str = "\n NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=?::text AND company_id=?::text AND user_id=?::text)\n AND (?::integer IS NULL OR EXISTS(SELECT 1 FROM assignments WHERE id=?::text AND version=?::bigint))\n AND iam_assignment_active(?::text,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n AND NOT EXISTS(SELECT 1 FROM iam_members m LEFT JOIN iam_identities i ON i.id=m.identity_id LEFT JOIN iam_connections c ON c.id=m.connection_id WHERE m.company_id=?::text AND m.user_id=?::text AND (m.status!='active' OR (?::integer IS NOT NULL AND m.version!=?::bigint) OR (m.login_policy='directory' AND (i.enabled IS DISTINCT FROM true OR c.status IS DISTINCT FROM 'active' OR i.observed_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint-300000))))\n AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=?::text AND user_id=?::text),0)=?::bigint)\n AND EXISTS(SELECT 1 FROM iam_roles WHERE id=?::text AND company_id IN ('*',?::text) AND status='active' AND (?::integer IS NULL OR published_revision=?::bigint))\n";

/// Retained `assignment` guard condition (`workflowAssignmentGuard`,
/// `pc_workflow_assignment_guard`).
pub const SQL_ROSTER_ASSIGNMENT_GUARD_CONDITION: &str = r#"EXISTS(SELECT 1 FROM assignments WHERE id=? AND user_id=? AND role=? AND company_id=? AND (scope_kind='holding' OR (scope_kind='branch' AND scope_node_id=?::text) OR (scope_kind='department' AND scope_node_id=?::text)) AND revoked_at IS NULL AND valid_from<=(floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_until>(floor(extract(epoch FROM clock_timestamp())*1000)::bigint))"#;

type RosterBoundQuery<'q> = sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>;

fn bind_roster_value(query: RosterBoundQuery<'_>, value: Value) -> RosterBoundQuery<'_> {
    match value {
        Value::Null => query.bind(Option::<&str>::None),
        Value::Bool(flag) => query.bind(flag),
        Value::Number(number) => match number.as_i64() {
            Some(integer) => query.bind(integer),
            None => query.bind(number.as_f64().unwrap_or(0.0)),
        },
        Value::String(text) => query.bind(text),
        other => query.bind(other.to_string()),
    }
}

/// `?` -> `$1..$n` renumbering (the guard planners keep the retained
/// `?` text; only this staging helper renders positional binds).
fn roster_renumber(sql: &str) -> String {
    let placeholders = sql.matches('?').count();
    let mut rendered = String::with_capacity(sql.len() + placeholders * 3);
    let mut parts = sql.split('?');
    rendered.push_str(parts.next().unwrap_or_default());
    for index in 1..=placeholders {
        rendered.push('$');
        rendered.push_str(&index.to_string());
        rendered.push_str(parts.next().unwrap_or_default());
    }
    rendered
}

fn roster_guard_error(error: sqlx::Error) -> BusinessError {
    // `command_assertions` carries CHECK(ok = 1): a false guard
    // predicate fails its INSERT with 23514, which the retained
    // replay-authority path surfaces as WORK_CONTEXT_CHANGED.
    if error
        .as_database_error()
        .and_then(|db| db.code())
        .as_deref()
        == Some("23514")
    {
        return BusinessError::new(
            FailureKind::Conflict,
            "WORK_CONTEXT_CHANGED",
            "Your work role changed. Reload and review before submitting.",
        );
    }
    unavailable()
}

async fn stage_roster_statement(
    connection: &mut PgConnection,
    sql: &str,
    values: Vec<Value>,
) -> Result<(), BusinessError> {
    if sql.matches('?').count() != values.len() {
        return Err(unavailable());
    }
    let rendered = roster_renumber(sql);
    let mut query = sqlx::query(AssertSqlSafe(rendered.as_str()));
    for value in values {
        query = bind_roster_value(query, value);
    }
    query
        .execute(&mut *connection)
        .await
        .map_err(roster_guard_error)?;
    Ok(())
}

async fn clear_roster_assertions(
    connection: &mut PgConnection,
    key: &str,
) -> Result<(), BusinessError> {
    sqlx::query(SQL_ROSTER_ASSERTION_CLEAR)
        .bind(key)
        .execute(&mut *connection)
        .await
        .map_err(roster_guard_error)?;
    Ok(())
}

/// One staged guard statement (`?` sql + positional values).
struct RosterGuardStatement {
    sql: String,
    values: Vec<Value>,
}

fn roster_assertion(
    key: &str,
    step: &'static str,
    condition: &str,
    args: Vec<Value>,
) -> RosterGuardStatement {
    let sql = format!(
        "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({condition}) THEN 1 ELSE 0 END)"
    );
    let mut values = Vec::with_capacity(args.len() + 2);
    values.push(Value::String(key.to_owned()));
    values.push(Value::String(step.to_owned()));
    values.extend(args);
    RosterGuardStatement { sql, values }
}

fn text_value(value: &str) -> Value {
    Value::String(value.to_owned())
}

fn opt_text(value: &Option<String>) -> Value {
    value.clone().map(Value::String).unwrap_or(Value::Null)
}

/// Guard plan for the thin header actor, in retained order:
/// work-context pair (empty without an authority envelope, exactly
/// the retained planner branch), the IAM fence, and — for the
/// commit path only (`nativePpCommit`) — the assignment guard.
/// Bind order mirrors `flow_http_bind`'s CommandActor/IamActor
/// conversion from the same header facts.
fn roster_guard_plan(
    actor: &RosterActor,
    key: &str,
    assignment_guard: bool,
) -> Vec<RosterGuardStatement> {
    let role = actor.role.as_deref().unwrap_or_default();
    let company = text_value(&actor.company_id);
    let user = text_value(&actor.user_id);
    let assignment = text_value(&actor.assignment_id);
    let null = || Value::Null;
    let mut plan = vec![roster_assertion(
        key,
        "iam-current-authority",
        SQL_ROSTER_IAM_CONDITION,
        vec![
            null(),
            company.clone(),
            user.clone(),
            null(),
            assignment.clone(),
            null(),
            assignment.clone(),
            company.clone(),
            user.clone(),
            null(),
            null(),
            null(),
            null(),
            null(),
            company.clone(),
            user.clone(),
            null(),
            text_value(role),
            company,
            null(),
            null(),
        ],
    )];
    if assignment_guard {
        plan.push(roster_assertion(
            key,
            "assignment",
            SQL_ROSTER_ASSIGNMENT_GUARD_CONDITION,
            vec![
                assignment,
                user,
                text_value(role),
                text_value(&actor.company_id),
                opt_text(&actor.branch_id),
                opt_text(&actor.department_id),
            ],
        ));
    }
    plan
}

/// Stage + execute the guard plan on the caller's connection, in
/// retained order (composition `stage_statement` shape).
async fn stage_roster_guards(
    connection: &mut PgConnection,
    actor: &RosterActor,
    key: &str,
    assignment_guard: bool,
) -> Result<(), BusinessError> {
    for statement in roster_guard_plan(actor, key, assignment_guard) {
        stage_roster_statement(&mut *connection, &statement.sql, statement.values).await?;
    }
    Ok(())
}

fn roster_quoted(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn roster_sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn roster_input_int(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_u64().map(|n| n.min(i64::MAX as u64) as i64))
        .or_else(|| {
            let number = value.as_f64()?;
            (number.fract() == 0.0 && number.abs() <= i64::MAX as f64).then_some(number as i64)
        })
}

fn roster_command_invalid() -> BusinessError {
    invalid("VALIDATION_FAILED", "Invalid roster command.")
}

fn parsed_field<'a>(input: &'a Value, key: &str) -> Result<Option<&'a Value>, BusinessError> {
    match input.get(key) {
        None => Ok(None),
        Some(Value::Null) => Err(roster_command_invalid()),
        Some(value) => Ok(Some(value)),
    }
}

fn parsed_string(input: &Value, key: &str, trim: bool) -> Result<Option<String>, BusinessError> {
    match parsed_field(input, key)? {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(if trim {
            text.trim().to_owned()
        } else {
            text.clone()
        })),
        Some(_) => Err(roster_command_invalid()),
    }
}

fn required_string(input: &Value, key: &str, trim: bool) -> Result<String, BusinessError> {
    parsed_string(input, key, trim)?.ok_or_else(roster_command_invalid)
}

fn parsed_int_field(input: &Value, key: &str) -> Result<Option<i64>, BusinessError> {
    match parsed_field(input, key)? {
        None => Ok(None),
        Some(value) => roster_input_int(value)
            .map(Some)
            .ok_or_else(roster_command_invalid),
    }
}

fn push_field(out: &mut String, first: &mut bool, fragment: String) {
    if !*first {
        out.push(',');
    }
    *first = false;
    out.push_str(&fragment);
}

/// The parsed command in `rosterCommandSchema` order with zod
/// defaults/trims applied — the exact object the retained
/// fingerprint hashes (`JSON.stringify` of the parsed input;
/// unknown keys stripped, absent optionals omitted).
pub fn roster_parsed_input_json(input: &Value) -> Result<String, BusinessError> {
    let bad = roster_command_invalid;
    let action = input
        .get("action")
        .and_then(Value::as_str)
        .ok_or_else(bad)?;
    let mut out = format!("{{\"action\":{}", roster_quoted(action));
    let mut first = false;
    match action {
        "template.save" => {
            push_field(
                &mut out,
                &mut first,
                format!(
                    "\"departmentId\":{}",
                    roster_quoted(&required_string(input, "departmentId", false)?)
                ),
            );
            if let Some(id) = parsed_string(input, "id", false)? {
                push_field(
                    &mut out,
                    &mut first,
                    format!("\"id\":{}", roster_quoted(&id)),
                );
            }
            if let Some(version) = parsed_int_field(input, "expectedVersion")? {
                push_field(
                    &mut out,
                    &mut first,
                    format!("\"expectedVersion\":{version}"),
                );
            }
            push_field(
                &mut out,
                &mut first,
                format!(
                    "\"name\":{}",
                    roster_quoted(&required_string(input, "name", true)?)
                ),
            );
            push_field(
                &mut out,
                &mut first,
                format!(
                    "\"startTime\":{}",
                    roster_quoted(&required_string(input, "startTime", false)?)
                ),
            );
            push_field(
                &mut out,
                &mut first,
                format!(
                    "\"endTime\":{}",
                    roster_quoted(&required_string(input, "endTime", false)?)
                ),
            );
            let capacity = parsed_int_field(input, "capacity")?.ok_or_else(bad)?;
            push_field(&mut out, &mut first, format!("\"capacity\":{capacity}"));
            let active = match parsed_field(input, "active")? {
                None => true,
                Some(value) => value.as_bool().ok_or_else(bad)?,
            };
            push_field(&mut out, &mut first, format!("\"active\":{active}"));
        }
        "week.create" => {
            push_field(
                &mut out,
                &mut first,
                format!(
                    "\"departmentId\":{}",
                    roster_quoted(&required_string(input, "departmentId", false)?)
                ),
            );
            push_field(
                &mut out,
                &mut first,
                format!(
                    "\"weekStart\":{}",
                    roster_quoted(&required_string(input, "weekStart", false)?)
                ),
            );
            let timezone = parsed_string(input, "timezone", false)?
                .unwrap_or_else(|| "Asia/Bangkok".to_owned());
            push_field(
                &mut out,
                &mut first,
                format!("\"timezone\":{}", roster_quoted(&timezone)),
            );
            if let Some(id) = parsed_string(input, "copyWeekId", false)? {
                push_field(
                    &mut out,
                    &mut first,
                    format!("\"copyWeekId\":{}", roster_quoted(&id)),
                );
            }
        }
        "week.publish" => {
            push_field(
                &mut out,
                &mut first,
                format!(
                    "\"id\":{}",
                    roster_quoted(&required_string(input, "id", false)?)
                ),
            );
            let version = parsed_int_field(input, "expectedVersion")?.ok_or_else(bad)?;
            push_field(
                &mut out,
                &mut first,
                format!("\"expectedVersion\":{version}"),
            );
        }
        "shift.save" => {
            push_field(
                &mut out,
                &mut first,
                format!(
                    "\"weekId\":{}",
                    roster_quoted(&required_string(input, "weekId", false)?)
                ),
            );
            let version = parsed_int_field(input, "expectedVersion")?.ok_or_else(bad)?;
            push_field(
                &mut out,
                &mut first,
                format!("\"expectedVersion\":{version}"),
            );
            if let Some(id) = parsed_string(input, "id", false)? {
                push_field(
                    &mut out,
                    &mut first,
                    format!("\"id\":{}", roster_quoted(&id)),
                );
            }
            if let Some(id) = parsed_string(input, "templateId", false)? {
                push_field(
                    &mut out,
                    &mut first,
                    format!("\"templateId\":{}", roster_quoted(&id)),
                );
            }
            push_field(
                &mut out,
                &mut first,
                format!(
                    "\"date\":{}",
                    roster_quoted(&required_string(input, "date", false)?)
                ),
            );
            push_field(
                &mut out,
                &mut first,
                format!(
                    "\"name\":{}",
                    roster_quoted(&required_string(input, "name", true)?)
                ),
            );
            push_field(
                &mut out,
                &mut first,
                format!(
                    "\"startTime\":{}",
                    roster_quoted(&required_string(input, "startTime", false)?)
                ),
            );
            push_field(
                &mut out,
                &mut first,
                format!(
                    "\"endTime\":{}",
                    roster_quoted(&required_string(input, "endTime", false)?)
                ),
            );
            let capacity = parsed_int_field(input, "capacity")?.ok_or_else(bad)?;
            push_field(&mut out, &mut first, format!("\"capacity\":{capacity}"));
            let people = parsed_field(input, "personIds")?
                .and_then(Value::as_array)
                .ok_or_else(bad)?;
            let mut ids = String::new();
            for (index, person) in people.iter().enumerate() {
                let text = person.as_str().ok_or_else(bad)?;
                if index > 0 {
                    ids.push(',');
                }
                ids.push_str(&roster_quoted(text));
            }
            push_field(&mut out, &mut first, format!("\"personIds\":[{ids}]"));
            let reason = parsed_string(input, "reason", true)?.unwrap_or_default();
            push_field(
                &mut out,
                &mut first,
                format!("\"reason\":{}", roster_quoted(&reason)),
            );
        }
        "shift.cancel" => {
            push_field(
                &mut out,
                &mut first,
                format!(
                    "\"id\":{}",
                    roster_quoted(&required_string(input, "id", false)?)
                ),
            );
            let version = parsed_int_field(input, "expectedVersion")?.ok_or_else(bad)?;
            push_field(
                &mut out,
                &mut first,
                format!("\"expectedVersion\":{version}"),
            );
            let reason = parsed_string(input, "reason", true)?.unwrap_or_default();
            push_field(
                &mut out,
                &mut first,
                format!("\"reason\":{}", roster_quoted(&reason)),
            );
        }
        "request.create" => {
            push_field(
                &mut out,
                &mut first,
                format!(
                    "\"kind\":{}",
                    roster_quoted(&required_string(input, "kind", false)?)
                ),
            );
            if let Some(id) = parsed_string(input, "sourceAssignmentId", false)? {
                push_field(
                    &mut out,
                    &mut first,
                    format!("\"sourceAssignmentId\":{}", roster_quoted(&id)),
                );
            }
            push_field(
                &mut out,
                &mut first,
                format!(
                    "\"targetShiftId\":{}",
                    roster_quoted(&required_string(input, "targetShiftId", false)?)
                ),
            );
            if let Some(id) = parsed_string(input, "targetAssignmentId", false)? {
                push_field(
                    &mut out,
                    &mut first,
                    format!("\"targetAssignmentId\":{}", roster_quoted(&id)),
                );
            }
            push_field(
                &mut out,
                &mut first,
                format!(
                    "\"reason\":{}",
                    roster_quoted(&required_string(input, "reason", true)?)
                ),
            );
        }
        "request.decide" => {
            push_field(
                &mut out,
                &mut first,
                format!(
                    "\"id\":{}",
                    roster_quoted(&required_string(input, "id", false)?)
                ),
            );
            let version = parsed_int_field(input, "expectedVersion")?.ok_or_else(bad)?;
            push_field(
                &mut out,
                &mut first,
                format!("\"expectedVersion\":{version}"),
            );
            push_field(
                &mut out,
                &mut first,
                format!(
                    "\"decision\":{}",
                    roster_quoted(&required_string(input, "decision", false)?)
                ),
            );
            let reason = parsed_string(input, "reason", true)?.unwrap_or_default();
            push_field(
                &mut out,
                &mut first,
                format!("\"reason\":{}", roster_quoted(&reason)),
            );
        }
        _ => return Err(bad()),
    }
    out.push('}');
    Ok(out)
}

/// Retained workflow fingerprint payload (`commands.ts`): actor,
/// assignment, role, authority, company, branch, department,
/// operation, recordId, input — with the thin header actor's
/// `"authority":null` (see module docs).
pub fn roster_fingerprint_payload(
    actor: &RosterActor,
    operation: &str,
    record_id: &str,
    input: &Value,
) -> Result<String, BusinessError> {
    let role = actor.role.as_deref().unwrap_or_default();
    let branch = match &actor.branch_id {
        Some(value) => roster_quoted(value),
        None => "null".to_owned(),
    };
    let department = match &actor.department_id {
        Some(value) => roster_quoted(value),
        None => "null".to_owned(),
    };
    Ok(format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":{},\"authority\":null,\"company\":{},\"branch\":{},\"department\":{},\"operation\":{},\"recordId\":{},\"input\":{}}}",
        roster_quoted(&actor.user_id),
        roster_quoted(&actor.assignment_id),
        roster_quoted(role),
        roster_quoted(&actor.company_id),
        branch,
        department,
        roster_quoted(operation),
        roster_quoted(record_id),
        roster_parsed_input_json(input)?,
    ))
}

pub fn roster_request_hash(
    actor: &RosterActor,
    operation: &str,
    record_id: &str,
    input: &Value,
) -> Result<String, BusinessError> {
    Ok(roster_sha256_hex(&roster_fingerprint_payload(
        actor, operation, record_id, input,
    )?))
}

/// Retained `IDEMPOTENCY_CONFLICT` (`replayCommand` mismatch).
pub fn roster_idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

/// Retained commit key gate (`nativePpCommit`):
/// `/^[a-zA-Z0-9:_.-]{8,180}$/`.
pub fn valid_roster_commit_key(key: &str) -> bool {
    (8..=180).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
}

fn roster_audit_id(key: &str) -> String {
    format!("pp-native-audit-{key}")
}

fn roster_outbox_id(key: &str) -> String {
    format!("pp-native-outbox-{key}")
}

async fn roster_receipt_row(
    connection: &mut PgConnection,
    key: &str,
    operation: &str,
    actor_id: &str,
    record_id: &str,
    company_id: &str,
    assignment_id: &str,
) -> Result<Option<(String, Option<String>)>, BusinessError> {
    let row = sqlx::query(SQL_ROSTER_RECEIPT_SELECT)
        .bind(key)
        .bind(operation)
        .bind(actor_id)
        .bind(record_id)
        .bind(company_id)
        .bind(assignment_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    match row {
        None => Ok(None),
        Some(row) => Ok(Some((
            row.try_get("request_hash").map_err(|_| unavailable())?,
            row.try_get::<Option<String>, _>("result_json")
                .map_err(|_| unavailable())?,
        ))),
    }
}

async fn roster_receipt_exists(
    connection: &mut PgConnection,
    key: &str,
) -> Result<bool, BusinessError> {
    let recalled: Option<i32> = sqlx::query_scalar(SQL_ROSTER_RECEIPT_EXISTS)
        .bind(key)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(recalled.is_some())
}

/// Production receipt port (`replayCommand` + `nativePpCommit`
/// parity) on the caller's connection: replay verifies the stored
/// fingerprint (mismatch is the retained 409
/// `IDEMPOTENCY_CONFLICT`); commit re-checks replay, stages the
/// commit guards (IAM fence + assignment guard), writes the
/// receipt/audit/outbox ledger, then clears the command's
/// assertions — all in the caller's transaction, so a guard or
/// ledger failure rolls the engine writes back with it.
#[derive(Clone)]
pub struct PgRosterReceiptPort;

impl PgRosterReceiptPort {
    pub fn new() -> Self {
        Self
    }
}

impl Default for PgRosterReceiptPort {
    fn default() -> Self {
        Self::new()
    }
}

impl RosterReceiptPort for PgRosterReceiptPort {
    fn replay<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a RosterActor,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        input: &'a Value,
    ) -> RosterPortFuture<'a, Option<Value>> {
        Box::pin(async move {
            let Some((stored_hash, result_json)) = roster_receipt_row(
                &mut *connection,
                key,
                operation,
                &actor.user_id,
                record_id,
                &actor.company_id,
                &actor.assignment_id,
            )
            .await?
            else {
                if roster_receipt_exists(&mut *connection, key).await? {
                    return Err(roster_idempotency_conflict());
                }
                return Ok(None);
            };
            let expected = roster_request_hash(actor, operation, record_id, input)?;
            if stored_hash != expected {
                return Err(roster_idempotency_conflict());
            }
            // Retained replay-authority revalidation is a no-op on
            // the thin actor (no authority envelope, no queued IAM
            // version); see module docs.
            let result_json = result_json.ok_or_else(unavailable)?;
            let result: Value = serde_json::from_str(&result_json).map_err(|_| unavailable())?;
            Ok(Some(result))
        })
    }

    fn commit<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: RosterCommitRequest<'a>,
    ) -> RosterPortFuture<'a, ()> {
        Box::pin(async move {
            let RosterCommitRequest {
                actor,
                key,
                operation,
                input,
                record_id,
                version,
                result,
                scope,
            } = request;
            if !valid_roster_commit_key(key) {
                return Err(BusinessError::new(
                    FailureKind::InvalidInput,
                    "COMMAND_KEY_REQUIRED",
                    "Use a valid Idempotency-Key for this action.",
                ));
            }
            let request_hash = roster_request_hash(actor, operation, record_id, input)?;
            if let Some((stored_hash, _)) = roster_receipt_row(
                &mut *connection,
                key,
                operation,
                &actor.user_id,
                record_id,
                &scope.company_id,
                &actor.assignment_id,
            )
            .await?
            {
                if stored_hash != request_hash {
                    return Err(roster_idempotency_conflict());
                }
                // Retained commit returns the prior result untouched.
                return Ok(());
            }
            if roster_receipt_exists(&mut *connection, key).await? {
                return Err(roster_idempotency_conflict());
            }
            stage_roster_guards(&mut *connection, actor, key, true).await?;
            // Retained authority envelope with the commit scope
            // applied last (`...scope` wins); thin actor omits the
            // `iam`/authority spreads.
            let authority = json!({
                "role": actor.role.as_deref().unwrap_or_default(),
                "assignmentId": actor.assignment_id,
                "companyId": scope.company_id,
                "branchId": scope.branch_id,
                "departmentId": scope.department_id,
            });
            let authority_json = authority.to_string();
            let result_json = result.to_string();
            let now = now_ms();
            let changed = sqlx::query(SQL_ROSTER_RECEIPT_INSERT)
                .bind(key)
                .bind(operation)
                .bind(&actor.user_id)
                .bind(&request_hash)
                .bind(record_id)
                .bind(&result_json)
                .bind(now)
                .bind(&authority_json)
                .execute(&mut *connection)
                .await
                .map_err(|_| unavailable())?
                .rows_affected();
            if changed != 1 {
                return Err(roster_idempotency_conflict());
            }
            sqlx::query(SQL_ROSTER_AUDIT_INSERT)
                .bind(roster_audit_id(key))
                .bind(key)
                .bind(&actor.user_id)
                .bind(&actor.assignment_id)
                .bind(operation)
                .bind("roster")
                .bind(record_id)
                .bind(version)
                .bind(now)
                .bind(&authority_json)
                .execute(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            sqlx::query(SQL_ROSTER_OUTBOX_INSERT)
                .bind(roster_outbox_id(key))
                .bind(key)
                .bind(operation)
                .bind("roster")
                .bind(record_id)
                .bind(version)
                .bind(&result_json)
                .bind(now)
                .execute(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            clear_roster_assertions(&mut *connection, key).await?;
            Ok(())
        })
    }
}

/// Production guard port (`requireCurrentRosterAuthority` guard
/// batch parity): stage + execute the work/IAM fences on the
/// caller's connection under `key`, then clear that key's
/// assertions. The work pair is empty on the thin actor (see
/// module docs); the IAM fence binds null session/versions.
#[derive(Clone)]
pub struct PgRosterGuardPort;

impl PgRosterGuardPort {
    pub fn new() -> Self {
        Self
    }
}

impl Default for PgRosterGuardPort {
    fn default() -> Self {
        Self::new()
    }
}

impl RosterGuardPort for PgRosterGuardPort {
    fn authority_guards<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a RosterActor,
        key: &'a str,
    ) -> RosterPortFuture<'a, ()> {
        Box::pin(async move {
            stage_roster_guards(&mut *connection, actor, key, false).await?;
            clear_roster_assertions(&mut *connection, key).await
        })
    }
}

/// Production `rosterPurchasedAccess` port (TS
/// `adapters/roster-purchases.ts:32-39`): disabled returns `None`
/// (no `purchase` field, actions untouched); shadow/enforced check
/// `people.workforce` for `history`, require the current roster
/// assignment authority (lock + composition guard effects), then
/// return `{newWork, settleExisting, history, revision}` in that
/// key order. A gate error fails the GET before any roster row is
/// read, exactly as retained.
pub struct PgRosterPurchasePort {
    pool: DatabasePool,
    guards: Arc<dyn RosterGuardPort>,
}

impl PgRosterPurchasePort {
    pub fn new(pool: DatabasePool, guards: Arc<dyn RosterGuardPort>) -> Self {
        Self { pool, guards }
    }
}

impl RosterPurchasePort for PgRosterPurchasePort {
    fn purchased_access<'a>(&'a self, actor: &'a RosterActor) -> RosterFuture<'a, Option<Value>> {
        let pool = self.pool.clone();
        let guards = self.guards.clone();
        let actor = actor.clone();
        Box::pin(async move {
            let mode = people_enforcement_mode()?;
            if mode == PackageEnforcementMode::Disabled {
                return Ok(None);
            }
            let company = company_id(&actor)?;
            let catalogue = catalogue()?;
            let unit = PgUnitOfWork::new(pool);
            let result = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    let guards = guards.clone();
                    let company = company.clone();
                    Box::pin(async move {
                        let now = TimestampMillis::new(now_ms());
                        let mut reader = PgCapabilityDecisionReader::new(
                            company.clone(),
                            &mut *connection,
                            catalogue,
                        );
                        reader
                            .require(ROSTER_CAPABILITY, CapabilityPurpose::History, mode, now)
                            .await?;
                        require_roster_authority_lock(&mut *connection, &actor, now.get()).await?;
                        let key = format!("roster-read:{}", uuid::Uuid::new_v4());
                        guards
                            .authority_guards(&mut *connection, &actor, &key)
                            .await
                            .map_err(PgTransactionError::Business)?;
                        let access = PgCapabilityDecisionReader::new(
                            company_id(&actor).map_err(PgTransactionError::Business)?,
                            &mut *connection,
                            catalogue,
                        )
                        .access(ROSTER_CAPABILITY, mode, now)
                        .await?;
                        Ok(Some(json!({
                            "newWork": access.new_work,
                            "settleExisting": access.settle_existing,
                            "history": access.history,
                            "revision": access.revision,
                        })))
                    })
                })
                .await;
            match result {
                Ok(value) => Ok(value),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(unavailable()),
            }
        })
    }
}

/// Fail-closed error for the not-yet-bound purchase-boundary steps
/// (prime/run + company read locks) in non-disabled modes. TS would
/// run them inside `withRosterPurchasedTransaction`; no Rust
/// Commercial equivalent exists in this crate's graph yet, so the
/// command refuses before any roster row is written.
fn purchase_boundary_unavailable() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Unavailable,
        "PEOPLE_PAYROLL_ROSTER_UNAVAILABLE",
        "The native People Payroll roster service is unavailable.",
    )
}

async fn department_branch(
    connection: &mut PgConnection,
    actor: &RosterActor,
    department_id: &str,
) -> Result<Option<String>, BusinessError> {
    sqlx::query_scalar::<_, Option<String>>(SQL_ROSTER_DEPARTMENT_BRANCH)
        .bind(department_id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())
        .map(|o| o.flatten())
}

/// Production `rosterCommand` port (TS `adapters/people-roster.ts`
/// `transaction` port + `application/people-roster.ts`
/// `rosterCommand`/`applyCommand`): receipt replay, owner engine,
/// receipt commit — in that order, on one serializable unit of work
/// (`PgUnitOfWork` retries serialization failures, recomputing every
/// check, as retained). Disabled mode is the plain transaction.
/// Non-disabled modes run the capability check and then fail closed
/// at the unbound purchase-boundary step (see module docs); they
/// never skip it.
pub struct PgRosterCommandPort {
    pool: DatabasePool,
    receipts: Arc<dyn RosterReceiptPort>,
    guards: Arc<dyn RosterGuardPort>,
}

impl PgRosterCommandPort {
    pub fn new(
        pool: DatabasePool,
        receipts: Arc<dyn RosterReceiptPort>,
        guards: Arc<dyn RosterGuardPort>,
    ) -> Self {
        Self {
            pool,
            receipts,
            guards,
        }
    }
}

impl RosterCommandPort for PgRosterCommandPort {
    fn command<'a>(
        &'a self,
        actor: &'a RosterActor,
        body: &'a Value,
        key: &'a str,
    ) -> RosterFuture<'a, Value> {
        let pool = self.pool.clone();
        let receipts = self.receipts.clone();
        let guards = self.guards.clone();
        let actor = actor.clone();
        let body = body.clone();
        let key = key.to_owned();
        Box::pin(async move {
            validate_roster_command(&body)?;
            let operation = roster_operation(&body);
            let record_id = roster_record_id(&body, &key);
            let action = body
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let mode = people_enforcement_mode()?;
            let unit = PgUnitOfWork::new(pool);
            let result = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    let body = body.clone();
                    let key = key.clone();
                    let operation = operation.clone();
                    let record_id = record_id.clone();
                    let action = action.clone();
                    let receipts = receipts.clone();
                    let guards = guards.clone();
                    Box::pin(async move {
                        if mode == PackageEnforcementMode::Disabled {
                            if let Some(prior) = receipts
                                .replay(
                                    &mut *connection,
                                    &actor,
                                    &key,
                                    &operation,
                                    &record_id,
                                    &body,
                                )
                                .await
                                .map_err(PgTransactionError::Business)?
                            {
                                return Ok(prior);
                            }
                            let outcome =
                                crate::adapters::native_r3_roster::apply_roster_command_on(
                                    &mut *connection,
                                    &actor,
                                    &body,
                                    &key,
                                )
                                .await
                                .map_err(PgTransactionError::Business)?;
                            let version = outcome
                                .result
                                .get("version")
                                .and_then(Value::as_i64)
                                .unwrap_or_default();
                            let branch_id =
                                department_branch(&mut *connection, &actor, &outcome.department_id)
                                    .await
                                    .map_err(PgTransactionError::Business)?;
                            if branch_id.is_none() && !outcome.department_id.is_empty() {
                                return Err(PgTransactionError::Business(scope_error()));
                            }
                            let scope = RosterReceiptScope {
                                company_id: actor.company_id.clone(),
                                branch_id,
                                department_id: outcome.department_id.clone(),
                            };
                            receipts
                                .commit(
                                    &mut *connection,
                                    RosterCommitRequest {
                                        actor: &actor,
                                        key: &key,
                                        operation: &operation,
                                        input: &body,
                                        record_id: &outcome.record_id,
                                        version,
                                        result: &outcome.result,
                                        scope: &scope,
                                    },
                                )
                                .await
                                .map_err(PgTransactionError::Business)?;
                            return Ok(outcome.result);
                        }
                        // Non-disabled parity order (TS
                        // `withRosterPurchasedTransaction`): receipt-prior
                        // lookup picks the capability purpose, then the
                        // capability check refuses an unpurchased company.
                        let prior = receipts
                            .replay(
                                &mut *connection,
                                &actor,
                                &key,
                                &operation,
                                &record_id,
                                &body,
                            )
                            .await
                            .map_err(PgTransactionError::Business)?;
                        let purpose = if prior.is_some() {
                            CapabilityPurpose::History
                        } else {
                            roster_capability_purpose(&action)
                        };
                        let now = TimestampMillis::new(now_ms());
                        PgCapabilityDecisionReader::new(
                            company_id(&actor).map_err(PgTransactionError::Business)?,
                            &mut *connection,
                            catalogue().map_err(PgTransactionError::Business)?,
                        )
                        .require(ROSTER_CAPABILITY, purpose, mode, now)
                        .await?;
                        // Prime/run purchase boundary + company purchase
                        // read locks: no Rust Commercial surface exists
                        // yet (see module docs). Fail closed here,
                        // after the capability refusal above and before
                        // any roster write — never skip the boundary.
                        let _ = &guards;
                        Err(PgTransactionError::Business(purchase_boundary_unavailable()))
                    })
                })
                .await;
            match result {
                Ok(value) => Ok(value),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(unavailable()),
            }
        })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn operation_and_record_id_match_retained_derivations() {
        let body = json!({"action": "week.publish", "id": "wk-1"});
        assert_eq!(roster_operation(&body), "roster.week.publish");
        assert_eq!(roster_record_id(&body, "key-1"), "wk-1");
        let body = json!({"action": "shift.save"});
        assert_eq!(roster_operation(&body), "roster.shift.save");
        assert_eq!(roster_record_id(&body, "key-1"), "roster-key-1");
        let body = json!({"action": "week.create", "id": "stray-1"});
        assert_eq!(roster_record_id(&body, "key-1"), "roster-key-1");
        let body = json!({"action": "request.create", "id": "stray-1"});
        assert_eq!(roster_record_id(&body, "key-1"), "roster-key-1");
        let body = json!({"action": "template.save", "id": "t-1"});
        assert_eq!(roster_record_id(&body, "key-1"), "t-1");
    }

    #[test]
    fn capability_purpose_settles_only_cancel_and_decide() {
        assert_eq!(
            roster_capability_purpose("shift.cancel"),
            CapabilityPurpose::SettleExisting
        );
        assert_eq!(
            roster_capability_purpose("request.decide"),
            CapabilityPurpose::SettleExisting
        );
        assert_eq!(
            roster_capability_purpose("week.create"),
            CapabilityPurpose::NewWork
        );
        assert_eq!(
            roster_capability_purpose("request.create"),
            CapabilityPurpose::NewWork
        );
    }

    #[test]
    fn authority_lock_sql_binds_eight_in_retained_order() {
        for (index, needle) in [
            "id=$1",
            "user_id=$2",
            "role=$3",
            "company_id=$4",
            "valid_from<=$5",
            "valid_until>$6",
            "branch_id=$8",
            "FOR SHARE",
        ]
        .into_iter()
        .enumerate()
        {
            assert!(
                SQL_ROSTER_AUTHORITY_LOCK.contains(needle),
                "bind {index}: {needle}"
            );
        }
        assert!(!SQL_ROSTER_AUTHORITY_LOCK.contains('?'));
        assert_eq!(
            SQL_ROSTER_CONSTRAINTS_IMMEDIATE,
            "SET CONSTRAINTS ALL IMMEDIATE"
        );
    }

    fn roster_actor() -> RosterActor {
        RosterActor {
            company_id: "company".into(),
            user_id: "tester-user".into(),
            assignment_id: "a-tester".into(),
            permissions: Vec::new(),
            role: Some("plain-role".into()),
            branch_id: Some("branch-1".into()),
            department_id: None,
        }
    }

    #[test]
    fn parsed_input_orders_defaults_and_trims() {
        // template.save: trimmed name, active defaults true, absent
        // optionals omitted, unknown keys stripped.
        let body = json!({
            "action": "template.save", "departmentId": "dept-a",
            "name": "  Morning  ", "startTime": "09:00", "endTime": "17:00",
            "capacity": 3, "extra": "ignored"
        });
        assert_eq!(
            roster_parsed_input_json(&body).unwrap(),
            "{\"action\":\"template.save\",\"departmentId\":\"dept-a\",\"name\":\"Morning\",\"startTime\":\"09:00\",\"endTime\":\"17:00\",\"capacity\":3,\"active\":true}"
        );
        // week.create: timezone defaults to Asia/Bangkok.
        let body =
            json!({"action": "week.create", "departmentId": "dept-a", "weekStart": "2026-11-23"});
        assert_eq!(
            roster_parsed_input_json(&body).unwrap(),
            "{\"action\":\"week.create\",\"departmentId\":\"dept-a\",\"weekStart\":\"2026-11-23\",\"timezone\":\"Asia/Bangkok\"}"
        );
        // shift.save: reason defaults to trimmed "", personIds in order.
        let body = json!({
            "action": "shift.save", "weekId": "week-1", "expectedVersion": 2,
            "date": "2026-11-23", "name": " Shift ", "startTime": "09:00",
            "endTime": "17:00", "capacity": 1, "personIds": ["p-2", "p-1"]
        });
        assert_eq!(
            roster_parsed_input_json(&body).unwrap(),
            "{\"action\":\"shift.save\",\"weekId\":\"week-1\",\"expectedVersion\":2,\"date\":\"2026-11-23\",\"name\":\"Shift\",\"startTime\":\"09:00\",\"endTime\":\"17:00\",\"capacity\":1,\"personIds\":[\"p-2\",\"p-1\"],\"reason\":\"\"}"
        );
        // request.decide: integral floats render as JS integers.
        let body = json!({"action": "request.decide", "id": "req-1", "expectedVersion": 2.0, "decision": "approve", "reason": "  ok "});
        assert_eq!(
            roster_parsed_input_json(&body).unwrap(),
            "{\"action\":\"request.decide\",\"id\":\"req-1\",\"expectedVersion\":2,\"decision\":\"approve\",\"reason\":\"ok\"}"
        );
        assert!(roster_parsed_input_json(&json!({"action": "bogus"})).is_err());
    }

    #[test]
    fn fingerprint_payload_and_hash_pin_thin_actor() {
        let actor = roster_actor();
        let input = json!({"action": "week.publish", "id": "week-1", "expectedVersion": 2});
        let payload =
            roster_fingerprint_payload(&actor, "roster.week.publish", "week-1", &input).unwrap();
        assert_eq!(
            payload,
            "{\"actor\":\"tester-user\",\"assignment\":\"a-tester\",\"role\":\"plain-role\",\"authority\":null,\"company\":\"company\",\"branch\":\"branch-1\",\"department\":null,\"operation\":\"roster.week.publish\",\"recordId\":\"week-1\",\"input\":{\"action\":\"week.publish\",\"id\":\"week-1\",\"expectedVersion\":2}}"
        );
        assert_eq!(
            roster_request_hash(&actor, "roster.week.publish", "week-1", &input).unwrap(),
            roster_sha256_hex(&payload)
        );
        // Raw key order and an absent role must not change the hash
        // inputs beyond the bound thin fields.
        let shuffled = json!({"expectedVersion": 2, "id": "week-1", "action": "week.publish"});
        let mut thin = roster_actor();
        thin.role = None;
        thin.branch_id = None;
        assert_ne!(
            roster_request_hash(&thin, "roster.week.publish", "week-1", &shuffled).unwrap(),
            roster_request_hash(&actor, "roster.week.publish", "week-1", &input).unwrap()
        );
    }

    #[test]
    fn guard_plan_binds_and_renumber_match_planners() {
        let actor = roster_actor();
        // Authority path: IAM fence only (work pair empty thin).
        let plan = roster_guard_plan(&actor, "roster-read:key-1", false);
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].values.len(), 23);
        assert_eq!(plan[0].values[0], json!("roster-read:key-1"));
        assert_eq!(plan[0].values[1], json!("iam-current-authority"));
        assert_eq!(plan[0].values[2], Value::Null);
        assert_eq!(plan[0].values[19], json!("plain-role"));
        // Commit path adds the assignment guard (6 binds + key/step).
        let plan = roster_guard_plan(&actor, "cmd-key-0001", true);
        assert_eq!(plan.len(), 2);
        assert_eq!(plan[1].values.len(), 8);
        assert_eq!(plan[1].values[1], json!("assignment"));
        assert_eq!(plan[1].values[6], json!("branch-1"));
        assert_eq!(plan[1].values[7], Value::Null);
        for statement in &plan {
            assert_eq!(
                roster_renumber(&statement.sql).matches('$').count(),
                statement.values.len()
            );
        }
        assert_eq!(roster_renumber("VALUES(?,?,?)"), "VALUES($1,$2,$3)");
        // Retained fragment placeholder counts.
        assert_eq!(SQL_ROSTER_WORK_CONTEXT_CONDITION.matches('?').count(), 6);
        assert_eq!(
            SQL_ROSTER_ASSIGNMENT_VERSION_CONDITION.matches('?').count(),
            7
        );
        assert_eq!(SQL_ROSTER_IAM_CONDITION.matches('?').count(), 21);
        assert_eq!(
            SQL_ROSTER_ASSIGNMENT_GUARD_CONDITION.matches('?').count(),
            6
        );
    }

    #[test]
    fn commit_key_gate_and_error_shapes_match_retained() {
        assert!(valid_roster_commit_key("cmd-key-0001"));
        assert!(valid_roster_commit_key("Ab3:_.-xyz"));
        assert!(!valid_roster_commit_key("short"));
        assert!(!valid_roster_commit_key("has space in key"));
        assert!(!valid_roster_commit_key(&"a".repeat(181)));
        let conflict = roster_idempotency_conflict();
        assert_eq!(conflict.code, "IDEMPOTENCY_CONFLICT");
        assert_eq!(conflict.kind, FailureKind::Conflict);
        assert!(SQL_ROSTER_RECEIPT_INSERT.contains("ON CONFLICT(command_id) DO NOTHING"));
        assert!(SQL_ROSTER_RECEIPT_SELECT.contains("command_id=$1"));
        assert!(SQL_ROSTER_RECEIPT_SELECT.contains("operation=$2"));
        assert!(SQL_ROSTER_RECEIPT_SELECT.contains("actor_id=$3"));
        assert!(SQL_ROSTER_RECEIPT_SELECT.contains("record_id=$4"));
        assert!(
            SQL_ROSTER_RECEIPT_SELECT.contains("authority_json::jsonb->>'companyId'=$5")
        );
        assert!(
            SQL_ROSTER_RECEIPT_SELECT.contains("authority_json::jsonb->>'assignmentId'=$6")
        );
        assert!(!SQL_ROSTER_RECEIPT_SELECT.contains('?'));
        assert_eq!(roster_audit_id("k"), "pp-native-audit-k");
        assert_eq!(roster_outbox_id("k"), "pp-native-outbox-k");
        assert_eq!(
            SQL_ROSTER_ASSERTION_CLEAR,
            "DELETE FROM command_assertions WHERE command_id=$1"
        );
    }

    async fn roster_receipt_setup(pool: &DatabasePool) {
        use erpx_platform_runtime_server::public::postgres::{
            MigrationTrack, load_migrations, migrate_database,
        };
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
             ('*','plain-role','Plain',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','plain-role',1,'[]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-tester','tester-user','company','Tester User','TH','active',1,'fixture',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,level_id,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-tester','p-tester','company','branch-1','dept-a','employee','salaried','active','2000-01-01','2999-12-31',NULL,NULL,'Staff','THB',1,'fixture',0,0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-tester','tester-user','plain-role','[]','company','branch-1',0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES \
             ('company','tester-user','local:tester-user','p-tester','active','local',1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn receipt_commit_replay_and_guard_staging() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        use erpx_platform_runtime_server::public::postgres::DatabasePool;
        fixture::with_database(2, |pool| async move {
            roster_receipt_setup(&pool).await;
            let actor = roster_actor();
            let input = json!({"action": "week.publish", "id": "week-1", "expectedVersion": 2});
            let result = json!({"id": "week-1", "version": 3});
            let scope = RosterReceiptScope {
                company_id: "company".into(),
                branch_id: Some("branch-1".into()),
                department_id: "dept-a".into(),
            };
            let key = "roster-week-publish-0001";
            let receipts = PgRosterReceiptPort::new();
            let unit = PgUnitOfWork::new(pool.clone());
            let committed = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                    let actor = actor.clone();
                    let input = input.clone();
                    let result = result.clone();
                    let scope = scope.clone();
                    let receipts = receipts.clone();
                    Box::pin(async move {
                        receipts
                            .commit(
                                &mut *connection,
                                RosterCommitRequest {
                                    actor: &actor,
                                    key,
                                    operation: "roster.week.publish",
                                    input: &input,
                                    record_id: "week-1",
                                    version: 3,
                                    result: &result,
                                    scope: &scope,
                                },
                            )
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await;
            assert!(matches!(committed, Ok(())));
            // Replay returns the stored result; a tampered input is
            // the retained IDEMPOTENCY_CONFLICT.
            let replayed = PgUnitOfWork::new(pool.clone())
                .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                    let actor = actor.clone();
                    let input = input.clone();
                    let receipts = receipts.clone();
                    Box::pin(async move {
                        receipts
                            .replay(
                                &mut *connection,
                                &actor,
                                key,
                                "roster.week.publish",
                                "week-1",
                                &input,
                            )
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await;
            assert_eq!(replayed.unwrap(), Some(result.clone()));
            let tampered = json!({"action": "week.publish", "id": "week-1", "expectedVersion": 99});
            let conflicted = PgUnitOfWork::new(pool.clone())
                .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                    let actor = actor.clone();
                    let tampered = tampered.clone();
                    let receipts = receipts.clone();
                    Box::pin(async move {
                        receipts
                            .replay(
                                &mut *connection,
                                &actor,
                                key,
                                "roster.week.publish",
                                "week-1",
                                &tampered,
                            )
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await;
            match conflicted.unwrap_err() {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "IDEMPOTENCY_CONFLICT")
                }
                PgTransactionError::Persistence(_) => panic!("unexpected persistence error"),
            }
            let mut other_company = actor.clone();
            other_company.company_id = "company-2".into();
            let cross_company = PgUnitOfWork::new(pool.clone())
                .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                    let other_company = other_company.clone();
                    let input = input.clone();
                    let receipts = receipts.clone();
                    Box::pin(async move {
                        receipts
                            .replay(
                                &mut *connection,
                                &other_company,
                                key,
                                "roster.week.publish",
                                "week-1",
                                &input,
                            )
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await;
            match cross_company.unwrap_err() {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "IDEMPOTENCY_CONFLICT")
                }
                PgTransactionError::Persistence(_) => panic!("unexpected persistence error"),
            }
            let mut other_user = actor.clone();
            other_user.user_id = "other-user".into();
            let cross_user = PgUnitOfWork::new(pool.clone())
                .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                    let other_user = other_user.clone();
                    let input = input.clone();
                    let receipts = receipts.clone();
                    Box::pin(async move {
                        receipts
                            .replay(
                                &mut *connection,
                                &other_user,
                                key,
                                "roster.week.publish",
                                "week-1",
                                &input,
                            )
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await;
            match cross_user.unwrap_err() {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "IDEMPOTENCY_CONFLICT")
                }
                PgTransactionError::Persistence(_) => panic!("unexpected persistence error"),
            }
            let generated_key = "roster-week-create-0001";
            let generated_input = json!({"action": "week.create", "departmentId": "dept-a", "weekStart": "2026-11-23"});
            let generated_record = roster_record_id(&generated_input, generated_key);
            let generated_result = json!({"id": generated_record.clone(), "version": 1});
            let generated = PgUnitOfWork::new(pool.clone())
                .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                    let actor = actor.clone();
                    let generated_input = generated_input.clone();
                    let generated_result = generated_result.clone();
                    let generated_record = generated_record.clone();
                    let scope = scope.clone();
                    let receipts = receipts.clone();
                    Box::pin(async move {
                        receipts
                            .commit(
                                &mut *connection,
                                RosterCommitRequest {
                                    actor: &actor,
                                    key: generated_key,
                                    operation: "roster.week.create",
                                    input: &generated_input,
                                    record_id: &generated_record,
                                    version: 1,
                                    result: &generated_result,
                                    scope: &scope,
                                },
                            )
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await;
            assert!(matches!(generated, Ok(())));
            let stray_input = json!({"action": "week.create", "departmentId": "dept-a", "weekStart": "2026-11-23", "id": "stray-1"});
            let stray_record = roster_record_id(&stray_input, generated_key);
            assert_eq!(stray_record, generated_record);
            let generated_replay = PgUnitOfWork::new(pool.clone())
                .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                    let actor = actor.clone();
                    let stray_input = stray_input.clone();
                    let stray_record = stray_record.clone();
                    let receipts = receipts.clone();
                    Box::pin(async move {
                        receipts
                            .replay(
                                &mut *connection,
                                &actor,
                                generated_key,
                                "roster.week.create",
                                &stray_record,
                                &stray_input,
                            )
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await;
            assert_eq!(generated_replay.unwrap(), Some(generated_result.clone()));
            // Ledger rows landed; assertions were cleared at commit.
            let receipt_count: i64 =
                sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id=$1")
                    .bind(key)
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
            assert_eq!(receipt_count, 1);
            let audit_count: i64 =
                sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE id=$1")
                    .bind(roster_audit_id(key))
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
            assert_eq!(audit_count, 1);
            let assertion_count: i64 =
                sqlx::query_scalar("SELECT count(*) FROM command_assertions WHERE command_id=$1")
                    .bind(key)
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
            assert_eq!(assertion_count, 0);
            // Guard port stages + clears on its own key.
            let guards = PgRosterGuardPort::new();
            let guarded = PgUnitOfWork::new(pool.clone())
                .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                    let actor = actor.clone();
                    let guards = guards.clone();
                    Box::pin(async move {
                        guards
                            .authority_guards(&mut *connection, &actor, "roster-read:guard-db-0001")
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await;
            assert!(matches!(guarded, Ok(())));
            // A role with no active IAM role row fails the fence
            // with the retained work-context-changed conflict.
            let mut bad = actor.clone();
            bad.role = Some("missing-role".into());
            let denied = PgUnitOfWork::new(pool.clone())
                .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                    let bad = bad.clone();
                    let guards = guards.clone();
                    Box::pin(async move {
                        guards
                            .authority_guards(&mut *connection, &bad, "roster-read:guard-db-0002")
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await;
            match denied.unwrap_err() {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "WORK_CONTEXT_CHANGED")
                }
                PgTransactionError::Persistence(_) => panic!("unexpected persistence error"),
            }
        })
        .await;
    }
}
