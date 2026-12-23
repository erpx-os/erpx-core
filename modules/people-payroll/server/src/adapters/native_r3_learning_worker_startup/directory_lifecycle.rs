//! P-12/P-13 owner writers for the worker-startup family (r16w79 §7):
//! the directory write (`saveDirectoryPerson`, placementOnly binding
//! arm) and the placement lifecycle writers (preview / submit /
//! cancel, `placementOnly=true`) on the caller's Holding transaction.
//! Composition owns the unit (sealed actor, locks, purchases, proof
//! inserts); these ports own the people-payroll reads, guards,
//! staged effects and the workflow command ledger framing
//! (`PgCommandLedger::execute`, fingerprint input substituted from
//! the unit binding exactly as `projectWorkerNativeCommands` does).
//!
//! Scope is the closed worker-startup arm only: directory input is
//! the engine-built profile (recommendations pinned off by
//! `valid_profile`), lifecycle input is the engine
//! `placement_input` (kind onboarding, expectedVersion 0). Legacy-case
//! supersede consumption, outgoing kinds, clearance tasks and
//! recommendation acceptance have no binding parameter in the §7
//! signatures and fail closed where reachable. The Identity account
//! email read (`pc_directory_user_email`) runs on the control
//! database in TS; the engine already verified the linked account
//! email against its P-7 subject read, so the port keeps the
//! holding-side member-link guard and the current-user mismatch
//! check (see lane report).

use super::domain::{conflict, invalid, unavailable};
use super::engine::{
    OP_DIRECTORY_CREATE, OP_DIRECTORY_UPDATE, OP_LIFECYCLE_CANCEL, OP_LIFECYCLE_SUBMIT,
};
use super::pg_backend::{PgWsBackend, WsUnitIdentity, WsUnitRegistry};
use crate::adapters::native_command_sql::statement as command_statement;
use crate::adapters::native_guard_sql::{
    PP_GUARD_HR_ENGAGEMENT_VERSION, PP_GUARD_LIFECYCLE_CASE_VERSION_CURRENT,
    PP_GUARD_LIFECYCLE_CASE_NOOP, PP_GUARD_LIFECYCLE_OPEN_CASE, PP_GUARD_PEOPLE_ACTIVE_VERSION,
    PP_GUARD_PEOPLE_EMAIL_UNIQUE, PP_GUARD_PEOPLE_MANAGER_OPTIONAL, guard_statement,
};
use crate::adapters::native_read_sql::{
    RD_LIFECYCLE_ACTIVE_CASE, RD_LIFECYCLE_CASE_ROW, RD_LIFECYCLE_ENGAGEMENT_PERSON,
    RD_LIFECYCLE_LEGACY_CASE_ROW, RD_LIFECYCLE_SETTINGS_DEFINITION,
    RD_ORG_POSITION_PACKAGE_BY_POSITION, read_statement,
};
use erpx_platform_runtime_server::public::postgres::{
    PersistenceError, PgTransactionError,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, IdentifierSource, RecordId,
    TimestampMillis, UserId,
};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandDisposition, CommandEventScope, CommandField, CommandJson,
    PgCommandAuthority, PgCommandLedger, PgOwnerCommandEffects, WorkAuthority, WorkflowOutput,
    WorkflowRequest,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Column, Connection, PgConnection, Row};
use std::time::{SystemTime, UNIX_EPOCH};

type TxErr = PgTransactionError<BusinessError>;

fn biz(error: TxErr) -> BusinessError {
    match error {
        TxErr::Business(error) => error,
        TxErr::Persistence(_) => unavailable(),
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or_default()
}

fn today_of(now: i64) -> String {
    // UTC calendar date (TS `new Date(now).toISOString().slice(0,10)`).
    let days = now.div_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    // Howard Hinnant's civil_from_days (proleptic Gregorian).
    let z = days_since_epoch + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Renumber registry `?` placeholders to sqlx `$n`, in order
/// (owner-local copy of the `pg_backend::numbered` precedent).
fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0_usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// One staged bind value (text / optional text / integer), applied
/// in order by the registry statement executors below.
#[derive(Clone, Debug, PartialEq)]
enum Bind {
    Text(String),
    OptText(Option<String>),
    Int(i64),
    OptInt(Option<i64>),
    Bool(bool),
}

fn text_bind(value: &str) -> Bind {
    Bind::Text(value.to_owned())
}

fn opt_bind(value: Option<String>) -> Bind {
    Bind::OptText(value)
}

fn bind_all<'a>(
    mut query: sqlx::query::Query<'a, sqlx::Postgres, sqlx::postgres::PgArguments>,
    binds: &[Bind],
) -> sqlx::query::Query<'a, sqlx::Postgres, sqlx::postgres::PgArguments> {
    for bind in binds {
        query = match bind {
            Bind::Text(value) => query.bind(value.clone()),
            Bind::OptText(value) => query.bind(value.clone()),
            Bind::Int(value) => query.bind(*value),
            Bind::OptInt(value) => query.bind(*value),
            Bind::Bool(value) => query.bind(*value),
        };
    }
    query
}

/// Registry read rows as JSON values (`?` renumbered; bind-count
/// drift refused instead of an opaque sqlx failure).
async fn read_rows(
    connection: &mut PgConnection,
    kind: &str,
    binds: &[Bind],
) -> Result<Vec<Value>, BusinessError> {
    let statement = read_statement(kind).ok_or_else(unavailable)?;
    if statement.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = numbered(statement.sql);
    let query = bind_all(
        sqlx::query(sqlx::AssertSqlSafe(sql.as_str())),
        binds,
    );
    let rows = query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(rows.iter().map(row_to_value).collect())
}

/// One registry row to a JSON object; typed columns decode in
/// String / i64 / bool / Value order, anything else is null.
fn row_to_value(row: &sqlx::postgres::PgRow) -> Value {
    let mut map = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name();
        let value = row
            .try_get::<Option<String>, _>(name)
            .ok()
            .flatten()
            .map(Value::String)
            .or_else(|| {
                row.try_get::<Option<i64>, _>(name)
                    .ok()
                    .flatten()
                    .map(|number| json!(number))
            })
            .or_else(|| {
                row.try_get::<Option<bool>, _>(name)
                    .ok()
                    .flatten()
                    .map(Value::Bool)
            })
            .or_else(|| row.try_get::<Value, _>(name).ok())
            .unwrap_or(Value::Null);
        map.insert(name.to_owned(), value);
    }
    Value::Object(map)
}

fn field<'a>(row: &'a Value, key: &str) -> Option<&'a Value> {
    row.get(key)
}

fn text_field(row: &Value, key: &str) -> Option<String> {
    field(row, key).and_then(Value::as_str).map(ToOwned::to_owned)
}

fn int_field(row: &Value, key: &str) -> Option<i64> {
    field(row, key).and_then(Value::as_i64).or_else(|| {
        field(row, key)
            .and_then(Value::as_f64)
            .map(|number| number as i64)
    })
}

/// Execute one `native_command_sql` statement kind in order.
async fn exec_command(
    connection: &mut PgConnection,
    kind: &str,
    binds: &[Bind],
) -> Result<u64, BusinessError> {
    let statement = command_statement(kind).ok_or_else(unavailable)?;
    if statement.bind_count != binds.len() {
        return Err(unavailable());
    }
    let done = bind_all(sqlx::query(statement.sql), binds)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(done.rows_affected())
}

/// Execute one fixed cross-owner SQL text (`$n` binds already).
async fn exec_sql(
    connection: &mut PgConnection,
    sql: &str,
    binds: &[Bind],
) -> Result<u64, BusinessError> {
    let done = bind_all(sqlx::query(sqlx::AssertSqlSafe(sql)), binds)
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(done.rows_affected())
}

/// Read rows for one fixed cross-owner SQL text (`$n` binds).
async fn read_sql(
    connection: &mut PgConnection,
    sql: &str,
    binds: &[Bind],
) -> Result<Vec<Value>, BusinessError> {
    let rows = bind_all(sqlx::query(sqlx::AssertSqlSafe(sql)), binds)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(rows.iter().map(row_to_value).collect())
}

// Fixed cross-owner SQL, embedded verbatim from the owning crates'
// Rust registries with `$n` binds (landed precedent:
// `native_r3_people_lifecycle_writes::postgres` cross-owner consts).
// Organization graph snapshot + guard (`org_read_organization_graph`
// / `org_guard_organization_graph`).
const SQL_ORG_GRAPH_SNAPSHOT: &str = "SELECT jsonb_build_object('people',(SELECT jsonb_agg(p.snapshot ORDER BY p.id) FROM (SELECT person.id,person.company_id,to_jsonb(person) snapshot FROM hr_people person) p WHERE p.company_id=$1),'engagements',(SELECT jsonb_agg(e.snapshot ORDER BY e.id) FROM (SELECT engagement.id,engagement.company_id,to_jsonb(engagement) snapshot FROM hr_engagements engagement) e WHERE e.company_id=$2),'positions',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM organization_positions p WHERE p.company_id=$3),'levels',(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM staff_levels l WHERE l.company_id=$4),'nodes',(SELECT jsonb_agg(to_jsonb(n) ORDER BY n.id) FROM organization_nodes n WHERE n.company_id=$5))::text snapshot";
const SQL_ORG_GRAPH_GUARD: &str = "((SELECT jsonb_build_object('people',(SELECT jsonb_agg(p.snapshot ORDER BY p.id) FROM (SELECT person.id,person.company_id,to_jsonb(person) snapshot FROM hr_people person) p WHERE p.company_id=$1),'engagements',(SELECT jsonb_agg(e.snapshot ORDER BY e.id) FROM (SELECT engagement.id,engagement.company_id,to_jsonb(engagement) snapshot FROM hr_engagements engagement) e WHERE e.company_id=$2),'positions',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM organization_positions p WHERE p.company_id=$3),'levels',(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM staff_levels l WHERE l.company_id=$4),'nodes',(SELECT jsonb_agg(to_jsonb(n) ORDER BY n.id) FROM organization_nodes n WHERE n.company_id=$5))::text snapshot)::jsonb = $6::jsonb)";
// Organization directory guards (`org_guard_branch_active`,
// `people_directory_guard_department`, `people_directory_roster_required`).
const SQL_BRANCH_ACTIVE_GUARD: &str = "EXISTS(SELECT 1 FROM organization_nodes WHERE id=$1 AND company_id=$2 AND kind='branch' AND status='active')";
const SQL_DEPARTMENT_GUARD: &str = "$1::text IS NULL OR EXISTS(SELECT 1 FROM organization_nodes WHERE id=$2 AND company_id=$3 AND branch_id=$4 AND kind='department' AND status='active')";
const SQL_ROSTER_REQUIRED: &str = "SELECT roster_required FROM organization_positions WHERE company_id=$1 AND id=$2";
// Organization staff-settings level guard + history insert
// (`staff_settings_guard_level_active`, `staff_level_history_insert`).
const SQL_LEVEL_ACTIVE_GUARD: &str = "EXISTS(SELECT 1 FROM staff_levels WHERE id=$1 AND company_id=$2 AND active=1)";
const SQL_LEVEL_HISTORY_INSERT: &str = "INSERT INTO staff_level_history(id,engagement_id,previous_level_id,level_id,actor_id,reason,command_id,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)";
// Operations company authority (`pc_staff_company_authority` read +
// guard twin, Identity Access owned).
const SQL_COMPANY_AUTHORITY: &str = "SELECT 1 FROM assignments WHERE id=$1 AND company_id=$2 AND iam_role_allows(role,company_id,$3) AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND scope_kind='holding' AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=$4 AND valid_until>$5 LIMIT 1";
const SQL_COMPANY_AUTHORITY_GUARD: &str = "EXISTS(SELECT 1 FROM assignments WHERE id=$1 AND company_id=$2 AND iam_role_allows(role,company_id,$3) AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND scope_kind='holding' AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=$4 AND valid_until>$5)";
// Identity member-link guard (`pc_people_directory_member_link_guard`).
const SQL_MEMBER_LINK_GUARD: &str = "EXISTS(SELECT 1 FROM assignments WHERE user_id=$1 AND company_id=$2 AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=$3 AND valid_until>$4) AND NOT EXISTS(SELECT 1 FROM (SELECT \"id\", \"user_id\", \"company_id\", \"legal_name\", \"preferred_name\", \"email\", \"phone\", \"country_code\", \"status\", \"version\", \"created_by\", \"created_at\", \"updated_at\", \"merged_into_id\", \"work_email\", \"work_phone\" FROM hr_people) hr_people WHERE user_id=$5 AND company_id=$6 AND id!=$7 AND merged_into_id IS NULL)";
// Organization roster + level reads for `validateStaffOrganization`
// (`org_readrosterpeople`, `org_readrosterpositions`,
// `org_read_level_number`).
const SQL_ROSTER_PEOPLE: &str = "SELECT p.id person_id,p.user_id,p.legal_name,p.email,p.version person_version,p.status person_status,e.id engagement_id,e.version engagement_version,e.company_id,e.branch_id,e.department_id,e.position_id,e.manager_person_id,e.level_id,l.level_number,l.name level_name,e.status,e.start_date,e.end_date,e.job_title FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id LEFT JOIN (SELECT \"id\",\"company_id\",\"code\",\"name\",\"rank\",\"active\",\"version\",\"created_at\",\"updated_at\",\"level_number\" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id AND l.active=1 WHERE p.company_id=$1 AND p.merged_into_id IS NULL AND p.status!='archived' AND e.worker_type='employee' AND e.status!='ended' ORDER BY p.legal_name,e.id";
const SQL_ROSTER_POSITIONS: &str = "SELECT p.*,l.level_number FROM organization_positions p JOIN staff_levels l ON l.id=p.level_id AND l.company_id=p.company_id WHERE p.company_id=$1 ORDER BY l.level_number,p.title,p.id";
const SQL_LEVEL_NUMBER: &str = "SELECT level_number FROM staff_levels WHERE company_id=$1 AND id=$2 AND active=1";
// Organization save-position read (`lifecycle_read_save_position`).
const SQL_SAVE_POSITION: &str = "SELECT level_id,branch_id,department_id FROM organization_positions WHERE company_id=$1 AND id=$2";
// Identity cancel effects (`pc_lifecycle_revoke_case_assignments`,
const SQL_CANCEL_REVOKE: &str = "UPDATE assignments SET revoked_at=$1,version=version+1 WHERE id IN (SELECT assignment_id FROM (SELECT \"id\", \"company_id\", \"case_id\", \"user_id\", \"grant_index\", \"definition\", \"review_id\", \"assignment_id\" FROM people_lifecycle_grants) people_lifecycle_grants WHERE case_id=$2 AND company_id=$3) AND revoked_at IS NULL";
const SQL_CANCEL_FAIL_REVIEW: &str = "UPDATE iam_reviews SET status='failed',version=version+1 WHERE id IN (SELECT review_id FROM (SELECT \"id\", \"company_id\", \"case_id\", \"user_id\", \"grant_index\", \"definition\", \"review_id\", \"assignment_id\" FROM people_lifecycle_grants) people_lifecycle_grants WHERE case_id=$1 AND company_id=$2) AND status='pending'";
const SQL_CANCEL_CASE: &str = "UPDATE people_lifecycle_cases SET status='cancelled',version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3";
const SQL_CANCEL_CUTOFFS: &str = "UPDATE people_access_cutoffs SET cancelled_at=$1 WHERE case_id=$2 AND company_id=$3";
const SQL_CANCEL_TASKS: &str = "UPDATE people_preparation_tasks SET status='cancelled',version=version+1 WHERE case_id=$1 AND company_id=$2 AND status='pending'";
const SQL_CASE_NOT_FOREIGN: &str = "NOT EXISTS(SELECT 1 FROM people_lifecycle_cases WHERE id=$1 AND company_id<>$2)";

/// One staged ledger step: a boolean guard condition (`?` binds,
/// renumbered at apply) failing with its named error, or a write
/// statement (`native_command_sql` kind or fixed SQL text).
enum Step {
    Guard {
        condition: String,
        binds: Vec<Bind>,
        error: BusinessError,
    },
    Command {
        kind: &'static str,
        binds: Vec<Bind>,
    },
    Sql {
        sql: &'static str,
        binds: Vec<Bind>,
    },
}

fn guard_step(condition: &str, binds: Vec<Bind>, error: BusinessError) -> Step {
    Step::Guard {
        condition: condition.to_owned(),
        binds,
        error,
    }
}

/// Registry guard step; a missing kind or bind-count drift is the
/// owner unavailable error (never a silent pass).
fn registry_guard(kind: &str, binds: Vec<Bind>, error: BusinessError) -> Result<Step, BusinessError> {
    let guard = guard_statement(kind).ok_or_else(unavailable)?;
    if guard.bind_count != binds.len() {
        return Err(unavailable());
    }
    Ok(guard_step(guard.condition, binds, error))
}

fn source_guard_error() -> BusinessError {
    conflict(
        "PEOPLE_CHANGED",
        "The selected record changed. Reload and review before continuing.",
    )
}

/// Sealed-identity permission presence (TS `hasPermission` over the
/// current IAM permissions the sealed actor carries).
fn has_permission(identity: &WsUnitIdentity, permission: &str) -> bool {
    identity
        .iam
        .get("permissions")
        .and_then(Value::as_array)
        .is_some_and(|held| held.iter().any(|value| value.as_str() == Some(permission)))
}

fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

fn require_permission(identity: &WsUnitIdentity, permission: &str) -> Result<(), BusinessError> {
    if has_permission(identity, permission) {
        Ok(())
    } else {
        Err(permission_required())
    }
}

/// Mint the workflow `CommandActor` from the sealed unit identity
/// (same template as the composition ledger authority, r16w79 §2.5,
/// so replay fingerprints match across owner and composition).
pub(crate) fn command_actor(identity: &WsUnitIdentity) -> Result<CommandActor, BusinessError> {
    let field = |value: &Option<String>| match value {
        Some(text) => CommandField::Value(text.clone()),
        None => CommandField::Null,
    };
    let authority = match &identity.authority {
        Value::Null => CommandField::Null,
        Value::Object(map) => {
            let session = map
                .get("sessionId")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .ok_or_else(unavailable)?;
            let revision = map.get("revision").and_then(Value::as_i64).ok_or_else(unavailable)?;
            let assignment_version = map
                .get("assignmentVersion")
                .and_then(Value::as_i64)
                .ok_or_else(unavailable)?;
            CommandField::Value(WorkAuthority {
                session_id: session.to_owned(),
                revision,
                assignment_version,
            })
        }
        _ => return Err(unavailable()),
    };
    let (scope_kind, scope_node_id) = if identity.assignment_scope_kind.is_empty() {
        if identity.branch_id.is_some() {
            (
                "branch".to_owned(),
                identity.branch_id.clone().or_else(|| identity.department_id.clone()),
            )
        } else if identity.department_id.is_some() {
            ("department".to_owned(), identity.department_id.clone())
        } else {
            ("holding".to_owned(), None)
        }
    } else {
        (
            identity.assignment_scope_kind.clone(),
            identity.assignment_scope_node_id.clone(),
        )
    };
    Ok(CommandActor {
        user_id: UserId::new(identity.user_id.clone()).map_err(|_| unavailable())?,
        assignment_id: AssignmentId::new(identity.assignment_id.clone())
            .map_err(|_| unavailable())?,
        role: identity.role.as_str().unwrap_or_default().to_owned(),
        company_id: CompanyId::new(identity.company_id.clone()).map_err(|_| unavailable())?,
        branch_id: field(&identity.branch_id),
        department_id: field(&identity.department_id),
        authority,
        iam: CommandField::Value(CommandJson::from_serializable(&identity.iam)?),
        assignment_scope_kind: scope_kind,
        assignment_scope_node_id: scope_node_id,
    })
}

pub(crate) struct FixedClock(pub(crate) i64);

impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(self.0)
    }
}

pub(crate) struct UuidIds;

impl IdentifierSource for UuidIds {
    fn next(&mut self) -> RecordId {
        RecordId::new(uuid::Uuid::new_v4().to_string()).expect("generated UUID record id")
    }
}

/// Exact-request authority (r16w79 §2.5 shape): the caller unit is
/// already locked and sealed by composition; this re-checks the
/// exact expected request and mints the shared actor template.
pub(crate) struct OnAuthority {
    pub(crate) actor: CommandActor,
    pub(crate) expected: WorkflowRequest,
}

impl PgCommandAuthority for OnAuthority {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), TxErr> {
        if !connection.is_in_transaction() {
            return Err(PersistenceError::new("WORKER_STARTUP_TRANSACTION_REQUIRED").into());
        }
        Ok(())
    }

    async fn authorize(
        &mut self,
        _: &mut PgConnection,
        request: &WorkflowRequest,
    ) -> Result<CommandActor, TxErr> {
        if request.key != self.expected.key
            || request.operation != self.expected.operation
            || request.record_id != self.expected.record_id
            || request.input != self.expected.input
        {
            return Err(BusinessError::invalid(
                "WORKER_STARTUP_REQUEST_CHANGED",
                "Use the exact original worker command.",
            )
            .into());
        }
        Ok(self.actor.clone())
    }

    async fn verify_command(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        request: &WorkflowRequest,
        _: CommandDisposition,
    ) -> Result<(), TxErr> {
        self.authorize(connection, request).await.map(|_| ())
    }
}

/// Read the organization graph snapshot and stage its guard
/// (TS `organizationGuard`): snapshot now, equality guard at apply.
async fn org_graph_guard(
    connection: &mut PgConnection,
    identity: &WsUnitIdentity,
) -> Result<Step, BusinessError> {
    let company = &identity.company_id;
    let binds = vec![
        text_bind(company),
        text_bind(company),
        text_bind(company),
        text_bind(company),
        text_bind(company),
    ];
    let rows = read_sql(connection, SQL_ORG_GRAPH_SNAPSHOT, &binds).await?;
    let snapshot = rows
        .first()
        .and_then(|row| text_field(row, "snapshot"))
        .ok_or_else(unavailable)?;
    let mut guard_binds = binds;
    guard_binds.push(text_bind(&snapshot));
    Ok(guard_step(
        SQL_ORG_GRAPH_GUARD,
        guard_binds,
        source_guard_error(),
    ))
}

/// Ledger effects for one writer job: `prepare` runs the retained
/// reads/validation and stages steps; `apply` executes them in
/// order after the receipt insert (a guard failure rolls the
/// caller transaction back, receipt included).
enum Job {
    Directory {
        identity: WsUnitIdentity,
        registry: WsUnitRegistry,
        person_id: Option<String>,
        input: Value,
        key: String,
        now: i64,
    },
    Submit {
        identity: WsUnitIdentity,
        registry: WsUnitRegistry,
        input: Value,
        key: String,
        token: String,
        now: i64,
    },
    Cancel {
        identity: WsUnitIdentity,
        registry: WsUnitRegistry,
        case_id: String,
        expected_version: i64,
        key: String,
        now: i64,
    },
}

struct StagedEffects {
    job: Job,
    steps: Vec<Step>,
}

impl PgOwnerCommandEffects for StagedEffects {
    async fn lock_sources(
        &mut self,
        _: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), TxErr> {
        Ok(())
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, TxErr> {
        let prepared = match &self.job {
            Job::Directory {
                identity,
                registry,
                person_id,
                input,
                key,
                now,
            } => prepare_directory(
                connection,
                identity,
                registry,
                person_id.as_deref(),
                input,
                key,
                *now,
            )
            .await,
            Job::Submit {
                identity,
                registry,
                input,
                key,
                token,
                now,
            } => prepare_submit(connection, identity, registry, input, key, token, *now).await,
            Job::Cancel {
                identity,
                registry,
                case_id,
                expected_version,
                key,
                now,
            } => {
                prepare_cancel(connection, identity, registry, case_id, *expected_version, key, *now)
                    .await
            }
        };
        let (steps, output) = prepared.map_err(TxErr::Business)?;
        self.steps = steps;
        Ok(output)
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), TxErr> {
        for step in &self.steps {
            match step {
                Step::Guard {
                    condition,
                    binds,
                    error,
                } => {
                    let sql = format!("SELECT ({})", numbered(condition));
                    let held: bool = bind_all(sqlx::query(sqlx::AssertSqlSafe(sql.as_str())), binds)
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| TxErr::Business(unavailable()))?
                        .try_get(0)
                        .map_err(|_| TxErr::Business(unavailable()))?;
                    if !held {
                        return Err(TxErr::Business(error.clone()));
                    }
                }
                Step::Command { kind, binds } => {
                    exec_command(connection, kind, binds)
                        .await
                        .map_err(TxErr::Business)?;
                }
                Step::Sql { sql, binds } => {
                    exec_sql(connection, sql, binds)
                        .await
                        .map_err(TxErr::Business)?;
                }
            }
        }
        Ok(())
    }

    async fn retain(
        &mut self,
        _: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), TxErr> {
        Ok(())
    }
}

/// Run one writer job through the workflow ledger on the caller
/// connection and decode the committed (or replayed) result.
async fn execute_job(
    connection: &mut PgConnection,
    identity: &WsUnitIdentity,
    request: WorkflowRequest,
    job: Job,
    now: i64,
) -> Result<Value, BusinessError> {
    let actor = command_actor(identity)?;
    let mut authority = OnAuthority {
        actor,
        expected: request.clone(),
    };
    let mut effects = StagedEffects {
        job,
        steps: Vec::new(),
    };
    let clock = FixedClock(now);
    let mut ids = UuidIds;
    let company = CompanyId::new(identity.company_id.clone()).map_err(|_| unavailable())?;
    let mut ledger = PgCommandLedger::new(company, connection, &mut authority, &clock, &mut ids);
    let outcome = ledger.execute(&request, &mut effects).await.map_err(biz)?;
    serde_json::from_str(outcome.result.as_str()).map_err(|_| unavailable())
}

/// Scope visibility (TS lifecycle `visible`): an unscoped actor sees
/// every row; empty branch/department is no scope (JS truthiness).
fn visible(identity: &WsUnitIdentity, branch_id: &Option<String>, department_id: &Option<String>) -> bool {
    let branch_ok = match &identity.branch_id {
        Some(actor_branch) if !actor_branch.is_empty() => branch_id.as_ref() == Some(actor_branch),
        _ => true,
    };
    let department_ok = match &identity.department_id {
        Some(actor_department) if !actor_department.is_empty() => {
            department_id.as_ref() == Some(actor_department)
        }
        _ => true,
    };
    branch_ok && department_ok
}

/// Roster person projection for `validateStaffOrganization`
/// (`org_readrosterpeople` columns).
#[derive(Clone, Debug, Default, PartialEq)]
struct OrgPerson {
    person_id: String,
    user_id: Option<String>,
    company_id: Option<String>,
    branch_id: Option<String>,
    department_id: Option<String>,
    position_id: Option<String>,
    manager_person_id: Option<String>,
    level_id: Option<String>,
    level_number: Option<i64>,
    status: Option<String>,
    person_status: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
}

fn org_person(row: &Value) -> OrgPerson {
    OrgPerson {
        person_id: text_field(row, "person_id").unwrap_or_default(),
        user_id: text_field(row, "user_id"),
        company_id: text_field(row, "company_id"),
        branch_id: text_field(row, "branch_id"),
        department_id: text_field(row, "department_id"),
        position_id: text_field(row, "position_id"),
        manager_person_id: text_field(row, "manager_person_id"),
        level_id: text_field(row, "level_id"),
        level_number: int_field(row, "level_number"),
        status: text_field(row, "status"),
        person_status: text_field(row, "person_status"),
        start_date: text_field(row, "start_date"),
        end_date: text_field(row, "end_date"),
    }
}

/// Roster position projection (`org_readrosterpositions` columns).
#[derive(Clone, Debug, Default, PartialEq)]
struct OrgPosition {
    id: String,
    company_id: Option<String>,
    branch_id: Option<String>,
    department_id: Option<String>,
    active: i64,
    is_ceo: bool,
}

fn org_position(row: &Value) -> OrgPosition {
    OrgPosition {
        id: text_field(row, "id").unwrap_or_default(),
        company_id: text_field(row, "company_id"),
        branch_id: text_field(row, "branch_id"),
        department_id: text_field(row, "department_id"),
        active: int_field(row, "active").unwrap_or(0),
        is_ceo: matches!(field(row, "is_ceo"), Some(Value::Bool(true)))
            || text_field(row, "is_ceo").is_some_and(|value| value == "true" || value == "1"),
    }
}

/// Pure `reportingIssues` port (organization domain rules): staff
/// placement completeness for one candidate in the full roster.
fn reporting_issues(
    person: &OrgPerson,
    people: &[OrgPerson],
    positions: &[OrgPosition],
    today: &str,
) -> Vec<&'static str> {
    let mut issues = Vec::new();
    let position = positions
        .iter()
        .find(|candidate| candidate.id == person.position_id.as_deref().unwrap_or_default() && candidate.active == 1);
    let level_number = person.level_number.filter(|value| *value != 0);
    if level_number.is_none() {
        issues.push("Assign one of the six staff levels.");
    }
    if position.is_none() {
        issues.push("Assign an active position.");
    }
    if let Some(position) = position
        && (position.company_id != person.company_id
            || (position.branch_id.is_some() && position.branch_id != person.branch_id)
            || (position.department_id.is_some() && position.department_id != person.department_id))
    {
        issues.push("Position does not match staff placement.");
    }
    if position.is_some_and(|row| row.is_ceo) && level_number != Some(1) {
        issues.push("The CEO must have Level 1.");
    }
    let Some(manager_id) = &person.manager_person_id else {
        if !position.is_some_and(|row| row.is_ceo) {
            issues.push("Assign a reporting manager.");
        }
        return issues;
    };
    let mut seen: Vec<String> = vec![person.person_id.clone()];
    let mut current = person.clone();
    while let Some(current_manager) = &current.manager_person_id {
        if seen.iter().any(|held| held == current_manager) {
            issues.push("Correct the circular reporting relationship.");
            break;
        }
        seen.push(current_manager.clone());
        let managers: Vec<&OrgPerson> = people
            .iter()
            .filter(|row| {
                row.person_id == *current_manager
                    && row.status.as_deref() == Some("active")
                    && row.person_status.as_deref() == Some("active")
                    && row.start_date.as_deref().is_some_and(|start| start <= today)
                    && row
                        .end_date
                        .as_deref()
                        .is_none_or(|end| end >= today)
            })
            .collect();
        let Some(manager) = managers.first().filter(|_| managers.len() == 1) else {
            issues.push("The reporting manager needs one active engagement in this company.");
            break;
        };
        if manager.company_id != person.company_id {
            issues.push("The reporting manager needs one active engagement in this company.");
            break;
        }
        let manager_level = manager.level_number.filter(|value| *value != 0);
        let current_level = current.level_number.filter(|value| *value != 0);
        if manager_level.is_none()
            || current_level.is_none()
            || manager_level >= current_level
        {
            issues.push("The reporting manager must have a more senior level.");
        }
        let _ = manager_id;
        current = (*manager).clone();
    }
    issues
}

fn manager_level_invalid() -> BusinessError {
    invalid(
        "MANAGER_LEVEL_INVALID",
        "Reassign direct reports before changing their manager to an equal or less senior level.",
    )
}

/// Pure `validateStaff` tail (TS application): roster already read,
/// candidate already merged. `required` mirrors the TS flag.
fn validate_staff_pure(
    candidate: &OrgPerson,
    roster_people: &[OrgPerson],
    positions: &[OrgPosition],
    required: bool,
    today: &str,
) -> Result<(), BusinessError> {
    let people: Vec<OrgPerson> = roster_people
        .iter()
        .filter(|row| row.person_id != candidate.person_id)
        .cloned()
        .chain(std::iter::once(candidate.clone()))
        .collect();
    let issues = reporting_issues(candidate, &people, positions, today);
    let truthy = |value: &Option<i64>| value.filter(|held| *held != 0);
    for report in people.iter().filter(|row| {
        row.person_id != candidate.person_id
            && row.manager_person_id.as_ref() == Some(&candidate.person_id)
            && row.status.as_deref() == Some("active")
            && truthy(&row.level_number).is_some()
    }) {
        if truthy(&candidate.level_number).is_some_and(|candidate_level| {
            truthy(&report.level_number).is_some_and(|report_level| report_level <= candidate_level)
        }) {
            return Err(manager_level_invalid());
        }
    }
    if required && !issues.is_empty() {
        // TS joins the issue messages dynamically; the Rust error
        // type carries static messages, so the code is preserved
        // with a generic message (lane report deviation).
        return Err(invalid(
            "STAFF_ORGANIZATION_INCOMPLETE",
            "Complete the staff organization placement before continuing.",
        ));
    }
    if !required {
        let candidate_level = truthy(&candidate.level_number);
        if let Some(position_id) = &candidate.position_id {
            let positioned = positions.iter().any(|row| {
                &row.id == position_id
                    && row.active == 1
                    && (row.branch_id.is_none() || row.branch_id == candidate.branch_id)
                    && (row.department_id.is_none() || row.department_id == candidate.department_id)
            });
            if !positioned {
                return Err(invalid(
                    "POSITION_INVALID",
                    "Choose an active position matching the staff placement.",
                ));
            }
        }
        if let Some(manager_id) = &candidate.manager_person_id {
            if issues.iter().any(|issue| issue.contains("circular")) {
                return Err(invalid(
                    "REPORTING_CYCLE",
                    "Correct the circular reporting relationship.",
                ));
            }
            let managers: Vec<&OrgPerson> = people
                .iter()
                .filter(|row| {
                    &row.person_id == manager_id
                        && row.status.as_deref() == Some("active")
                        && row.person_status.as_deref() == Some("active")
                })
                .collect();
            if managers.len() != 1 {
                return Err(invalid(
                    "MANAGER_INVALID",
                    "Choose one active manager in this company.",
                ));
            }
            if candidate_level.is_some_and(|level| {
                truthy(&managers[0].level_number).is_some_and(|manager_level| manager_level >= level)
            }) {
                return Err(manager_level_invalid());
            }
        }
    }
    Ok(())
}

/// `validateStaffOrganization` DB arm: roster + level reads on the
/// caller connection, candidate merge (`{...current, ...person}`),
/// then the pure tail above.
#[allow(clippy::too_many_arguments)]
async fn validate_staff(
    connection: &mut PgConnection,
    identity: &WsUnitIdentity,
    person_id: &str,
    branch_id: &Option<String>,
    department_id: &Option<String>,
    position_id: &Option<String>,
    level_id: &Option<String>,
    manager_person_id: &Option<String>,
    required: bool,
    now: i64,
) -> Result<(), BusinessError> {
    let company = &identity.company_id;
    let people_rows = read_sql(connection, SQL_ROSTER_PEOPLE, &[text_bind(company)]).await?;
    let roster_people: Vec<OrgPerson> = people_rows.iter().map(org_person).collect();
    let position_rows = read_sql(connection, SQL_ROSTER_POSITIONS, &[text_bind(company)]).await?;
    let positions: Vec<OrgPosition> = position_rows.iter().map(org_position).collect();
    let level_number = match level_id {
        Some(level) => {
            let rows = read_sql(
                connection,
                SQL_LEVEL_NUMBER,
                &[text_bind(company), text_bind(level)],
            )
            .await?;
            rows.first().and_then(|row| int_field(row, "level_number"))
        }
        None => None,
    };
    let mut candidate = roster_people
        .iter()
        .find(|row| row.person_id == person_id)
        .cloned()
        .unwrap_or_default();
    candidate.person_id = person_id.to_owned();
    candidate.branch_id = branch_id.clone();
    candidate.department_id = department_id.clone();
    candidate.position_id = position_id.clone();
    candidate.level_id = level_id.clone();
    candidate.manager_person_id = manager_person_id.clone();
    candidate.company_id = Some(company.clone());
    candidate.level_number = level_number;
    validate_staff_pure(
        &candidate,
        &roster_people,
        &positions,
        required,
        &today_of(now),
    )
}

/// Engagement row for lifecycle reads (`engagement()` helper):
/// missing or out-of-workspace is `ENGAGEMENT_NOT_FOUND` 404.
async fn engagement_row(
    connection: &mut PgConnection,
    identity: &WsUnitIdentity,
    engagement_id: &str,
    person_id: &str,
) -> Result<Value, BusinessError> {
    let rows = read_rows(
        connection,
        RD_LIFECYCLE_ENGAGEMENT_PERSON,
        &[
            text_bind(engagement_id),
            text_bind(person_id),
            text_bind(&identity.company_id),
        ],
    )
    .await?;
    let row = rows.into_iter().next().ok_or_else(|| {
        BusinessError::new(
            FailureKind::NotFound,
            "ENGAGEMENT_NOT_FOUND",
            "Choose an engagement in your workspace.",
        )
    })?;
    if !visible(
        identity,
        &text_field(&row, "branch_id"),
        &text_field(&row, "department_id"),
    ) {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "ENGAGEMENT_NOT_FOUND",
            "Choose an engagement in your workspace.",
        ));
    }
    Ok(row)
}

/// Legacy case to supersede (pure evaluation over the row fields).
#[derive(Clone, Debug, PartialEq)]
struct LegacyCase {
    id: String,
    version: i64,
    status: String,
    kind: String,
    effective_at: i64,
}

fn evaluate_legacy(
    identity: &WsUnitIdentity,
    row: Option<&Value>,
    now: i64,
) -> Result<Option<LegacyCase>, BusinessError> {
    let Some(row) = row else {
        return Ok(None);
    };
    if !visible(
        identity,
        &text_field(row, "branch_id"),
        &text_field(row, "department_id"),
    ) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "LEGACY_CASE_SCOPE",
            "This person's existing case is outside your workspace.",
        ));
    }
    let kind = text_field(row, "kind").unwrap_or_default();
    if kind != "onboarding" && kind != "transfer" {
        return Err(conflict(
            "LEGACY_DEPARTURE_ACTIVE",
            "Cancel the existing departure or suspension through its own case before placing this person.",
        ));
    }
    let status = text_field(row, "status").unwrap_or_default();
    let effective_at = int_field(row, "effective_at").unwrap_or_default();
    if status == "scheduled" && effective_at <= now {
        return Err(conflict(
            "LEGACY_CASE_EFFECTIVE",
            "This existing access case has reached its effective time. Refresh after it completes.",
        ));
    }
    Ok(Some(LegacyCase {
        id: text_field(row, "id").unwrap_or_default(),
        version: int_field(row, "version").unwrap_or_default(),
        status,
        kind,
        effective_at,
    }))
}

async fn legacy_case_for_placement(
    connection: &mut PgConnection,
    identity: &WsUnitIdentity,
    person_id: &str,
    now: i64,
) -> Result<Option<LegacyCase>, BusinessError> {
    let rows = read_rows(
        connection,
        RD_LIFECYCLE_LEGACY_CASE_ROW,
        &[text_bind(&identity.company_id), text_bind(person_id)],
    )
    .await?;
    evaluate_legacy(identity, rows.first(), now)
}

/// Parsed placement `LifecycleInput` (engine `placement_input`
/// shape; fields beyond the placement arm are ignored).
#[derive(Clone, Debug, PartialEq)]
struct LifecyclePlacement {
    kind: String,
    person_id: String,
    engagement_id: String,
    position_id: Option<String>,
    manager_person_id: Option<String>,
    effective_at: i64,
    expected_version: i64,
    departure_reason: Option<String>,
    accept_recommended_pay: bool,
    accept_recommended_leave: bool,
    case_id: Option<String>,
}

fn parse_placement(input: &Value) -> Result<LifecyclePlacement, BusinessError> {
    let required = |key: &str| {
        text_field(input, key)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| invalid("VALIDATION_FAILED", "Invalid worker placement."))
    };
    let opt = |key: &str| text_field(input, key).filter(|value| !value.is_empty());
    Ok(LifecyclePlacement {
        kind: required("kind")?,
        person_id: required("personId")?,
        engagement_id: required("engagementId")?,
        position_id: opt("positionId"),
        manager_person_id: opt("managerPersonId"),
        effective_at: int_field(input, "effectiveAt").unwrap_or_default(),
        expected_version: int_field(input, "expectedVersion").unwrap_or_default(),
        departure_reason: opt("departureReason"),
        accept_recommended_pay: field(input, "acceptRecommendedPay") == Some(&Value::Bool(true)),
        accept_recommended_leave: field(input, "acceptRecommendedLeave") == Some(&Value::Bool(true)),
        case_id: opt("id"),
    })
}

fn is_incoming(kind: &str) -> bool {
    kind == "onboarding" || kind == "transfer"
}

/// Shared preview facts (placementOnly arm of `previewLifecycle`):
/// engagement + position reads, placement blockers, staff-org
/// validation as blocker, legacy case, and the preview token.
struct PreviewFacts {
    token: String,
    ready: bool,
    blockers: Vec<String>,
    legacy: Option<LegacyCase>,
    engagement: Value,
}

async fn preview_facts(
    connection: &mut PgConnection,
    identity: &WsUnitIdentity,
    input: &Value,
    parsed: &LifecyclePlacement,
    now: i64,
) -> Result<PreviewFacts, BusinessError> {
    if parsed.accept_recommended_pay || parsed.accept_recommended_leave {
        // The engine pins both false (`placement_input`); the
        // recommendation reads stay composition-side. Fail closed
        // rather than guess blockers (lane report).
        return Err(unavailable());
    }
    let engagement = engagement_row(connection, identity, &parsed.engagement_id, &parsed.person_id).await?;
    let incoming = is_incoming(&parsed.kind);
    let position = match &parsed.position_id {
        Some(position_id) => {
            let rows = read_rows(
                connection,
                RD_ORG_POSITION_PACKAGE_BY_POSITION,
                &[text_bind(&identity.company_id), text_bind(position_id)],
            )
            .await?;
            rows.into_iter().next()
        }
        None => None,
    };
    let mut blockers: Vec<String> = Vec::new();
    if incoming {
        let position_branch = position
            .as_ref()
            .and_then(|row| text_field(row, "branch_id"))
            .or_else(|| text_field(&engagement, "branch_id"));
        let position_department = position
            .as_ref()
            .and_then(|row| text_field(row, "department_id"))
            .or_else(|| text_field(&engagement, "department_id"));
        if position.is_none() || !visible(identity, &position_branch, &position_department) {
            return Err(invalid(
                "POSITION_REQUIRED",
                "Choose a position in your workspace.",
            ));
        }
        if text_field(&engagement, "status").as_deref() == Some("ended") {
            blockers.push(
                "Create a new engagement before rehiring this person.".to_owned(),
            );
        }
        let validate = validate_staff(
            connection,
            identity,
            &parsed.person_id,
            &position_branch,
            &position_department,
            &parsed.position_id,
            &position
                .as_ref()
                .and_then(|row| text_field(row, "level_id")),
            &parsed.manager_person_id,
            true,
            now,
        )
        .await;
        if let Err(error) = validate {
            blockers.push(error.message.to_owned());
        }
    }
    let legacy = if incoming {
        legacy_case_for_placement(connection, identity, &parsed.person_id, now).await?
    } else {
        None
    };
    let legacy_json = match &legacy {
        Some(case) => json!({
            "id": case.id, "version": case.version, "status": case.status,
            "kind": case.kind, "effectiveAt": case.effective_at,
        }),
        None => Value::Null,
    };
    let position_token = position.as_ref().map(|row| {
        json!({
            "id": text_field(row, "id"), "branch_id": text_field(row, "branch_id"),
            "department_id": text_field(row, "department_id"),
            "level_id": text_field(row, "level_id"),
        })
    });
    // Placement-arm token (TS: placementOnly && incoming digest
    // over {input, e, position subset, placementOnly,
    // legacyCaseToSupersede}). Non-incoming direct calls reuse the
    // same placement subset so preview/submit stay self-consistent;
    // the engine only ever sends onboarding (lane report).
    let token_source = json!({
        "input": input.clone(),
        "e": engagement.clone(),
        "position": position_token,
        "placementOnly": true,
        "legacyCaseToSupersede": legacy_json,
    });
    let token = sha256_hex(&serde_json::to_string(&token_source).unwrap_or_default());
    Ok(PreviewFacts {
        ready: blockers.is_empty(),
        blockers,
        legacy,
        engagement,
        token,
    })
}

/// Parsed directory update input (zod `directoryUpdateSchema`
/// defaults applied; engine builds this shape on both arms).
#[derive(Clone, Debug, PartialEq)]
struct DirectoryInput {
    legal_name: String,
    preferred_name: Option<String>,
    email: String,
    phone: Option<String>,
    work_email: Option<Option<String>>,
    work_phone: Option<Option<String>>,
    country_code: String,
    branch_id: String,
    department_id: Option<String>,
    job_title: String,
    worker_type: String,
    employment_type: String,
    start_date: String,
    currency: String,
    manager_person_id: Option<String>,
    level_id: Option<String>,
    position_id: Option<Option<String>>,
    reason: String,
    linked_member_user_id: Option<String>,
    expected_version: i64,
    engagement_id: Option<String>,
    expected_engagement_version: Option<i64>,
}

fn empty_to_none(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.is_empty())
}

fn parse_directory(input: &Value) -> Result<DirectoryInput, BusinessError> {
    let invalid_input = || invalid("VALIDATION_FAILED", "Invalid worker preparation.");
    let required = |key: &str| text_field(input, key).filter(|value| !value.is_empty()).ok_or_else(invalid_input);
    let optional = |key: &str| match input.get(key) {
        Some(Value::Null) | None => None,
        Some(_) => Some(text_field(input, key).unwrap_or_default()),
    };
    let email = required("email")?.to_lowercase();
    let work_email = match input.get("workEmail") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(_) => Some(empty_to_none(text_field(input, "workEmail")).map(|value| value.to_lowercase())),
    };
    let work_phone = match input.get("workPhone") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(_) => Some(empty_to_none(text_field(input, "workPhone"))),
    };
    let position_id = match input.get("positionId") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(_) => Some(text_field(input, "positionId").filter(|value| !value.is_empty())),
    };
    let reason = text_field(input, "reason")
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "Staff profile updated".to_owned());
    Ok(DirectoryInput {
        legal_name: required("legalName")?,
        preferred_name: empty_to_none(text_field(input, "preferredName")),
        email,
        phone: empty_to_none(text_field(input, "phone")),
        work_email,
        work_phone,
        country_code: required("countryCode")?,
        branch_id: required("branchId")?,
        department_id: optional("departmentId").filter(|value| !value.is_empty()),
        job_title: required("jobTitle")?,
        worker_type: required("workerType")?,
        employment_type: required("employmentType")?,
        start_date: required("startDate")?,
        currency: required("currency")?,
        manager_person_id: optional("managerPersonId").filter(|value| !value.is_empty()),
        level_id: optional("levelId").filter(|value| !value.is_empty()),
        position_id,
        reason,
        linked_member_user_id: optional("linkedMemberUserId").filter(|value| !value.is_empty()),
        expected_version: int_field(input, "expectedVersion").ok_or_else(invalid_input)?,
        engagement_id: optional("engagementId").filter(|value| !value.is_empty()),
        expected_engagement_version: int_field(input, "expectedEngagementVersion"),
    })
}

/// TS `placement()` pure pre-checks, in retained order.
fn placement_checks(identity: &WsUnitIdentity, input: &DirectoryInput) -> Result<(), BusinessError> {
    if input.worker_type != "employee" {
        return Err(invalid(
            "EXTERNAL_ACCESS_REQUIRED",
            "Manage external users in People → Users & Access.",
        ));
    }
    let branch_mismatch = identity
        .branch_id
        .as_deref()
        .is_some_and(|held| !held.is_empty() && held != input.branch_id);
    let department_mismatch = identity.department_id.as_deref().is_some_and(|held| {
        !held.is_empty() && Some(held) != input.department_id.as_deref()
    });
    if branch_mismatch || department_mismatch {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "SCOPE_FORBIDDEN",
            "Choose a placement in your assigned workspace.",
        ));
    }
    if input.employment_type == "contractor" {
        return Err(invalid(
            "WORKER_TYPE_INVALID",
            "Contractor worker and employment types must agree.",
        ));
    }
    Ok(())
}

fn company_authority_binds(identity: &WsUnitIdentity, now: i64) -> Vec<Bind> {
    vec![
        text_bind(&identity.assignment_id),
        text_bind(&identity.company_id),
        text_bind("organization.manage"),
        Bind::Int(now),
        Bind::Int(now),
    ]
}

fn company_authority_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_AUTHORITY_REQUIRED",
        "A company-authorized HR administrator or owner is required.",
    )
}

/// Retained `saveDirectoryPerson` preparation in TS order: current
/// read, org snapshot, placement checks/guards, member-link arm,
/// staff-org validation, version/email guards, person/engagement
/// stages, level + link + position + history stages, roster-exit
/// check. Recommendation acceptance is pinned off by the engine
/// (`valid_profile`); accepting either fails closed.
async fn prepare_directory(
    connection: &mut PgConnection,
    identity: &WsUnitIdentity,
    registry: &WsUnitRegistry,
    person_id: Option<&str>,
    input: &Value,
    key: &str,
    now: i64,
) -> Result<(Vec<Step>, WorkflowOutput), BusinessError> {
    let parsed = parse_directory(input)?;
    if field(input, "acceptRecommendedPay") == Some(&Value::Bool(true))
        || field(input, "acceptRecommendedLeave") == Some(&Value::Bool(true))
    {
        return Err(unavailable());
    }
    let current = match person_id {
        Some(person) => {
            let row = PgWsBackend.directory_person_on(
                connection,
                &identity.company_id,
                person,
                parsed.engagement_id.as_deref(),
                identity.branch_id.as_deref(),
                identity.department_id.as_deref(),
            )
            .await?;
            Some(row)
        }
        None => None,
    };
    let id = person_id
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("person-{key}"));
    let engagement = current
        .as_ref()
        .and_then(|row| text_field(row, "engagement_id"))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| format!("eng-{key}"));
    let version = if current.is_some() {
        parsed.expected_version + 1
    } else {
        1
    };
    let mut steps: Vec<Step> = vec![org_graph_guard(connection, identity).await?];
    placement_checks(identity, &parsed)?;
    steps.push(guard_step(
        SQL_BRANCH_ACTIVE_GUARD,
        vec![text_bind(&parsed.branch_id), text_bind(&identity.company_id)],
        source_guard_error(),
    ));
    steps.push(guard_step(
        SQL_DEPARTMENT_GUARD,
        vec![
            opt_bind(parsed.department_id.clone()),
            opt_bind(parsed.department_id.clone()),
            text_bind(&identity.company_id),
            text_bind(&parsed.branch_id),
        ],
        source_guard_error(),
    ));
    steps.push(registry_guard(
        PP_GUARD_PEOPLE_MANAGER_OPTIONAL,
        vec![
            opt_bind(parsed.manager_person_id.clone()),
            opt_bind(parsed.manager_person_id.clone()),
            text_bind(&identity.company_id),
        ],
        source_guard_error(),
    )?);
    if let Some(linked) = &parsed.linked_member_user_id {
        let authority_rows = read_sql(
            connection,
            SQL_COMPANY_AUTHORITY,
            &company_authority_binds(identity, now),
        )
        .await?;
        if authority_rows.is_empty() {
            return Err(company_authority_required());
        }
        // The control-DB account email read stays with the engine
        // subject check (module doc); the holding-side mismatch
        // check and both guards run here in TS order.
        if let Some(current_user) = current.as_ref().and_then(|row| text_field(row, "user_id"))
            && current_user != *linked
        {
            return Err(invalid(
                "MEMBER_LINK_INVALID",
                "Choose the existing company member and their verified account email.",
            ));
        }
        steps.push(guard_step(
            SQL_COMPANY_AUTHORITY_GUARD,
            company_authority_binds(identity, now),
            company_authority_required(),
        ));
        steps.push(guard_step(
            SQL_MEMBER_LINK_GUARD,
            vec![
                text_bind(linked),
                text_bind(&identity.company_id),
                Bind::Int(now),
                Bind::Int(now),
                text_bind(linked),
                text_bind(&identity.company_id),
                text_bind(&id),
            ],
            source_guard_error(),
        ));
    }
    let current_level = current
        .as_ref()
        .and_then(|row| text_field(row, "level_id"))
        .filter(|value| !value.is_empty());
    let level_id = parsed.level_id.clone().or_else(|| current_level.clone());
    let current_position = current
        .as_ref()
        .and_then(|row| text_field(row, "position_id"))
        .filter(|value| !value.is_empty());
    let position_id = match &parsed.position_id {
        None => current_position.clone(),
        Some(value) => value.clone(),
    };
    let active_engagement =
        current.as_ref().and_then(|row| text_field(row, "engagement_status")).as_deref()
            == Some("active");
    validate_staff(
        connection,
        identity,
        &id,
        &Some(parsed.branch_id.clone()),
        &parsed.department_id,
        &position_id,
        &level_id,
        &parsed.manager_person_id,
        active_engagement,
        now,
    )
    .await?;
    if active_engagement && level_id.is_none() {
        return Err(invalid(
            "LEVEL_REQUIRED",
            "Assign a staff level before updating an active engagement.",
        ));
    }
    if current.is_some() {
        let expected_engagement_version = parsed
            .expected_engagement_version
            .unwrap_or_else(|| {
                current
                    .as_ref()
                    .and_then(|row| int_field(row, "engagement_version"))
                    .unwrap_or_default()
            });
        steps.push(registry_guard(
            PP_GUARD_HR_ENGAGEMENT_VERSION,
            vec![text_bind(&engagement), Bind::Int(expected_engagement_version)],
            source_guard_error(),
        )?);
    }
    steps.push(registry_guard(
        PP_GUARD_PEOPLE_EMAIL_UNIQUE,
        vec![
            text_bind(&identity.company_id),
            text_bind(&parsed.email),
            text_bind(&id),
        ],
        source_guard_error(),
    )?);
    if parsed.manager_person_id.as_deref() == Some(id.as_str()) {
        return Err(invalid(
            "SELF_MANAGER",
            "A person cannot report to themselves.",
        ));
    }
    if let Some(row) = &current {
        steps.push(registry_guard(
            PP_GUARD_PEOPLE_ACTIVE_VERSION,
            vec![text_bind(&id), Bind::Int(parsed.expected_version)],
            source_guard_error(),
        )?);
        let work_email = match &parsed.work_email {
            None => text_field(row, "work_email").filter(|value| !value.is_empty()),
            Some(value) => value.clone(),
        };
        let work_phone = match &parsed.work_phone {
            None => text_field(row, "work_phone").filter(|value| !value.is_empty()),
            Some(value) => value.clone(),
        };
        steps.push(Step::Command {
            kind: "pp_people_directory_stmt_1",
            binds: vec![
                text_bind(&parsed.legal_name),
                opt_bind(parsed.preferred_name.clone()),
                text_bind(&parsed.email),
                opt_bind(parsed.phone.clone()),
                opt_bind(work_email),
                opt_bind(work_phone),
                text_bind(&parsed.country_code),
                Bind::Int(now),
                text_bind(&id),
            ],
        });
        steps.push(Step::Command {
            kind: "pp_people_directory_stmt_2",
            binds: vec![
                text_bind(&parsed.branch_id),
                opt_bind(parsed.department_id.clone()),
                text_bind(&parsed.job_title),
                text_bind(&parsed.worker_type),
                text_bind(&parsed.employment_type),
                text_bind(&parsed.start_date),
                text_bind(&parsed.currency),
                opt_bind(parsed.manager_person_id.clone()),
                Bind::Int(now),
                text_bind(&engagement),
            ],
        });
        steps.push(Step::Command {
            kind: "pp_operations_people_directory_facts_stmt_1",
            binds: vec![
                text_bind(&parsed.legal_name),
                text_bind(&parsed.branch_id),
                opt_bind(parsed.department_id.clone()),
                text_bind(&id),
            ],
        });
    } else {
        steps.push(Step::Command {
            kind: "pp_people_directory_stmt_3",
            binds: vec![
                text_bind(&id),
                text_bind(&identity.company_id),
                text_bind(&parsed.legal_name),
                opt_bind(parsed.preferred_name.clone()),
                text_bind(&parsed.email),
                opt_bind(parsed.phone.clone()),
                opt_bind(parsed.work_email.clone().flatten()),
                opt_bind(parsed.work_phone.clone().flatten()),
                text_bind(&parsed.country_code),
                text_bind(&identity.user_id),
                Bind::Int(now),
                Bind::Int(now),
            ],
        });
        steps.push(Step::Command {
            kind: "pp_people_directory_stmt_4",
            binds: vec![
                text_bind(&engagement),
                text_bind(&id),
                text_bind(&identity.company_id),
                text_bind(&parsed.branch_id),
                opt_bind(parsed.department_id.clone()),
                text_bind(&parsed.worker_type),
                text_bind(&parsed.employment_type),
                text_bind(&parsed.start_date),
                text_bind(&parsed.job_title),
                text_bind(&parsed.currency),
                opt_bind(parsed.manager_person_id.clone()),
                text_bind(&identity.user_id),
                Bind::Int(now),
                Bind::Int(now),
            ],
        });
        steps.push(Step::Command {
            kind: "pp_operations_people_directory_facts_stmt_2",
            binds: vec![
                text_bind(&format!("employee-{key}")),
                text_bind(&id),
                text_bind(&identity.company_id),
                text_bind(&parsed.branch_id),
                opt_bind(parsed.department_id.clone()),
                text_bind(&parsed.legal_name),
                Bind::Int(now),
            ],
        });
    }
    if let Some(level) = &level_id {
        steps.push(guard_step(
            SQL_LEVEL_ACTIVE_GUARD,
            vec![text_bind(level), text_bind(&identity.company_id)],
            source_guard_error(),
        ));
        if current_level.as_deref() != Some(level.as_str()) {
            steps.push(Step::Sql {
                sql: SQL_LEVEL_HISTORY_INSERT,
                binds: vec![
                    text_bind(&format!("level-history-{key}")),
                    text_bind(&engagement),
                    opt_bind(current_level.clone()),
                    text_bind(level),
                    text_bind(&identity.user_id),
                    text_bind("Engagement details updated"),
                    text_bind(key),
                    Bind::Int(now),
                ],
            });
        }
        steps.push(Step::Command {
            kind: "pp_people_directory_stmt_5",
            binds: vec![text_bind(level), text_bind(&engagement)],
        });
    }
    if let Some(linked) = &parsed.linked_member_user_id {
        steps.push(Step::Command {
            kind: "pp_people_directory_stmt_6",
            binds: vec![text_bind(linked), text_bind(&id)],
        });
        steps.push(Step::Command {
            kind: "pp_operations_people_directory_facts_stmt_3",
            binds: vec![text_bind(linked), text_bind(&id)],
        });
    }
    steps.push(Step::Command {
        kind: "pp_people_directory_stmt_7",
        binds: vec![opt_bind(position_id.clone()), text_bind(&engagement)],
    });
    let before = json!({
        "positionId": current_position,
        "levelId": current_level,
        "managerPersonId": current.as_ref().and_then(|row| text_field(row, "manager_person_id")),
        "branchId": current.as_ref().and_then(|row| text_field(row, "branch_id")),
        "departmentId": current.as_ref().and_then(|row| text_field(row, "department_id")),
    });
    let after = json!({
        "positionId": position_id,
        "levelId": level_id,
        "managerPersonId": parsed.manager_person_id,
        "branchId": parsed.branch_id,
        "departmentId": parsed.department_id,
    });
    steps.push(Step::Command {
        kind: "pp_people_directory_stmt_8",
        binds: vec![
            text_bind(&format!("org-history-{key}")),
            text_bind(&identity.company_id),
            text_bind(&engagement),
            text_bind(&before.to_string()),
            text_bind(&after.to_string()),
            text_bind(&identity.user_id),
            text_bind(&parsed.reason),
            text_bind(key),
            Bind::Int(now),
        ],
    });
    if let Some(previous_position) = &current_position
        && Some(previous_position) != position_id.as_ref()
    {
        let previous = roster_required(connection, identity, previous_position).await?;
        let next = match &position_id {
            Some(next_position) => {
                Some(roster_required(connection, identity, next_position).await?)
            }
            None => None,
        };
        if previous == Some(1_i64) && next.flatten() != Some(1_i64) {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "NATIVE_PEOPLE_WORKFORCE_REQUIRED",
                "A roster-required position exit must use the native People directory command.",
            ));
        }
    }
    let operation = if person_id.is_some() {
        OP_DIRECTORY_UPDATE
    } else {
        OP_DIRECTORY_CREATE
    };
    let result = json!({"id": id, "version": version});
    let marked = registry
        .mark_result(identity, key, operation, result)
        .unwrap_or_else(|_| json!({"id": id, "version": version}));
    Ok((
        steps,
        WorkflowOutput {
            version,
            result: CommandJson::from_serializable(&marked)?,
            event_scope: None,
        },
    ))
}

async fn roster_required(
    connection: &mut PgConnection,
    identity: &WsUnitIdentity,
    position_id: &str,
) -> Result<Option<i64>, BusinessError> {
    let rows = read_sql(
        connection,
        SQL_ROSTER_REQUIRED,
        &[text_bind(&identity.company_id), text_bind(position_id)],
    )
    .await?;
    Ok(rows.first().and_then(|row| int_field(row, "roster_required")))
}

/// Retained placement-only `saveLifecycle` preparation (submit arm):
/// graph guard, preview recompute, legacy/token/active-case gates,
/// case upsert + review snapshot + departure reason + placement
/// tasks. Legacy supersede consumption, outgoing kinds and
/// clearance tasks fail closed (module doc).
async fn prepare_submit(
    connection: &mut PgConnection,
    identity: &WsUnitIdentity,
    registry: &WsUnitRegistry,
    input: &Value,
    key: &str,
    token: &str,
    now: i64,
) -> Result<(Vec<Step>, WorkflowOutput), BusinessError> {
    let parsed = parse_placement(input)?;
    if !is_incoming(&parsed.kind) {
        return Err(unavailable());
    }
    if parsed.departure_reason.as_deref() == Some("retirement") && parsed.kind != "offboarding" {
        return Err(invalid(
            "RETIREMENT_KIND",
            "Retirement uses offboarding.",
        ));
    }
    let id = parsed
        .case_id
        .clone()
        .unwrap_or_else(|| format!("lifecycle-{key}"));
    let mut steps: Vec<Step> = vec![org_graph_guard(connection, identity).await?];
    let facts = preview_facts(connection, identity, input, &parsed, now).await?;
    let current = match &parsed.case_id {
        Some(case_id) => {
            let rows = read_rows(
                connection,
                RD_LIFECYCLE_CASE_ROW,
                &[text_bind(&identity.company_id), text_bind(case_id)],
            )
            .await?;
            rows.into_iter().next()
        }
        None => None,
    };
    if current
        .as_ref()
        .and_then(|row| text_field(row, "workflow"))
        .as_deref()
        == Some("legacy")
    {
        return Err(conflict(
            "LEGACY_CASE_REQUIRES_NEW_PLACEMENT",
            "Start a new HR placement and explicitly supersede the legacy access case.",
        ));
    }
    if facts.legacy.is_some() {
        // The §7 signature carries no supersede confirmation; the
        // TS legacy-consume effects stay unreachable here.
        return Err(invalid(
            "LEGACY_SUPERSEDE_REQUIRED",
            "Confirm that the existing access case will be cancelled before submitting this HR placement.",
        ));
    }
    if parsed.kind == "onboarding" {
        let active = read_rows(
            connection,
            RD_LIFECYCLE_ACTIVE_CASE,
            &[
                text_bind(&identity.company_id),
                text_bind(&parsed.engagement_id),
                text_bind(""),
            ],
        )
        .await?;
        if !active.is_empty() {
            return Err(conflict(
                "TRANSFER_REQUIRED",
                "This engagement has already been onboarded. Use a transfer to review replacement access.",
            ));
        }
    }
    if parsed.case_id.is_some() {
        let editable = current.as_ref().is_some_and(|row| {
            matches!(text_field(row, "status").as_deref(), Some("draft" | "waiting_it"))
                && text_field(row, "person_id").as_deref() == Some(parsed.person_id.as_str())
                && text_field(row, "kind").as_deref() == Some(parsed.kind.as_str())
                && text_field(row, "engagement_id").as_deref()
                    == Some(parsed.engagement_id.as_str())
        });
        if !editable {
            return Err(conflict(
                "PEOPLE_CHANGED",
                "Only this person's draft or waiting case can be edited.",
            ));
        }
    }
    if token != facts.token {
        return Err(conflict(
            "PREVIEW_CHANGED",
            "Review the current access and affected accounts before submitting.",
        ));
    }
    if !facts.ready {
        return Err(invalid(
            "PLACEMENT_NOT_READY",
            "The placement is not ready. Review the blockers and preview again.",
        ));
    }
    let version = parsed.expected_version + 1;
    if current.is_some() {
        steps.push(registry_guard(
            PP_GUARD_LIFECYCLE_CASE_VERSION_CURRENT,
            vec![text_bind(&id), Bind::Int(parsed.expected_version)],
            source_guard_error(),
        )?);
    } else {
        steps.push(registry_guard(
            PP_GUARD_LIFECYCLE_CASE_NOOP,
            vec![Bind::Int(parsed.expected_version)],
            source_guard_error(),
        )?);
    }
    let save_position = match &parsed.position_id {
        Some(position_id) => {
            let rows = read_sql(
                connection,
                SQL_SAVE_POSITION,
                &[text_bind(&identity.company_id), text_bind(position_id)],
            )
            .await?;
            rows.into_iter().next()
        }
        None => None,
    };
    let engagement = &facts.engagement;
    let snapshot = json!({
        "engagementVersion": int_field(engagement, "version"),
        "engagementPlacement": {
            "position_id": text_field(engagement, "position_id"),
            "branch_id": text_field(engagement, "branch_id"),
            "department_id": text_field(engagement, "department_id"),
            "level_id": text_field(engagement, "level_id"),
            "manager_person_id": text_field(engagement, "manager_person_id"),
            "job_title": text_field(engagement, "job_title"),
            "status": text_field(engagement, "status"),
            "start_date": text_field(engagement, "start_date"),
            "end_date": text_field(engagement, "end_date"),
        },
        "levelId": save_position.as_ref().and_then(|row| text_field(row, "level_id")),
        "positionBranch": save_position.as_ref().and_then(|row| text_field(row, "branch_id")),
        "positionDepartment": save_position.as_ref().and_then(|row| text_field(row, "department_id")),
    });
    steps.push(guard_step(
        SQL_CASE_NOT_FOREIGN,
        vec![text_bind(&id), text_bind(&identity.company_id)],
        source_guard_error(),
    ));
    steps.push(Step::Command {
        kind: "people_lifecycle_stmt_3",
        binds: vec![
            text_bind(&id),
            text_bind(&identity.company_id),
            text_bind(&parsed.person_id),
            text_bind(&parsed.engagement_id),
            text_bind(&parsed.kind),
            text_bind("scheduled"),
            Bind::Int(version),
            Bind::Int(parsed.effective_at),
            Bind::OptText(None),
            Bind::OptInt(None),
            text_bind(&serde_json::to_string(input).unwrap_or_default()),
            text_bind(&identity.user_id),
            Bind::Int(now),
        ],
    });
    steps.push(Step::Command {
        kind: "people_lifecycle_stmt_4",
        binds: vec![
            text_bind(&snapshot.to_string()),
            text_bind(&identity.assignment_id),
            text_bind("placement"),
            text_bind(&id),
        ],
    });
    steps.push(Step::Command {
        kind: "people_lifecycle_stmt_6",
        binds: vec![
            text_bind(parsed.departure_reason.as_deref().unwrap_or("other")),
            text_bind(&id),
            text_bind(&identity.company_id),
        ],
    });
    let settings_rows = read_rows(
        connection,
        RD_LIFECYCLE_SETTINGS_DEFINITION,
        &[text_bind(&identity.company_id)],
    )
    .await?;
    let settings = settings_rows.first().and_then(|row| field(row, "definition")).cloned();
    let it_assignee = settings
        .as_ref()
        .and_then(|definition| text_field(definition, "itAssigneeId"));
    let mut tasks: Vec<(String, bool)> = settings
        .as_ref()
        .and_then(|definition| field(definition, "onboardingTasks"))
        .and_then(Value::as_array)
        .map(|titles| {
            titles
                .iter()
                .filter_map(Value::as_str)
                .map(|title| (title.to_owned(), false))
                .collect()
        })
        .unwrap_or_default();
    tasks.push(("Prepare access for employee placement".to_owned(), true));
    for (index, (title, privileged)) in tasks.iter().enumerate() {
        steps.push(Step::Command {
            kind: "people_lifecycle_stmt_8",
            binds: vec![
                text_bind(&format!("{id}-task-{index}")),
                text_bind(&identity.company_id),
                text_bind(&id),
                text_bind(title),
                opt_bind(it_assignee.clone()),
                Bind::Int(now),
                Bind::Bool(*privileged),
            ],
        });
    }
    let result = json!({"id": id, "version": version, "status": "scheduled"});
    let marked = registry
        .mark_result(identity, key, OP_LIFECYCLE_SUBMIT, result)
        .unwrap_or_else(|_| json!({"id": id, "version": version, "status": "scheduled"}));
    let scope_field = |value: &Option<String>| match value {
        Some(text) => CommandField::Value(text.clone()),
        None => CommandField::Null,
    };
    Ok((
        steps,
        WorkflowOutput {
            version,
            result: CommandJson::from_serializable(&marked)?,
            event_scope: Some(CommandEventScope {
                company_id: CompanyId::new(identity.company_id.clone())
                    .map_err(|_| unavailable())?,
                branch_id: scope_field(&text_field(engagement, "branch_id")),
                department_id: scope_field(&text_field(engagement, "department_id")),
            }),
        },
    ))
}

/// Retained `cancelLifecycle` preparation: case row, definition
/// engagement scope, effective gate, then the open-case guard and
/// cancel effects in TS order (same SQL family as the landed
/// lifecycle-writes cancel slice).
async fn prepare_cancel(
    connection: &mut PgConnection,
    identity: &WsUnitIdentity,
    registry: &WsUnitRegistry,
    case_id: &str,
    expected_version: i64,
    key: &str,
    now: i64,
) -> Result<(Vec<Step>, WorkflowOutput), BusinessError> {
    let rows = read_rows(
        connection,
        RD_LIFECYCLE_CASE_ROW,
        &[text_bind(&identity.company_id), text_bind(case_id)],
    )
    .await?;
    let row = rows.into_iter().next().ok_or_else(|| {
        BusinessError::new(
            FailureKind::NotFound,
            "CASE_NOT_FOUND",
            "Lifecycle case not found.",
        )
    })?;
    let definition = field(&row, "definition")
        .filter(|value| !value.is_null())
        .ok_or_else(unavailable)?;
    let person_id = text_field(definition, "personId").ok_or_else(unavailable)?;
    let engagement_id = text_field(definition, "engagementId").ok_or_else(unavailable)?;
    engagement_row(connection, identity, &engagement_id, &person_id).await?;
    let status = text_field(&row, "status").unwrap_or_default();
    let effective_at = int_field(&row, "effective_at").unwrap_or_default();
    if already_effective(&status, effective_at, now) {
        return Err(conflict(
            "ALREADY_EFFECTIVE",
            "This change has taken effect. Request new access to restore it.",
        ));
    }
    let steps = vec![
        registry_guard(
            PP_GUARD_LIFECYCLE_OPEN_CASE,
            vec![
                text_bind(case_id),
                text_bind(&identity.company_id),
                Bind::Int(expected_version),
            ],
            conflict(
                "ALREADY_EFFECTIVE",
                "This change has taken effect. Request new access to restore it.",
            ),
        )?,
        Step::Sql {
            sql: SQL_CANCEL_CASE,
            binds: vec![
                Bind::Int(now),
                text_bind(case_id),
                text_bind(&identity.company_id),
            ],
        },
        Step::Sql {
            sql: SQL_CANCEL_CUTOFFS,
            binds: vec![
                Bind::Int(now),
                text_bind(case_id),
                text_bind(&identity.company_id),
            ],
        },
        Step::Sql {
            sql: SQL_CANCEL_REVOKE,
            binds: vec![
                Bind::Int(now),
                text_bind(case_id),
                text_bind(&identity.company_id),
            ],
        },
        Step::Sql {
            sql: SQL_CANCEL_FAIL_REVIEW,
            binds: vec![text_bind(case_id), text_bind(&identity.company_id)],
        },
        Step::Sql {
            sql: SQL_CANCEL_TASKS,
            binds: vec![text_bind(case_id), text_bind(&identity.company_id)],
        },
    ];
    let result = json!({"id": case_id, "status": "cancelled"});
    let marked = registry
        .mark_result(identity, key, OP_LIFECYCLE_CANCEL, result)
        .unwrap_or_else(|_| json!({"id": case_id, "status": "cancelled"}));
    Ok((
        steps,
        WorkflowOutput {
            version: expected_version + 1,
            result: CommandJson::from_serializable(&marked)?,
            event_scope: None,
        },
    ))
}

fn already_effective(status: &str, effective_at: i64, now: i64) -> bool {
    status == "completed"
        || status == "cancelled"
        || (status == "scheduled" && effective_at <= now)
}

/// P-12 directory write on the caller connection (TS
/// `saveProjectWorkerDirectoryOwned`): `{id, version}` committed
/// through the workflow ledger; the stored result carries the
/// binding proof marker when a binding is active.
pub async fn save_directory_person_on(
    connection: &mut PgConnection,
    identity: &WsUnitIdentity,
    registry: &WsUnitRegistry,
    person_id: Option<&str>,
    input: &Value,
    key: &str,
) -> Result<Value, BusinessError> {
    require_permission(identity, "people.manage")?;
    let operation = if person_id.is_some() {
        OP_DIRECTORY_UPDATE
    } else {
        OP_DIRECTORY_CREATE
    };
    let fingerprint = registry.binding_input(identity, key, operation, input)?;
    let record_id = person_id
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("person-{key}"));
    let request = WorkflowRequest {
        key: key.to_owned(),
        operation: operation.to_owned(),
        record_id,
        input: CommandJson::from_serializable(&fingerprint)?,
    };
    let now = now_ms();
    execute_job(
        connection,
        identity,
        request,
        Job::Directory {
            identity: identity.clone(),
            registry: registry.clone(),
            person_id: person_id.map(ToOwned::to_owned),
            input: input.clone(),
            key: key.to_owned(),
            now,
        },
        now,
    )
    .await
}

/// P-13 placement preview on the caller connection (TS
/// `previewProjectWorkerPlacementOwned`): `{token, ready, blockers}`.
pub async fn preview_lifecycle_on(
    connection: &mut PgConnection,
    identity: &WsUnitIdentity,
    input: &Value,
) -> Result<Value, BusinessError> {
    if !(has_permission(identity, "people.manage")
        || has_permission(identity, "iam.read")
        || has_permission(identity, "organization.manage"))
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PERMISSION_REQUIRED",
            "People access is unavailable for this role.",
        ));
    }
    let parsed = parse_placement(input)?;
    if parsed.departure_reason.as_deref() == Some("retirement") && parsed.kind != "offboarding" {
        return Err(invalid(
            "RETIREMENT_KIND",
            "Retirement uses offboarding.",
        ));
    }
    if parsed.accept_recommended_pay && !has_permission(identity, "people.compensation.read") {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PAY_ACCESS_REQUIRED",
            "Compensation access is required.",
        ));
    }
    let facts = preview_facts(connection, identity, input, &parsed, now_ms()).await?;
    Ok(json!({
        "token": facts.token,
        "ready": facts.ready,
        "blockers": facts.blockers,
    }))
}

/// P-13 placement submit on the caller connection (TS
/// `submitProjectWorkerPlacementOwned`):
/// `{id, version, status: "scheduled"}` ledger-committed.
pub async fn save_lifecycle_on(
    connection: &mut PgConnection,
    identity: &WsUnitIdentity,
    registry: &WsUnitRegistry,
    input: &Value,
    key: &str,
    token: &str,
) -> Result<Value, BusinessError> {
    require_permission(identity, "people.manage")?;
    let fingerprint = registry.binding_input(identity, key, OP_LIFECYCLE_SUBMIT, input)?;
    let parsed = parse_placement(input)?;
    let record_id = parsed
        .case_id
        .clone()
        .unwrap_or_else(|| format!("lifecycle-{key}"));
    let request = WorkflowRequest {
        key: key.to_owned(),
        operation: OP_LIFECYCLE_SUBMIT.to_owned(),
        record_id,
        input: CommandJson::from_serializable(&fingerprint)?,
    };
    let now = now_ms();
    execute_job(
        connection,
        identity,
        request,
        Job::Submit {
            identity: identity.clone(),
            registry: registry.clone(),
            input: input.clone(),
            key: key.to_owned(),
            token: token.to_owned(),
            now,
        },
        now,
    )
    .await
}

/// P-13 placement cancel on the caller connection (TS
/// `cancelProjectWorkerPlacementOwned`): `{id, status: "cancelled"}`.
pub async fn cancel_lifecycle_on(
    connection: &mut PgConnection,
    identity: &WsUnitIdentity,
    registry: &WsUnitRegistry,
    case_id: &str,
    expected_version: i64,
    key: &str,
) -> Result<Value, BusinessError> {
    require_permission(identity, "people.manage")?;
    let fallback = json!({"id": case_id, "expectedVersion": expected_version});
    let fingerprint = registry.binding_input(identity, key, OP_LIFECYCLE_CANCEL, &fallback)?;
    let request = WorkflowRequest {
        key: key.to_owned(),
        operation: OP_LIFECYCLE_CANCEL.to_owned(),
        record_id: case_id.to_owned(),
        input: CommandJson::from_serializable(&fingerprint)?,
    };
    let now = now_ms();
    execute_job(
        connection,
        identity,
        request,
        Job::Cancel {
            identity: identity.clone(),
            registry: registry.clone(),
            case_id: case_id.to_owned(),
            expected_version,
            key: key.to_owned(),
            now,
        },
        now,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::application::WsConsumer;
    use crate::adapters::native_r3_learning_worker_startup::pg_backend::WsNativeBinding;

    fn identity() -> WsUnitIdentity {
        WsUnitIdentity {
            holding_id: "holding-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: None,
            department_id: None,
            user_id: "user-1".to_owned(),
            assignment_id: "assignment-1".to_owned(),
            role: json!("hr_admin"),
            authority: Value::Null,
            iam: json!({"permissions": ["people.manage", "organization.manage"], "personId": null}),
            assignment_scope_kind: String::new(),
            assignment_scope_node_id: None,
        }
    }

    fn directory_input() -> Value {
        json!({
            "legalName": "Ada Lovelace", "preferredName": "", "email": "ADA@Example.com",
            "phone": "", "workEmail": "", "countryCode": "TH", "branchId": "branch-1",
            "departmentId": null, "jobTitle": "Engineer", "workerType": "employee",
            "employmentType": "salaried", "startDate": "2026-01-05", "currency": "THB",
            "managerPersonId": null, "levelId": "level-1", "positionId": "position-1",
            "reason": "Worker preparation", "linkedMemberUserId": "user-1",
            "expectedVersion": 1, "engagementId": "eng-1", "expectedEngagementVersion": 2,
            "acceptRecommendedPay": false, "acceptRecommendedLeave": false,
        })
    }

    #[test]
    fn today_matches_unix_epoch_and_known_dates() {
        assert_eq!(today_of(0), "1970-01-01");
        assert_eq!(today_of(1_767_571_200_000), "2026-01-05");
        assert_eq!(today_of(1_767_571_200_000 + 86_400_000 - 1), "2026-01-05");
    }

    #[test]
    fn sha256_hex_matches_known_vector() {
        assert_eq!(
            sha256_hex("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn parse_directory_applies_zod_defaults() {
        let parsed = parse_directory(&directory_input()).expect("valid input");
        assert_eq!(parsed.email, "ada@example.com");
        assert_eq!(parsed.preferred_name, None);
        assert_eq!(parsed.phone, None);
        assert_eq!(parsed.work_email, Some(None));
        assert_eq!(parsed.position_id, Some(Some("position-1".to_owned())));
        assert_eq!(parsed.department_id, None);
        assert_eq!(parsed.expected_engagement_version, Some(2));
    }

    #[test]
    fn parse_directory_distinguishes_absent_position_from_null() {
        let mut absent = directory_input();
        absent.as_object_mut().expect("object").remove("positionId");
        assert_eq!(parse_directory(&absent).expect("valid").position_id, None);
        let mut null = directory_input();
        null["positionId"] = Value::Null;
        assert_eq!(parse_directory(&null).expect("valid").position_id, Some(None));
    }

    #[test]
    fn placement_checks_follow_retained_order() {
        let mut identity = identity();
        let contractor = parse_directory(&{
            let mut value = directory_input();
            value["workerType"] = json!("contractor");
            value
        })
        .expect("parse");
        assert_eq!(
            placement_checks(&identity, &contractor).expect_err("contractor").code,
            "EXTERNAL_ACCESS_REQUIRED"
        );
        let bad_employment = parse_directory(&{
            let mut value = directory_input();
            value["employmentType"] = json!("contractor");
            value
        })
        .expect("parse");
        assert_eq!(
            placement_checks(&identity, &bad_employment).expect_err("employment").code,
            "WORKER_TYPE_INVALID"
        );
        identity.branch_id = Some("branch-9".to_owned());
        let scoped = parse_directory(&directory_input()).expect("parse");
        assert_eq!(
            placement_checks(&identity, &scoped).expect_err("scope").code,
            "SCOPE_FORBIDDEN"
        );
    }

    fn person(person_id: &str, level: Option<i64>, manager: Option<&str>) -> OrgPerson {
        OrgPerson {
            person_id: person_id.to_owned(),
            company_id: Some("company-1".to_owned()),
            level_number: level,
            manager_person_id: manager.map(ToOwned::to_owned),
            position_id: Some("position-1".to_owned()),
            status: Some("active".to_owned()),
            person_status: Some("active".to_owned()),
            start_date: Some("2026-01-01".to_owned()),
            ..Default::default()
        }
    }

    fn position() -> OrgPosition {
        OrgPosition {
            id: "position-1".to_owned(),
            company_id: Some("company-1".to_owned()),
            active: 1,
            ..Default::default()
        }
    }

    #[test]
    fn reporting_issues_cover_level_position_and_cycle() {
        let positions = vec![position()];
        let candidate = person("person-1", None, None);
        let issues = reporting_issues(&candidate, &[candidate.clone()], &positions, "2026-06-01");
        assert!(issues.contains(&"Assign one of the six staff levels."));
        assert!(issues.contains(&"Assign a reporting manager."));

        let looping = person("person-1", Some(3), Some("person-1"));
        let issues = reporting_issues(&looping, &[looping.clone()], &positions, "2026-06-01");
        assert!(issues.contains(&"Correct the circular reporting relationship."));

        let manager = person("person-2", Some(2), None);
        let junior = person("person-1", Some(3), Some("person-2"));
        let issues = reporting_issues(&junior, &[junior.clone(), manager], &positions, "2026-06-01");
        assert!(!issues.iter().any(|issue| issue.contains("manager")));
    }

    #[test]
    fn validate_pure_required_and_position_paths() {
        let positions = vec![position()];
        let incomplete = person("person-1", None, None);
        let error = validate_staff_pure(&incomplete, &[incomplete.clone()], &positions, true, "2026-06-01")
            .expect_err("required incomplete");
        assert_eq!(error.code, "STAFF_ORGANIZATION_INCOMPLETE");

        let mut wrong_position = person("person-1", Some(3), None);
        wrong_position.position_id = Some("position-9".to_owned());
        let error = validate_staff_pure(
            &wrong_position,
            &[wrong_position.clone()],
            &positions,
            false,
            "2026-06-01",
        )
        .expect_err("position invalid");
        assert_eq!(error.code, "POSITION_INVALID");

        let missing_manager = person("person-1", Some(3), Some("person-9"));
        let error = validate_staff_pure(
            &missing_manager,
            &[missing_manager.clone()],
            &positions,
            false,
            "2026-06-01",
        )
        .expect_err("manager invalid");
        assert_eq!(error.code, "MANAGER_INVALID");
    }

    #[test]
    fn legacy_evaluation_gates_in_order() {
        let identity = identity();
        let row = json!({
            "id": "case-1", "version": 3, "status": "scheduled", "kind": "offboarding",
            "effective_at": 500, "branch_id": null, "department_id": null,
        });
        let error = evaluate_legacy(&identity, Some(&row), 100).expect_err("departure");
        assert_eq!(error.code, "LEGACY_DEPARTURE_ACTIVE");

        let row = json!({
            "id": "case-1", "version": 3, "status": "scheduled", "kind": "onboarding",
            "effective_at": 500, "branch_id": null, "department_id": null,
        });
        let error = evaluate_legacy(&identity, Some(&row), 500).expect_err("effective");
        assert_eq!(error.code, "LEGACY_CASE_EFFECTIVE");
        let case = evaluate_legacy(&identity, Some(&row), 499)
            .expect("not yet effective")
            .expect("present");
        assert_eq!(case.id, "case-1");
        assert_eq!(case.version, 3);
    }

    #[test]
    fn already_effective_covers_terminal_and_scheduled_times() {
        assert!(already_effective("completed", 0, 100));
        assert!(already_effective("cancelled", 0, 100));
        assert!(already_effective("scheduled", 100, 100));
        assert!(!already_effective("scheduled", 101, 100));
        assert!(!already_effective("draft", 0, 100));
    }

    #[test]
    fn visible_respects_actor_scope_only() {
        let mut identity = identity();
        let branch = Some("branch-1".to_owned());
        assert!(visible(&identity, &branch, &None));
        identity.branch_id = Some("branch-1".to_owned());
        assert!(visible(&identity, &branch, &None));
        assert!(!visible(&identity, &Some("branch-2".to_owned()), &None));
        assert!(!visible(&identity, &None, &None));
    }

    #[test]
    fn parse_placement_reads_engine_shape() {
        let parsed = parse_placement(&json!({
            "kind": "onboarding", "personId": "person-1", "engagementId": "eng-1",
            "positionId": "position-1", "managerPersonId": null, "effectiveAt": 123,
            "timezone": null, "reason": "Placement", "expectedVersion": 0,
            "acceptRecommendedPay": false, "acceptRecommendedLeave": false,
        }))
        .expect("valid");
        assert_eq!(parsed.position_id.as_deref(), Some("position-1"));
        assert_eq!(parsed.manager_person_id, None);
        assert_eq!(parsed.effective_at, 123);
        assert_eq!(parsed.case_id, None);
    }

    #[test]
    fn command_actor_mint_matches_sealed_template() {
        let mut identity = identity();
        let actor = command_actor(&identity).expect("mint");
        assert_eq!(actor.role, "hr_admin");
        assert_eq!(actor.assignment_scope_kind, "holding");
        assert_eq!(actor.branch_id, CommandField::Null);
        assert_eq!(actor.authority, CommandField::Null);
        actor.validate().expect("derived holding actor validates");
        identity.branch_id = Some("branch-2".to_owned());
        let scoped = command_actor(&identity).expect("mint scoped");
        assert_eq!(scoped.assignment_scope_kind, "branch");
        assert_eq!(scoped.assignment_scope_node_id.as_deref(), Some("branch-2"));
        let again = command_actor(&identity).expect("mint again");
        assert_eq!(scoped, again);
        let mut sealed = identity.clone();
        sealed.branch_id = Some("branch-2".to_owned());
        sealed.authority =
            json!({"sessionId": "session-9", "revision": 7, "assignmentVersion": 3});
        sealed.assignment_scope_kind = "holding".to_owned();
        let minted = command_actor(&sealed).expect("mint sealed");
        assert_eq!(minted.role, "hr_admin");
        assert_eq!(minted.assignment_scope_kind, "holding");
        assert_eq!(minted.assignment_scope_node_id, None);
        assert_eq!(
            minted.authority,
            CommandField::Value(WorkAuthority {
                session_id: "session-9".to_owned(),
                revision: 7,
                assignment_version: 3,
            })
        );
        minted.validate().expect("sealed actor validates");
        minted.receipt_authority().expect("sealed receipt authority");
        let mut unsealed = identity.clone();
        unsealed.role = Value::Null;
        let rejected = command_actor(&unsealed).expect("mint unsealed");
        assert_eq!(rejected.role, "");
        assert_eq!(rejected.validate().unwrap_err().code, "COMMAND_ACTOR_INVALID");
    }

    #[test]
    fn binding_fingerprint_substitutes_under_binding() {
        let mut registry = WsUnitRegistry::new();
        let identity = identity();
        registry.register(identity.clone(), WsConsumer::Learn).expect("register");
        let fallback = json!({"fallback": true});
        assert_eq!(
            registry
                .binding_input(&identity, "prepare-key-1", OP_DIRECTORY_CREATE, &fallback)
                .expect("fallback"),
            fallback
        );
        registry
            .set_binding(
                &identity,
                WsNativeBinding {
                    key: "prepare-key-1".to_owned(),
                    operation: OP_DIRECTORY_CREATE.to_owned(),
                    input: json!({"mode": "create"}),
                    marker: "_learningWorkerStartup".to_owned(),
                    proof: json!({"kind": "learning-worker-startup"}),
                },
            )
            .expect("binding");
        assert_eq!(
            registry
                .binding_input(&identity, "prepare-key-1", OP_DIRECTORY_CREATE, &fallback)
                .expect("bound"),
            json!({"mode": "create"})
        );
        let marked = registry
            .mark_result(
                &identity,
                "prepare-key-1",
                OP_DIRECTORY_CREATE,
                json!({"id": "person-1", "version": 1}),
            )
            .expect("mark");
        assert_eq!(marked["id"], "person-1");
        assert_eq!(marked["_learningWorkerStartup"]["kind"], "learning-worker-startup");
    }

    #[test]
    fn numbered_renumbers_in_order() {
        assert_eq!(numbered("a=? AND b=?"), "a=$1 AND b=$2");
        assert_eq!(numbered("no binds"), "no binds");
    }

    #[test]
    fn lifecycle_effect_sql_scoped_to_company() {
        for sql in [
            SQL_CANCEL_CASE,
            SQL_CANCEL_CUTOFFS,
            SQL_CANCEL_TASKS,
            SQL_CANCEL_REVOKE,
            SQL_CANCEL_FAIL_REVIEW,
        ] {
            assert!(sql.contains("company_id="), "unscoped cancel effect: {sql}");
        }
        assert!(SQL_CASE_NOT_FOREIGN.contains("company_id<>"));
        assert!(SQL_CASE_NOT_FOREIGN.starts_with("NOT EXISTS"));
    }
}
