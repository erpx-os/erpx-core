//! PostgreSQL executors for the Technology overview and provisioning
//! family (`GET technology`, `provisioning/{preview,apply,retry}`).
//!
//! Mirrors the retained TypeScript owner units exactly:
//! `technologyData`, `previewProvisioning`, `applyProvisioning` and
//! `retryProvisioning` in `application/technology.ts` over the store
//! in `adapters/technology.ts`. Identity-owned facts run through the
//! pinned identity control-read plans; People-Payroll-owned facts and
//! writes run through the People-Payroll owner's byte-pinned native
//! read/command/lock registry statements (the same statements the TS
//! shims plan today), executed here on the caller's open transaction.
//! The caller supplies the transaction and an already-authorized
//! [`UserManagementActor`] (Work scope, Company scope and permission
//! are composition's, as in the retained route + `scope()` helper);
//! this adapter never commits and never mints authority. Fresh MFA
//! for apply/retry is a caller fact (`fresh`), mirroring the retained
//! `requireFreshMfa` port. The provisioning drain worker and the
//! review-decision grant insertion are separate owner units and are
//! not part of this HTTP family.
use crate::adapters::control_read_plan::{
    PC_ACTIVE_IAM_ROLE_REVISION, PC_TECHNOLOGY_ADVISORY_LOCK, PC_TECHNOLOGY_CONNECTION_INVENTORY,
    PC_TECHNOLOGY_DIRECTORY_CHILDREN, PC_TECHNOLOGY_DIRECTORY_MEMBERS,
    PC_TECHNOLOGY_MEMBERSHIP_SOURCES, PC_TECHNOLOGY_OPERATOR_AUTHORITY,
    PC_TECHNOLOGY_PARENT_EXPIRY, PC_UM_GROUP_TECHNOLOGY, plan,
};
use crate::adapters::directory_operation_postgres::prepare_preview_evidence;
use crate::adapters::iam_grants::{IamGrantInput, parse_iam_grant_input};
use crate::domain::directory_operation_input::parse_change;
use crate::domain::technology_overview::assemble_overview;
use crate::domain::technology_provisioning::{
    ApplyInput, ProvisioningInput, RetryInput, SourceKind,
};
use crate::domain::user_management::UserManagementActor;
use erpx_people_payroll_server::public::native_command_sql::statement as pp_statement;
use erpx_people_payroll_server::public::native_lock_sql::{
    PP_LOCK_TECH_OPERATION, PP_LOCK_TECH_PLACEMENT, PP_LOCK_TECH_RETRY_OPERATION,
    lock_statement,
};
use erpx_people_payroll_server::public::native_read_sql::{
    RD_TECH_ACCESS_CUTOFF, RD_TECH_ACTIVE_APPLICATIONS, RD_TECH_APPLICATIONS, RD_TECH_DUE_OPERATIONS,
    RD_TECH_EFFECTIVE_CUTOFF, RD_TECH_ENGAGEMENT, RD_TECH_OPERATIONS, RD_TECH_PACKAGE_REVISION,
    RD_TECH_PERSON_IN_PROGRESS, RD_TECH_POSITION_PACKAGE, RD_TECH_RESTORATION_PLACEMENT,
    RD_TECH_RESTORED_PLACEMENT, RD_TECH_VERIFIED_USERS, read_statement,
};
use erpx_workflow_server::public::workflow_wave3::{
    WF_NATIVE_TECH_PROVISION_OUTBOX, plan as plan_workflow_outbox,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Column, PgConnection, Row};
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write;
use std::future::Future;
use std::pin::Pin;

pub type Error = PgTransactionError<BusinessError>;

fn fail(message: &'static str) -> Error {
    PgTransactionError::Business(BusinessError::new(
        FailureKind::Conflict,
        "PROVISIONING_CHANGED",
        message,
    ))
}

fn fail_code(code: &'static str, message: &'static str) -> Error {
    PgTransactionError::Business(BusinessError::new(FailureKind::Conflict, code, message))
}

fn forbidden(code: &'static str, message: &'static str) -> Error {
    PgTransactionError::Business(BusinessError::new(FailureKind::Forbidden, code, message))
}

fn fresh_required() -> Error {
    forbidden(
        "FRESH_MFA_REQUIRED",
        "Verify an authenticator code in My access before this sensitive change.",
    )
}

fn company_scope_required() -> Error {
    forbidden("COMPANY_SCOPE_REQUIRED", "Use a Company workspace.")
}

fn unavailable() -> Error {
    PgTransactionError::Business(BusinessError::new(
        FailureKind::Unavailable,
        "IDENTITY_ACCESS_UNAVAILABLE",
        "The Identity Access workspace is unavailable.",
    ))
}

fn definition_invalid() -> Error {
    PgTransactionError::Business(BusinessError::invalid(
        "PACKAGE_DEFINITION_INVALID",
        "The published package definition is invalid.",
    ))
}

fn js<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn ji(value: &Value, key: &str) -> i64 {
    value.get(key).and_then(Value::as_i64).unwrap_or(0)
}

fn jarr<'a>(value: &'a Value, key: &str) -> Vec<&'a Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| items.iter().collect())
        .unwrap_or_default()
}

fn jstrs(value: &Value, key: &str) -> Vec<String> {
    jarr(value, key)
        .into_iter()
        .filter_map(|item| item.as_str().map(str::to_owned))
        .collect()
}

/// One `PgRow` as a JSON object image, mirroring the retained TS
/// store rows. JSONB columns decode as values; scalar columns decode
/// by column type; timestamp columns without a typed decode fall
/// back to null (the retained reply surfaces them as ISO strings —
/// divergence noted in the lane report).
pub(crate) fn row_value(row: &sqlx::postgres::PgRow) -> Value {
    let mut object = Map::new();
    for column in row.columns() {
        let name = column.name();
        let cell = if let Ok(value) = row.try_get::<Value, _>(name) {
            value
        } else if let Ok(value) = row.try_get::<i64, _>(name) {
            json!(value)
        } else if let Ok(value) = row.try_get::<bool, _>(name) {
            json!(value)
        } else if let Ok(value) = row.try_get::<f64, _>(name) {
            json!(value)
        } else if let Ok(value) = row.try_get::<String, _>(name) {
            json!(value)
        } else {
            Value::Null
        };
        object.insert(name.to_owned(), cell);
    }
    Value::Object(object)
}

/// `?` -> `$n` rendering of a People-Payroll registry statement, the
/// same renumbering the composition bindings apply before sqlx.
fn renumbered(plan_sql: &str) -> String {
    let mut out = String::with_capacity(plan_sql.len() + 8);
    let mut index = 0usize;
    for ch in plan_sql.chars() {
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

fn pp_sql(kind: &str) -> Result<String, Error> {
    read_statement(kind)
        .map(|statement| renumbered(statement.sql))
        .ok_or_else(unavailable)
}

/// People-Payroll write statement text for `kind`. The command
/// registry already binds positionally (`$n`), so the text is used
/// as-is (byte-identical to the retained TS store literals).
fn pp_write_sql(kind: &str) -> Result<&'static str, Error> {
    pp_statement(kind)
        .map(|statement| statement.sql)
        .ok_or_else(unavailable)
}

/// People-Payroll lock statement text for `kind`, renumbered
/// `?` -> `$n` like the read registry.
fn pp_lock_sql(kind: &str) -> Result<String, Error> {
    lock_statement(kind)
        .map(|statement| renumbered(statement.sql))
        .ok_or_else(unavailable)
}

fn sha256_hex(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    let mut out = String::with_capacity(64);
    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

// --- Overview (`technologyData`) -------------------------------------

/// Default workspace read: applied packages plus provisioning
/// operations for the actor's Company, mirroring `technologyData`
/// (Company scope + `iam.read` are the caller's; the platform-scope
/// refusal is the retained `scope(actor, "iam.read")` consequence).
pub async fn technology_overview(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
    now: i64,
) -> Result<Value, Error> {
    if actor.platform {
        return Err(company_scope_required());
    }
    let applications_sql = pp_sql(RD_TECH_APPLICATIONS)?;
    let application_rows = sqlx::query(sqlx::AssertSqlSafe(applications_sql.as_str()))
        .bind(now)
        .bind(&actor.company_id)
        .fetch_all(&mut *connection)
        .await?;
    let operations_sql = pp_sql(RD_TECH_OPERATIONS)?;
    let operation_rows = sqlx::query(sqlx::AssertSqlSafe(operations_sql.as_str()))
        .bind(&actor.company_id)
        .fetch_all(&mut *connection)
        .await?;
    assemble_overview(
        application_rows.iter().map(row_value).collect(),
        operation_rows.iter().map(row_value).collect(),
    )
    .map_err(PgTransactionError::Business)
}

// --- Identity-owned provisioning facts ------------------------------

async fn parent_expiry(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
) -> Result<Option<i64>, Error> {
    plan(PC_TECHNOLOGY_PARENT_EXPIRY, &[json!(actor.assignment_id)])?;
    let row = sqlx::query("SELECT valid_until FROM assignments WHERE id=$1")
        .bind(&actor.assignment_id)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(row
        .map(|row| row.try_get::<i64, _>("valid_until"))
        .transpose()?)
}

async fn membership_sources(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
) -> Result<Vec<Value>, Error> {
    plan(PC_TECHNOLOGY_MEMBERSHIP_SOURCES, &[json!(actor.company_id)])?;
    let rows = sqlx::query(
        "SELECT s.* FROM people_directory_membership_sources s JOIN iam_connections c ON c.id=s.connection_id WHERE c.company_id=$1 ORDER BY s.connection_id,s.group_id,s.member_id,s.source_id",
    )
    .bind(&actor.company_id)
    .fetch_all(&mut *connection)
    .await?;
    Ok(rows.iter().map(row_value).collect())
}

async fn group_available(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
    group_id: &str,
    person_id: &str,
) -> Result<bool, Error> {
    plan(
        PC_UM_GROUP_TECHNOLOGY,
        &[json!(actor.company_id), json!(group_id), json!(person_id)],
    )?;
    let row = sqlx::query(
        "SELECT 1 FROM um_groups WHERE company_id=$1 AND id=$2 AND NOT (definition->>'archived')::boolean AND um_person_in_unit($1,$3,definition->>'scopeNodeId')",
    )
    .bind(&actor.company_id)
    .bind(group_id)
    .bind(person_id)
    .fetch_optional(&mut *connection)
    .await?;
    Ok(row.is_some())
}

async fn role_revision_current(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
    grant: &Value,
) -> Result<bool, Error> {
    let expected = grant
        .get("expectedRoleRevision")
        .cloned()
        .unwrap_or(Value::Null);
    plan(
        PC_ACTIVE_IAM_ROLE_REVISION,
        &[
            json!(js(grant, "roleId")),
            json!(actor.company_id),
            expected.clone(),
        ],
    )?;
    let row = sqlx::query(
        "SELECT 1 FROM iam_roles WHERE id=$1 AND company_id IN ('*',$2) AND status='active' AND published_revision=$3",
    )
    .bind(js(grant, "roleId"))
    .bind(&actor.company_id)
    .bind(expected.as_i64())
    .fetch_optional(&mut *connection)
    .await?;
    Ok(row.is_some())
}

async fn connection_inventory(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
    connection_id: &str,
) -> Result<Option<Value>, Error> {
    plan(
        PC_TECHNOLOGY_CONNECTION_INVENTORY,
        &[json!(connection_id), json!(actor.company_id)],
    )?;
    let row = sqlx::query(
        "SELECT c.version,s.inventory,s.write_enabled,s.tested_version,c.status FROM iam_connections c JOIN people_directory_state s ON s.connection_id=c.id WHERE c.id=$1 AND c.company_id=$2",
    )
    .bind(connection_id)
    .bind(&actor.company_id)
    .fetch_optional(&mut *connection)
    .await?;
    Ok(row.as_ref().map(row_value))
}

async fn directory_members(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
    connection_id: &str,
    person_id: &str,
) -> Result<Vec<String>, Error> {
    plan(
        PC_TECHNOLOGY_DIRECTORY_MEMBERS,
        &[
            json!(connection_id),
            json!(actor.company_id),
            json!(person_id),
        ],
    )?;
    let rows = sqlx::query(
        "SELECT DISTINCT i.external_id FROM iam_identities i JOIN iam_members m ON m.identity_id=i.id AND m.user_id=i.user_id AND m.company_id=i.company_id WHERE i.connection_id=$1 AND m.company_id=$2 AND m.person_id=$3 AND m.status='active' ORDER BY i.external_id",
    )
    .bind(connection_id)
    .bind(&actor.company_id)
    .bind(person_id)
    .fetch_all(&mut *connection)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        out.push(row.try_get::<String, _>("external_id")?);
    }
    Ok(out)
}

// --- People-Payroll-owned provisioning facts ------------------------
// Read statements are the People-Payroll owner's byte-pinned registry
// kinds the retained TS shims plan (`pp-read-tail-r66/r67/r70`); the
// SQL text stays in that owner, only the kind is named here.

async fn active_applications(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
) -> Result<Vec<Value>, Error> {
    let sql = pp_sql(RD_TECH_ACTIVE_APPLICATIONS)?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&actor.company_id)
        .fetch_all(&mut *connection)
        .await?;
    Ok(rows.iter().map(row_value).collect())
}

async fn engagement(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
    engagement_id: &str,
) -> Result<Option<Value>, Error> {
    let sql = pp_sql(RD_TECH_ENGAGEMENT)?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(engagement_id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(row.as_ref().map(row_value))
}

async fn access_cutoff(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
    person_id: &str,
    now: i64,
) -> Result<bool, Error> {
    let sql = pp_sql(RD_TECH_ACCESS_CUTOFF)?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&actor.company_id)
        .bind(person_id)
        .bind(now)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(row.is_some())
}

async fn restoration_placement(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
    engagement_id: &str,
    person_id: &str,
) -> Result<bool, Error> {
    let sql = pp_sql(RD_TECH_RESTORATION_PLACEMENT)?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&actor.company_id)
        .bind(engagement_id)
        .bind(&actor.company_id)
        .bind(person_id)
        .fetch_all(&mut *connection)
        .await?;
    Ok(!rows.is_empty())
}

async fn position_package(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
    position_id: Option<&str>,
) -> Result<Option<(String, i64)>, Error> {
    let sql = pp_sql(RD_TECH_POSITION_PACKAGE)?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&actor.company_id)
        .bind(position_id)
        .fetch_optional(&mut *connection)
        .await?;
    match row {
        Some(row) => Ok(Some((
            row.try_get::<String, _>("package_id")?,
            row.try_get::<i64, _>("revision")?,
        ))),
        None => Ok(None),
    }
}

async fn package_revision_definition(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
    package_id: &str,
    revision: i64,
) -> Result<Option<Value>, Error> {
    let sql = pp_sql(RD_TECH_PACKAGE_REVISION)?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&actor.company_id)
        .bind(package_id)
        .bind(revision)
        .fetch_optional(&mut *connection)
        .await?;
    match row {
        Some(row) => Ok(Some(row.try_get::<Value, _>("definition")?)),
        None => Ok(None),
    }
}

async fn verified_users(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
    person_id: &str,
    account: &str,
    connection_id: &str,
) -> Result<Vec<String>, Error> {
    let sql = pp_sql(RD_TECH_VERIFIED_USERS)?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&actor.company_id)
        .bind(person_id)
        .bind(&actor.company_id)
        .bind(person_id)
        .bind(&actor.company_id)
        .bind(account)
        .bind(connection_id)
        .fetch_all(&mut *connection)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        out.push(
            row.try_get::<Option<String>, _>("user_id")?
                .unwrap_or_default(),
        );
    }
    Ok(out.into_iter().filter(|id| !id.is_empty()).collect())
}

async fn person_in_progress(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
    person_id: &str,
) -> Result<bool, Error> {
    let sql = pp_sql(RD_TECH_PERSON_IN_PROGRESS)?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&actor.company_id)
        .bind(person_id)
        .fetch_all(&mut *connection)
        .await?;
    Ok(!rows.is_empty())
}

// --- Package definition (`packageDefinition.parse`) -----------------
// Mirrors the retained zod schema in the People-Payroll UI library:
// defaults for nullable/defaulted fields, per-item bounds and the
// super-refinements. Grant items keep their published image; the
// strict retained grant parse runs per user where the retained
// service parses it (`parseGrant` overlay below).

fn def_id(value: &Value) -> Result<String, Error> {
    let text = value.as_str().ok_or_else(definition_invalid)?;
    if text.is_empty() || text.chars().count() > 180 {
        return Err(definition_invalid());
    }
    Ok(text.to_owned())
}

fn def_ids(value: Option<&Value>, max: usize) -> Result<Vec<String>, Error> {
    match value {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(value) => {
            let items = value.as_array().ok_or_else(definition_invalid)?;
            if items.len() > max {
                return Err(definition_invalid());
            }
            items.iter().map(def_id).collect()
        }
    }
}

fn parse_package_definition(raw: &Value) -> Result<Value, Error> {
    let object = raw.as_object().ok_or_else(definition_invalid)?;
    let name_raw = object
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(definition_invalid)?;
    let name = name_raw.trim();
    if name.chars().count() < 2 || name.chars().count() > 160 {
        return Err(definition_invalid());
    }
    let account = object
        .get("account")
        .and_then(Value::as_str)
        .ok_or_else(definition_invalid)?;
    if !matches!(account, "local" | "univention" | "active_directory") {
        return Err(definition_invalid());
    }
    let connection_id: Option<String> = match object.get("connectionId") {
        None | Some(Value::Null) => None,
        Some(value) => Some(def_id(value)?),
    };
    let grants = object
        .get("grants")
        .and_then(Value::as_array)
        .ok_or_else(definition_invalid)?;
    if grants.len() > 20 {
        return Err(definition_invalid());
    }
    for grant in grants {
        let item = grant.as_object().ok_or_else(definition_invalid)?;
        def_id(item.get("roleId").ok_or_else(definition_invalid)?)?;
    }
    let group_ids = def_ids(object.get("groupIds"), 50)?;
    let directory_group_ids = def_ids(object.get("directoryGroupIds"), 50)?;
    let policies_raw = match object.get("windowsPolicies") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => items.clone(),
        Some(_) => return Err(definition_invalid()),
    };
    if policies_raw.len() > 30 {
        return Err(definition_invalid());
    }
    let mut windows_policies = Vec::with_capacity(policies_raw.len());
    for policy in &policies_raw {
        let item = policy.as_object().ok_or_else(definition_invalid)?;
        def_id(item.get("id").ok_or_else(definition_invalid)?)?;
        let pname = item
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(definition_invalid)?;
        if pname.is_empty() || pname.chars().count() > 160 {
            return Err(definition_invalid());
        }
        if !matches!(
            item.get("processor").and_then(Value::as_str),
            Some("admx" | "preferences")
        ) {
            return Err(definition_invalid());
        }
        def_id(item.get("targetOu").ok_or_else(definition_invalid)?)?;
        for key in ["securityGroup", "computerTarget"] {
            match item.get(key) {
                None | Some(Value::Null) => {}
                Some(value) => {
                    def_id(value)?;
                }
            }
        }
        let scope = item
            .get("scope")
            .and_then(Value::as_str)
            .ok_or_else(definition_invalid)?;
        if !matches!(scope, "user" | "computer") {
            return Err(definition_invalid());
        }
        let computer_target = item.get("computerTarget").and_then(Value::as_str);
        if scope == "computer" && computer_target.is_none_or(str::is_empty) {
            return Err(definition_invalid());
        }
        let mut normalized = item.clone();
        normalized
            .entry("securityGroup".to_owned())
            .or_insert(Value::Null);
        normalized
            .entry("computerTarget".to_owned())
            .or_insert(Value::Null);
        windows_policies.push(Value::Object(normalized));
    }
    let tasks_raw = object
        .get("tasks")
        .and_then(Value::as_array)
        .ok_or_else(definition_invalid)?;
    if tasks_raw.len() > 50 {
        return Err(definition_invalid());
    }
    let mut tasks = Vec::with_capacity(tasks_raw.len());
    for task in tasks_raw {
        let item = task.as_object().ok_or_else(definition_invalid)?;
        if !matches!(
            item.get("kind").and_then(Value::as_str),
            Some("equipment" | "drive" | "printer" | "directory" | "handover")
        ) {
            return Err(definition_invalid());
        }
        let label = item
            .get("label")
            .and_then(Value::as_str)
            .ok_or_else(definition_invalid)?
            .trim()
            .to_owned();
        if label.chars().count() < 2 || label.chars().count() > 300 {
            return Err(definition_invalid());
        }
        let mut normalized = item.clone();
        normalized.insert("label".to_owned(), Value::String(label));
        tasks.push(Value::Object(normalized));
    }
    if account != "local" && connection_id.is_none() {
        return Err(definition_invalid());
    }
    if (!directory_group_ids.is_empty() || !windows_policies.is_empty()) && connection_id.is_none()
    {
        return Err(definition_invalid());
    }
    let distinct = |ids: &[String]| ids.iter().collect::<HashSet<_>>().len() == ids.len();
    if !distinct(&group_ids) || !distinct(&directory_group_ids) {
        return Err(definition_invalid());
    }
    Ok(json!({
        "name": name,
        "account": account,
        "connectionId": connection_id,
        "grants": grants,
        "groupIds": group_ids,
        "directoryGroupIds": directory_group_ids,
        "windowsPolicies": windows_policies,
        "tasks": tasks,
    }))
}

/// Retained `parseGrant` output image (zod defaults applied, absent
/// optionals omitted as `JSON.stringify` omits `undefined`).
fn grant_image(grant: &IamGrantInput) -> Value {
    let mut object = Map::new();
    object.insert("userId".to_owned(), json!(grant.user_id));
    object.insert("roleId".to_owned(), json!(grant.role_id));
    if let Some(revision) = grant.expected_role_revision {
        object.insert("expectedRoleRevision".to_owned(), json!(revision));
    }
    object.insert("scopeKind".to_owned(), json!(grant.scope_kind));
    if let Some(node) = &grant.scope_node_id {
        object.insert("scopeNodeId".to_owned(), json!(node));
    }
    object.insert("validUntil".to_owned(), json!(grant.valid_until));
    object.insert("reason".to_owned(), json!(grant.reason));
    Value::Object(object)
}

fn parse_grant_overlay(
    grant: &Value,
    user_id: &str,
    valid_until: i64,
    reason: &str,
) -> Result<IamGrantInput, Error> {
    let mut image = grant.as_object().cloned().ok_or_else(definition_invalid)?;
    image.insert("userId".to_owned(), json!(user_id));
    image.insert("validUntil".to_owned(), json!(valid_until));
    image.insert("reason".to_owned(), json!(reason));
    parse_iam_grant_input(&Value::Object(image))
}

// --- Preview builder (`buildPreview`) -------------------------------

struct BuiltPreview {
    result: Value,
    evidence: Value,
    plans: Vec<Value>,
}

fn change_image(
    connection_id: &str,
    expected_version: i64,
    object_id: &str,
    member_ids: &[String],
    action: &str,
    reason: &str,
) -> Value {
    json!({
        "connectionId": connection_id,
        "expectedVersion": expected_version,
        "action": {
            "kind": "group.members",
            "objectId": object_id,
            "memberIds": member_ids,
            "action": action,
        },
        "additionalActions": [],
        "reason": reason,
        "affectedCompanyIds": [],
    })
}

/// Merge same connection/object/action member additions and removals
/// into one change each, preserving first-seen order (retained
/// grouping semantics).
fn group_changes(changes: Vec<Value>) -> Vec<Value> {
    let mut grouped: Vec<Value> = Vec::new();
    for change in changes {
        let action = change.get("action").cloned().unwrap_or(Value::Null);
        if action.get("kind").and_then(Value::as_str) != Some("group.members") {
            continue;
        }
        let key = format!(
            "{}:{}:{}",
            js(&change, "connectionId"),
            js(&action, "objectId"),
            js(&action, "action")
        );
        let existing = grouped.iter_mut().find(|candidate| {
            let candidate_action = candidate.get("action").cloned().unwrap_or(Value::Null);
            format!(
                "{}:{}:{}",
                js(candidate, "connectionId"),
                js(&candidate_action, "objectId"),
                js(&candidate_action, "action")
            ) == key
        });
        match existing {
            Some(existing) => {
                let mut members = jstrs(&existing["action"], "memberIds");
                for member in jstrs(&action, "memberIds") {
                    if !members.contains(&member) {
                        members.push(member);
                    }
                }
                existing["action"]["memberIds"] = json!(members);
            }
            None => grouped.push(change),
        }
    }
    grouped
}

async fn build_preview(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
    input: &ProvisioningInput,
    now: i64,
) -> Result<BuiltPreview, Error> {
    let parent_valid_until = parent_expiry(connection, actor).await?;
    if parent_valid_until.is_none()
        || (!input.revoke_only
            && (input.valid_until <= now
                || parent_valid_until.is_some_and(|until| input.valid_until > until)))
    {
        return Err(fail("Choose an expiry within your delegated authority."));
    }
    let before_apps = active_applications(connection, actor).await?;
    let sources = membership_sources(connection, actor).await?;
    let mut plans: Vec<Value> = Vec::new();
    let mut changes: Vec<Value> = Vec::new();
    let mut inventories: BTreeMap<String, Value> = BTreeMap::new();
    for engagement_id in &input.engagement_ids {
        let engagement = engagement(connection, actor, engagement_id).await?;
        let engagement = match engagement {
            Some(row)
                if input.revoke_only
                    || (js(&row, "status") == "active"
                        && js(&row, "person_status") == "active") =>
            {
                row
            }
            _ => {
                return Err(fail_code(
                    "PLACEMENT_REQUIRED",
                    "Complete HR placement before applying employee resources.",
                ));
            }
        };
        let person_id = js(&engagement, "person_id").to_owned();
        if access_cutoff(connection, actor, &person_id, now).await? && !input.revoke_only {
            let restored = input.restore_access
                && restoration_placement(connection, actor, engagement_id, &person_id).await?;
            if !restored {
                return Err(fail_code(
                    "ACCESS_CUTOFF_ACTIVE",
                    "Confirm restoration after HR completes a new placement. Old grants will be revoked permanently.",
                ));
            }
        }
        let binding: Option<(String, Option<i64>)> = match &input.package_id {
            Some(package_id) => Some((package_id.clone(), input.revision)),
            None => position_package(
                connection,
                actor,
                engagement.get("position_id").and_then(Value::as_str),
            )
            .await?
            .map(|(package_id, revision)| (package_id, Some(revision))),
        };
        let (package_id, revision) = match binding {
            Some((package_id, Some(revision))) if revision > 0 => (package_id, revision),
            _ => {
                return Err(fail_code(
                    "PACKAGE_REQUIRED",
                    "Publish and bind an access package, or select a published package.",
                ));
            }
        };
        let raw_definition = package_revision_definition(connection, actor, &package_id, revision)
            .await?
            .ok_or_else(|| fail("Choose a published package revision."))?;
        let recipe = parse_package_definition(&raw_definition)?;
        let grants: Vec<Value> = jarr(&recipe, "grants")
            .into_iter().filter(|&grant| {
                !input
                    .exclude
                    .iter()
                    .any(|entry| entry == &format!("role:{}", js(grant, "roleId")))
            }).cloned()
            .collect();
        let group_ids: Vec<String> = jstrs(&recipe, "groupIds")
            .into_iter()
            .filter(|id| {
                !input
                    .exclude
                    .iter()
                    .any(|entry| entry == &format!("group:{id}"))
            })
            .collect();
        let directory_group_ids: Vec<String> = jstrs(&recipe, "directoryGroupIds")
            .into_iter()
            .filter(|id| {
                !input
                    .exclude
                    .iter()
                    .any(|entry| entry == &format!("directory:{id}"))
            })
            .collect();
        let windows_policies: Vec<Value> = jarr(&recipe, "windowsPolicies")
            .into_iter().filter(|&policy| {
                !input
                    .exclude
                    .iter()
                    .any(|entry| entry == &format!("gpo:{}", js(policy, "id")))
            }).cloned()
            .collect();
        let mut definition = recipe.clone();
        definition["grants"] = json!(grants);
        definition["groupIds"] = json!(group_ids);
        definition["directoryGroupIds"] = json!(directory_group_ids);
        definition["windowsPolicies"] = json!(windows_policies);
        if input.revoke_only {
            definition["grants"] = json!([]);
            definition["groupIds"] = json!([]);
            definition["directoryGroupIds"] = json!([]);
            definition["windowsPolicies"] = json!([]);
            definition["tasks"] = json!([]);
        }
        for group_id in jstrs(&definition, "groupIds") {
            if !group_available(connection, actor, &group_id, &person_id).await? {
                return Err(fail(
                    "An ERPX group is unavailable or outside this employee's scope.",
                ));
            }
        }
        let definition_connection = definition
            .get("connectionId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let users = verified_users(
            connection,
            actor,
            &person_id,
            js(&definition, "account"),
            &definition_connection,
        )
        .await?;
        let definition_grants = jarr(&definition, "grants")
            .into_iter()
            .cloned()
            .collect::<Vec<_>>();
        if !definition_grants.is_empty() && users.is_empty() {
            return Err(fail_code(
                "ACCOUNT_REQUIRED",
                "Verify and link the account before requesting ERPX roles.",
            ));
        }
        for user_id in &users {
            for grant in &definition_grants {
                let grant_valid_until = ji(grant, "validUntil");
                let requested = parse_grant_overlay(
                    grant,
                    user_id,
                    grant_valid_until.min(input.valid_until),
                    &input.reason,
                )?;
                if requested.valid_until <= now {
                    return Err(fail(
                        "The package contains an expired role grant. Publish an updated revision.",
                    ));
                }
                if !role_revision_current(connection, actor, grant).await? {
                    return Err(fail(
                        "The requested role revision changed. Update the package first.",
                    ));
                }
            }
        }
        let old: Vec<Value> = if input.revoke_only {
            before_apps
                .iter()
                .filter(|app| {
                    js(app, "person_id") == person_id
                        && input
                            .revoke_application_ids
                            .iter()
                            .any(|id| id == js(app, "id"))
                })
                .cloned()
                .collect()
        } else if input.source_kind == SourceKind::Position {
            before_apps
                .iter()
                .filter(|app| {
                    js(app, "person_id") == person_id && js(app, "source_kind") == "position"
                })
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        if input.revoke_only && old.is_empty() {
            return Err(fail("The selected applied source changed."));
        }
        let old_ids: Vec<String> = old.iter().map(|app| js(app, "id").to_owned()).collect();
        let mut retained: Vec<String> = before_apps
            .iter()
            .filter(|app| {
                js(app, "person_id") == person_id && !old_ids.iter().any(|id| id == js(app, "id"))
            })
            .map(|app| {
                format!(
                    "{} · {}",
                    js(app.get("definition").unwrap_or(&Value::Null), "name"),
                    js(app, "source_kind")
                )
            })
            .collect();
        let mut plan_directory_members: Vec<String> = Vec::new();
        let wanted_groups = jstrs(&definition, "directoryGroupIds");
        let mut connection_ids: Vec<String> = Vec::new();
        if !definition_connection.is_empty() {
            connection_ids.push(definition_connection.clone());
        }
        for app in &old {
            let app_connection = js(
                app.get("definition").unwrap_or(&Value::Null),
                "connectionId",
            )
            .to_owned();
            if !app_connection.is_empty() && !connection_ids.contains(&app_connection) {
                connection_ids.push(app_connection);
            }
        }
        for connection_id in &connection_ids {
            let state = match inventories.get(connection_id) {
                Some(state) => state.clone(),
                None => {
                    let row = connection_inventory(connection, actor, connection_id).await?;
                    let row = row.ok_or_else(|| {
                        fail_code(
                            "DIRECTORY_READ_ONLY",
                            "Refresh and enable this connection before provisioning.",
                        )
                    })?;
                    if row.get("inventory").is_none_or(Value::is_null)
                        || js(&row, "status") != "active"
                        || !row
                            .get("write_enabled")
                            .and_then(Value::as_bool)
                            .unwrap_or(false)
                        || ji(&row, "tested_version") != ji(&row, "version")
                    {
                        return Err(fail_code(
                            "DIRECTORY_READ_ONLY",
                            "Refresh and enable this connection before provisioning.",
                        ));
                    }
                    let state = json!({
                        "version": ji(&row, "version"),
                        "inventory": row.get("inventory").cloned().unwrap_or(Value::Null),
                    });
                    inventories.insert(connection_id.clone(), state.clone());
                    state
                }
            };
            let members = directory_members(connection, actor, connection_id, &person_id).await?;
            let wanted: Vec<String> = if *connection_id == definition_connection {
                wanted_groups.clone()
            } else {
                Vec::new()
            };
            if !wanted.is_empty() && members.is_empty() {
                return Err(fail_code(
                    "ACCOUNT_REQUIRED",
                    "Verify and link the directory account first.",
                ));
            }
            if *connection_id == definition_connection {
                plan_directory_members.extend(members.iter().cloned());
            }
            let inventory_objects = jarr(&state["inventory"], "objects");
            for group_id in &wanted {
                let group = inventory_objects
                    .iter()
                    .find(|object| js(object, "id") == *group_id && js(object, "kind") == "group");
                let group = group.ok_or_else(|| fail("Refresh the package's directory groups."))?;
                let group_members = jstrs(group, "memberIds");
                let missing: Vec<String> = members
                    .iter()
                    .filter(|member| !group_members.contains(member))
                    .cloned()
                    .collect();
                if !missing.is_empty() {
                    changes.push(change_image(
                        connection_id,
                        ji(&state, "version"),
                        group_id,
                        &missing,
                        "add",
                        &input.reason,
                    ));
                }
            }
            let mut old_groups: Vec<String> = Vec::new();
            for app in &old {
                let app_definition = app.get("definition").cloned().unwrap_or(Value::Null);
                if js(&app_definition, "connectionId") == *connection_id {
                    for group_id in jstrs(&app_definition, "directoryGroupIds") {
                        if !old_groups.contains(&group_id) {
                            old_groups.push(group_id);
                        }
                    }
                }
            }
            for group_id in &old_groups {
                if wanted.contains(group_id) {
                    continue;
                }
                let owned: Vec<String> = members
                    .iter()
                    .filter(|member| {
                        sources.iter().any(|source| {
                            js(source, "connection_id") == *connection_id
                                && js(source, "group_id") == *group_id
                                && js(source, "member_id") == **member
                                && old_ids.iter().any(|id| id == js(source, "application_id"))
                        })
                    })
                    .cloned()
                    .collect();
                let removable: Vec<String> = owned
                    .iter()
                    .filter(|member| {
                        !sources.iter().any(|source| {
                            js(source, "connection_id") == *connection_id
                                && js(source, "group_id") == *group_id
                                && js(source, "member_id") == **member
                                && !old_ids.iter().any(|id| id == js(source, "application_id"))
                        })
                    })
                    .cloned()
                    .collect();
                if !owned.is_empty() {
                    changes.push(change_image(
                        connection_id,
                        ji(&state, "version"),
                        group_id,
                        &owned,
                        "remove",
                        &input.reason,
                    ));
                }
                if members.iter().any(|member| !removable.contains(member)) {
                    retained.push(format!(
                        "Directory membership from another or untracked source · {group_id}"
                    ));
                }
            }
        }
        plans.push(json!({
            "id": engagement_id,
            "personId": person_id,
            "name": js(&engagement, "legal_name"),
            "positionId": engagement.get("position_id").cloned().unwrap_or(Value::Null),
            "branchId": engagement.get("branch_id").cloned().unwrap_or(Value::Null),
            "departmentId": engagement.get("department_id").cloned().unwrap_or(Value::Null),
            "engagementVersion": ji(&engagement, "version"),
            "packageId": package_id,
            "revision": revision,
            "definition": definition,
            "oldIds": old_ids,
            "users": users,
            "directoryMembers": plan_directory_members,
            "retained": retained,
        }));
    }
    let grouped = group_changes(changes);
    let mut touched: Vec<String> = Vec::new();
    for change in &grouped {
        let object_id = change
            .get("action")
            .and_then(|action| action.get("objectId"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        touched.push(format!("{}:{object_id}", js(change, "connectionId")));
    }
    if touched.iter().collect::<HashSet<_>>().len() != touched.len() {
        return Err(fail_code(
            "DIRECTORY_BATCH_DEPENDENCY",
            "Split additions and removals to the same group into separate previews.",
        ));
    }
    let mut directory: Vec<Value> = Vec::new();
    for change in &grouped {
        let member_count = change
            .get("action")
            .and_then(|action| action.get("memberIds"))
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        if member_count > 100 {
            return Err(fail("Split this request into smaller employee batches."));
        }
        let parsed = parse_change(change).map_err(PgTransactionError::Business)?;
        let (evidence, state_version) =
            prepare_preview_evidence(connection, actor, &parsed, now).await?;
        let foreign = evidence
            .get("companies")
            .and_then(Value::as_array)
            .is_some_and(|companies| {
                companies.iter().any(|company| {
                    let id = company
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| js(company, "id").to_owned());
                    id != actor.company_id
                })
            });
        if foreign {
            return Err(forbidden(
                "DIRECTORY_APPLY_SCOPE",
                "Use the Directory console to review changes shared across Companies.",
            ));
        }
        directory.push(json!({
            "change": change,
            "evidence": evidence,
            "stateVersion": state_version,
        }));
    }
    if input.revoke_only
        && input
            .revoke_application_ids
            .iter()
            .any(|id| !plans.iter().any(|plan| jstrs(plan, "oldIds").contains(id)))
    {
        return Err(fail(
            "Every withdrawn source must belong to the selected employees.",
        ));
    }
    let evidence = json!({
        "plans": plans,
        "directory": directory,
        "inventories": inventories
            .iter()
            .map(|(id, state)| json!([id, state]))
            .collect::<Vec<_>>(),
        "sources": sources,
        "beforeApps": before_apps
            .iter()
            .map(|app| json!([js(app, "id"), app.get("ended_at").cloned().unwrap_or(Value::Null), app.get("valid_until").cloned().unwrap_or(Value::Null)]))
            .collect::<Vec<_>>(),
    });
    let result = assemble_preview_result(input, &evidence, &plans, &before_apps);
    Ok(BuiltPreview {
        result,
        evidence,
        plans,
    })
}

fn assemble_preview_result(
    input: &ProvisioningInput,
    evidence: &Value,
    plans: &[Value],
    before_apps: &[Value],
) -> Value {
    let token_image = json!({"input": input.to_json(), "evidence": evidence});
    let token = sha256_hex(&token_image.to_string());
    let employees: Vec<Value> = plans
        .iter()
        .map(|plan| {
            let definition = plan.get("definition").cloned().unwrap_or(Value::Null);
            let mut added: Vec<String> = Vec::new();
            for grant in jarr(&definition, "grants") {
                added.push(format!(
                    "ERPX role (independent review): {}",
                    js(grant, "roleId")
                ));
            }
            for id in jstrs(&definition, "groupIds") {
                added.push(format!("ERPX group: {id}"));
            }
            for id in jstrs(&definition, "directoryGroupIds") {
                added.push(format!("Directory group: {id}"));
            }
            let removed: Vec<String> = jstrs(plan, "oldIds")
                .iter()
                .filter_map(|id| {
                    before_apps
                        .iter()
                        .find(|app| js(app, "id") == *id)
                        .map(|app| {
                            format!(
                                "{} · applied revision {}",
                                js(app.get("definition").unwrap_or(&Value::Null), "name"),
                                ji(app, "package_revision")
                            )
                        })
                })
                .collect();
            json!({
                "id": js(plan, "id"),
                "name": js(plan, "name"),
                "packageName": js(&definition, "name"),
                "revision": ji(plan, "revision"),
                "added": added,
                "removed": removed,
                "retained": plan.get("retained").cloned().unwrap_or(json!([])),
                "reviews": jstrs(plan, "users").len() * jarr(&definition, "grants").len(),
            })
        })
        .collect();
    let mut warnings: Vec<String> = Vec::new();
    if input.restore_access {
        warnings.push(
            "Restore access after HR placement. All old grants remain revoked; requested ERPX roles need new independent review."
                .to_owned(),
        );
    }
    warnings.push(
        "Only the selected employees receive this revision. ERPX roles require an independent reviewer."
            .to_owned(),
    );
    if plans.iter().any(|plan| {
        plan.get("definition")
            .is_some_and(|definition| !jarr(definition, "windowsPolicies").is_empty())
    }) {
        warnings.push(
            "GPO targets are shared. Publish or link GPOs separately in Directory & GPO after reviewing all affected people and computers."
                .to_owned(),
        );
    }
    json!({
        "token": token,
        "employees": employees,
        "warnings": warnings,
    })
}

// --- People-Payroll-owned writes ------------------------------------
// Statement texts come from the People-Payroll native command/lock
// registries (`tech_provision_stmt_*`, `pp_lock_tech_retry_operation`)
// — the same kinds the retained TS store plans, byte-identical —
// resolved through the PP public surface on this caller's unit.

/// `previewProvisioning`: build the reviewed preview inside the
/// caller's read unit. Permission (`iam.directory.apply`) is the
/// caller's; the platform-scope refusal mirrors retained `scope()`.
pub async fn preview_provisioning(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
    input: &ProvisioningInput,
    now: i64,
) -> Result<Value, Error> {
    if actor.platform {
        return Err(company_scope_required());
    }
    let built = build_preview(connection, actor, input, now).await?;
    Ok(built.result)
}

/// `applyProvisioning`: re-build the preview inside the caller's
/// command unit, require the reviewed token, then queue the
/// operation, applied packages, independent grant reviews, directory
/// operations and steps. `new_id` mints the operation/review ids in
/// retained call order; `fresh` is the caller's fresh-MFA fact.
#[allow(clippy::too_many_arguments)]
pub async fn apply_provisioning(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
    actor_person_id: Option<&str>,
    input: &ApplyInput,
    fresh: bool,
    new_id: &(dyn Fn() -> String + Send + Sync),
    now: i64,
) -> Result<Value, Error> {
    if actor.platform {
        return Err(company_scope_required());
    }
    if !fresh {
        return Err(fresh_required());
    }
    let built = build_preview(connection, actor, &input.input, now).await?;
    let reviewed_token = js(&built.result, "token").to_owned();
    if reviewed_token != input.preview_token {
        return Err(fail_code(
            "PREVIEW_CHANGED",
            "Review the current employee and resource changes first.",
        ));
    }
    for plan in &built.plans {
        if person_in_progress(connection, actor, js(plan, "personId")).await? {
            return Err(fail("This employee already has provisioning in progress."));
        }
    }
    let operation_id = new_id();
    sqlx::query(pp_write_sql("tech_provision_stmt_1")?)
        .bind(&operation_id)
        .bind(&actor.company_id)
        .bind(input.input.to_json().to_string())
        .bind(built.evidence.to_string())
        .bind(&actor.user_id)
        .bind(&actor.assignment_id)
        .bind(&actor.session_id)
        .bind(now)
        .execute(&mut *connection)
        .await?;
    let mut reviews: Vec<String> = Vec::new();
    let mut steps: Vec<Value> = Vec::new();
    let apply_package_sql = pp_write_sql("tech_provision_stmt_2")?;
    let create_grant_sql = pp_write_sql("tech_provision_stmt_3")?;
    for plan in &built.plans {
        let application_id = format!("{operation_id}:{}", js(plan, "id"));
        let definition = plan.get("definition").cloned().unwrap_or(Value::Null);
        let scope = json!({
            "exclude": input.input.exclude,
            "branchId": plan.get("branchId").cloned().unwrap_or(Value::Null),
            "departmentId": plan.get("departmentId").cloned().unwrap_or(Value::Null),
        });
        sqlx::query(apply_package_sql)
            .bind(&application_id)
            .bind(&actor.company_id)
            .bind(js(plan, "personId"))
            .bind(js(plan, "id"))
            .bind(plan.get("positionId").and_then(Value::as_str))
            .bind(js(plan, "packageId"))
            .bind(ji(plan, "revision"))
            .bind(definition.to_string())
            .bind(match input.input.source_kind {
                SourceKind::Position => "position",
                SourceKind::Supplemental => "supplemental",
            })
            .bind(scope.to_string())
            .bind(&operation_id)
            .bind(&actor.assignment_id)
            .bind(now)
            .bind(input.input.valid_until)
            .execute(&mut *connection)
            .await?;
        for user_id in jstrs(plan, "users") {
            for (index, grant) in jarr(&definition, "grants").into_iter().enumerate() {
                let grant_valid_until = ji(grant, "validUntil");
                let parsed = parse_grant_overlay(
                    grant,
                    &user_id,
                    grant_valid_until.min(input.input.valid_until),
                    &input.input.reason,
                )?;
                let parsed_image = grant_image(&parsed);
                let grant_id = format!("{application_id}:{user_id}:{index}");
                let review_id = new_id();
                let mut payload = parsed_image.as_object().cloned().unwrap_or_default();
                payload.insert("operationId".to_owned(), json!(operation_id));
                payload.insert("grantId".to_owned(), json!(grant_id));
                payload.insert("parentId".to_owned(), json!(actor.assignment_id));
                payload.insert(
                    "authorizingAssignmentId".to_owned(),
                    json!(actor.assignment_id),
                );
                crate::adapters::control_read_plan::plan(
                    crate::adapters::control_read_plan::PC_IAM_REVIEW_INSERT,
                    &[
                        json!(review_id),
                        json!(actor.company_id),
                        json!("people.provision.grant"),
                        json!(Value::Object(payload.clone()).to_string()),
                        json!(actor.user_id),
                        json!(actor_person_id.unwrap_or(actor.user_id.as_str())),
                        json!(now),
                        json!(input.input.reason),
                    ],
                )?;
                sqlx::query(crate::adapters::control_read_plan::SQL_IAM_REVIEW_INSERT)
                    .bind(&review_id)
                    .bind(&actor.company_id)
                    .bind("people.provision.grant")
                    .bind(Value::Object(payload).to_string())
                    .bind(&actor.user_id)
                    .bind(actor_person_id.unwrap_or(actor.user_id.as_str()))
                    .bind(now)
                    .bind(&input.input.reason)
                    .execute(&mut *connection)
                    .await?;
                sqlx::query(create_grant_sql)
                    .bind(&grant_id)
                    .bind(&operation_id)
                    .bind(&application_id)
                    .bind(parsed_image.to_string())
                    .bind(&review_id)
                    .execute(&mut *connection)
                    .await?;
                reviews.push(review_id);
            }
        }
    }
    let directory_entries = jarr(&built.evidence, "directory")
        .into_iter()
        .cloned()
        .collect::<Vec<_>>();
    let directory_sql = crate::adapters::identity_write_generated::generated_sql("w_55040a146062")
        .ok_or_else(unavailable)?;
    for (index, entry) in directory_entries.iter().enumerate() {
        let directory_operation_id = format!("{operation_id}:directory:{index}");
        let change = entry.get("change").cloned().unwrap_or(Value::Null);
        let evidence = entry.get("evidence").cloned().unwrap_or(Value::Null);
        sqlx::query(directory_sql)
            .bind(&directory_operation_id)
            .bind(&actor.company_id)
            .bind(js(&change, "connectionId"))
            .bind(ji(&change, "expectedVersion"))
            .bind(ji(entry, "stateVersion"))
            .bind(change.to_string())
            .bind(evidence.to_string())
            .bind(&actor.user_id)
            .bind(&actor.assignment_id)
            .bind(now)
            .bind(&actor.session_id)
            .bind(&operation_id)
            .execute(&mut *connection)
            .await?;
        let action = change.get("action").cloned().unwrap_or(Value::Null);
        steps.push(json!({
            "id": directory_operation_id,
            "status": "queued",
            "label": format!(
                "{} · {}",
                js(&action, "kind"),
                action.get("objectId").and_then(Value::as_str).unwrap_or_default()
            ),
        }));
    }
    sqlx::query(pp_write_sql("tech_provision_stmt_4")?)
        .bind(&operation_id)
        .bind(json!(steps).to_string())
        .execute(&mut *connection)
        .await?;
    Ok(json!({"id": operation_id, "status": "queued", "reviews": reviews}))
}

/// `retryProvisioning`: resume an interrupted operation the actor
/// created, inside the caller's command unit.
pub async fn retry_provisioning(
    connection: &mut PgConnection,
    actor: &UserManagementActor,
    input: &RetryInput,
    fresh: bool,
    now: i64,
) -> Result<Value, Error> {
    if actor.platform {
        return Err(company_scope_required());
    }
    if !fresh {
        return Err(fresh_required());
    }
    let lock_sql = pp_lock_sql(PP_LOCK_TECH_RETRY_OPERATION)?;
    let row = sqlx::query(sqlx::AssertSqlSafe(lock_sql.as_str()))
        .bind(&input.id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *connection)
        .await?;
    let resumable = row.as_ref().is_some_and(|row| {
        let value = row_value(row);
        js(&value, "created_by") == actor.user_id
            && ji(&value, "version") == input.expected_version
            && matches!(js(&value, "status"), "retry" | "blocked")
            && matches!(
                value.get("last_error").and_then(Value::as_str),
                Some("FRESH_MFA_REQUIRED" | "PROVISIONING_RETRY_REQUIRED")
            )
    });
    if !resumable {
        return Err(fail(
            "Read the current state and preview a new change. Only an interrupted operation can resume.",
        ));
    }
    sqlx::query(pp_write_sql("tech_provision_stmt_15")?)
        .bind(&input.id)
        .bind(&actor.session_id)
        .bind(now)
        .execute(&mut *connection)
        .await?;
    Ok(json!({"id": input.id, "status": "queued"}))
}

pub type ProvisioningFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, Error>> + Send + 'a>>;

pub trait ProvisioningFreshness: Send + Sync {
    fn fresh<'a>(
        &'a self,
        user_id: &'a str,
        session_id: &'a str,
        now: i64,
    ) -> ProvisioningFuture<'a, bool>;
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DrainOutcome {
    Completed,
    Recorded,
    LeaseBusy,
    Skipped,
}

fn blocked_reason(error: &Error) -> &'static str {
    match error {
        PgTransactionError::Business(error) => error.code,
        PgTransactionError::Persistence(_) => "PROVISIONING_RETRY_REQUIRED",
    }
}

fn child_steps(steps: &[Value], children: &[Value]) -> Vec<Value> {
    steps
        .iter()
        .map(|step| {
            let status = children
                .iter()
                .find(|child| js(child, "id") == js(step, "id"))
                .map(|child| js(child, "status").to_owned())
                .unwrap_or_else(|| "blocked".to_owned());
            let mut object = step.as_object().cloned().unwrap_or_default();
            object.insert("status".to_owned(), json!(status));
            Value::Object(object)
        })
        .collect()
}

fn first_child_error(children: &[Value]) -> Option<String> {
    children
        .iter()
        .filter_map(|child| child.get("last_error").and_then(Value::as_str))
        .find(|error| !error.is_empty())
        .map(str::to_owned)
}

fn was_member(evidence: &Value, connection_id: &str, group_id: &str, member_id: &str) -> bool {
    jarr(evidence, "inventories").iter().any(|entry| {
        let parts = match entry.as_array() {
            Some(parts) if parts.len() >= 2 => parts,
            _ => return false,
        };
        if parts[0].as_str().unwrap_or_default() != connection_id {
            return false;
        }
        let objects = parts[1]
            .get("inventory")
            .and_then(|inventory| inventory.get("objects"))
            .and_then(Value::as_array);
        match objects {
            Some(objects) => objects.iter().any(|object| {
                js(object, "id") == group_id
                    && jstrs(object, "memberIds")
                        .iter()
                        .any(|member| member == member_id)
            }),
            None => false,
        }
    })
}

fn tracked_source(
    evidence: &Value,
    connection_id: &str,
    group_id: &str,
    member_id: &str,
) -> bool {
    jarr(evidence, "sources").iter().any(|source| {
        js(source, "connection_id") == connection_id
            && js(source, "group_id") == group_id
            && js(source, "member_id") == member_id
    })
}

async fn shared_directory_lease(connection: &mut PgConnection) -> Result<bool, Error> {
    plan(PC_TECHNOLOGY_ADVISORY_LOCK, &[])?;
    let row = sqlx::query("SELECT pg_try_advisory_xact_lock(821039320) AS available")
        .fetch_optional(&mut *connection)
        .await?;
    Ok(row
        .map(|row| row.try_get::<bool, _>("available"))
        .transpose()?
        .unwrap_or(false))
}

async fn directory_children(
    connection: &mut PgConnection,
    operation_id: &str,
) -> Result<Vec<Value>, Error> {
    plan(PC_TECHNOLOGY_DIRECTORY_CHILDREN, &[json!(operation_id)])?;
    let rows = sqlx::query(
        "SELECT id,status,last_error FROM people_directory_operations WHERE provision_id=$1 ORDER BY id",
    )
    .bind(operation_id)
    .fetch_all(&mut *connection)
    .await?;
    Ok(rows.iter().map(row_value).collect())
}

async fn operator_authority(
    connection: &mut PgConnection,
    op: &Value,
    now: i64,
) -> Result<bool, Error> {
    plan(
        PC_TECHNOLOGY_OPERATOR_AUTHORITY,
        &[
            json!(js(op, "assignment_id")),
            json!(js(op, "created_by")),
            json!(js(op, "company_id")),
            json!(now),
        ],
    )?;
    let rows = sqlx::query(
        "SELECT 1 FROM assignments WHERE id=$1 AND user_id=$2 AND company_id=$3 AND scope_kind='holding' AND iam_assignment_active(id,$4) AND iam_role_allows(role,company_id,'iam.directory.apply')",
    )
    .bind(js(op, "assignment_id"))
    .bind(js(op, "created_by"))
    .bind(js(op, "company_id"))
    .bind(now)
    .fetch_all(&mut *connection)
    .await?;
    Ok(!rows.is_empty())
}

async fn locked_placement(
    connection: &mut PgConnection,
    engagement_id: &str,
    company_id: &str,
) -> Result<Option<Value>, Error> {
    let sql = pp_lock_sql(PP_LOCK_TECH_PLACEMENT)?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(engagement_id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(row.as_ref().map(row_value))
}

async fn effective_cutoff(
    connection: &mut PgConnection,
    company_id: &str,
    person_id: &str,
    now: i64,
) -> Result<Option<i64>, Error> {
    let sql = pp_sql(RD_TECH_EFFECTIVE_CUTOFF)?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(company_id)
        .bind(person_id)
        .bind(now)
        .fetch_optional(&mut *connection)
        .await?;
    match row {
        Some(row) => Ok(row.try_get::<Option<i64>, _>("at")?),
        None => Ok(None),
    }
}

async fn restored_placement(
    connection: &mut PgConnection,
    company_id: &str,
    engagement_id: &str,
    cutoff: i64,
) -> Result<bool, Error> {
    let sql = pp_sql(RD_TECH_RESTORED_PLACEMENT)?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(company_id)
        .bind(engagement_id)
        .bind(cutoff)
        .fetch_all(&mut *connection)
        .await?;
    Ok(!rows.is_empty())
}

async fn record_blocked(
    connection: &mut PgConnection,
    operation_id: &str,
    reason: &str,
    now: i64,
) -> Result<(), Error> {
    sqlx::query(pp_write_sql("tech_provision_stmt_14")?)
        .bind(operation_id)
        .bind(reason)
        .bind(now)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

async fn append_applied_outbox(
    connection: &mut PgConnection,
    op: &Value,
    now: i64,
) -> Result<(), Error> {
    let operation_id = js(op, "id");
    let command_id = format!("provision:{operation_id}");
    let payload =
        json!({"id": operation_id, "companyId": js(op, "company_id")}).to_string();
    let planned = plan_workflow_outbox(
        WF_NATIVE_TECH_PROVISION_OUTBOX,
        vec![
            json!(command_id.clone()),
            json!(operation_id),
            json!(payload.clone()),
            json!(now),
            json!(command_id.clone()),
        ],
    )
    .map_err(PgTransactionError::Business)?;
    let sql = renumbered(&planned.sql);
    sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&command_id)
        .bind(operation_id)
        .bind(payload)
        .bind(now)
        .bind(&command_id)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

async fn append_applied_audit(
    connection: &mut PgConnection,
    generated_id: &str,
    op: &Value,
    steps: &[Value],
    now: i64,
) -> Result<(), Error> {
    let sql = crate::adapters::identity_write_generated::generated_sql("w_ab81d9e8f333")
        .ok_or_else(unavailable)?;
    sqlx::query(sql)
        .bind(generated_id)
        .bind(js(op, "company_id"))
        .bind(js(op, "created_by"))
        .bind(js(op, "assignment_id"))
        .bind(js(op, "id"))
        .bind(json!({"steps": Value::Array(steps.to_vec())}).to_string())
        .bind(now)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

async fn drain_one(
    connection: &mut PgConnection,
    freshness: &dyn ProvisioningFreshness,
    new_id: &(dyn Fn() -> String + Send + Sync),
    now: i64,
    operation_id: &str,
) -> Result<DrainOutcome, Error> {
    if !shared_directory_lease(connection).await? {
        return Ok(DrainOutcome::LeaseBusy);
    }
    let lock_sql = pp_lock_sql(PP_LOCK_TECH_OPERATION)?;
    let locked = sqlx::query(sqlx::AssertSqlSafe(lock_sql.as_str()))
        .bind(operation_id)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(locked) = locked else {
        return Ok(DrainOutcome::Skipped);
    };
    let op = row_value(&locked);
    let children = directory_children(connection, js(&op, "id")).await?;
    let raw_steps: Vec<Value> = jarr(&op, "steps").into_iter().cloned().collect();
    let steps = child_steps(&raw_steps, &children);
    if children.iter().any(|child| js(child, "status") != "completed") {
        let status = if children.iter().any(|child| js(child, "status") == "blocked") {
            "blocked"
        } else {
            "running"
        };
        sqlx::query(pp_write_sql("tech_provision_stmt_6")?)
            .bind(js(&op, "id"))
            .bind(status)
            .bind(Value::Array(steps.clone()).to_string())
            .bind(first_child_error(&children))
            .execute(&mut *connection)
            .await?;
        return Ok(DrainOutcome::Recorded);
    }
    if !freshness
        .fresh(js(&op, "created_by"), js(&op, "session_id"), now)
        .await?
    {
        return Err(fresh_required());
    }
    if !operator_authority(connection, &op, now).await? {
        return Err(fail_code(
            "PROVISIONING_AUTHORITY_CHANGED",
            "The IT operator's authority changed.",
        ));
    }
    let op_definition = op.get("definition").cloned().unwrap_or(Value::Null);
    let revoke_only = op_definition
        .get("revokeOnly")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let restore_access = op_definition
        .get("restoreAccess")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let evidence = op.get("evidence").cloned().unwrap_or(Value::Null);
    let company_id = js(&op, "company_id").to_owned();
    for plan in jarr(&evidence, "plans") {
        let current = locked_placement(connection, js(plan, "id"), &company_id).await?;
        let placement_ok = current.as_ref().is_some_and(|current| {
            ji(current, "version") == ji(plan, "engagementVersion")
                && (revoke_only
                    || (js(current, "status") == "active"
                        && js(current, "person_status") == "active"))
        });
        if !placement_ok {
            return Err(fail("HR placement changed. Preview provisioning again."));
        }
        let cutoff =
            effective_cutoff(connection, &company_id, js(plan, "personId"), now).await?;
        if let Some(cutoff) = cutoff.filter(|value| *value != 0) {
            if !revoke_only {
                if !restore_access
                    || !restored_placement(connection, &company_id, js(plan, "id"), cutoff)
                        .await?
                {
                    return Err(fail("This employee's access was suspended."));
                }
                let revoke_sql =
                    crate::adapters::identity_write_generated::generated_sql(
                        "w_tech_revoke_old_grants",
                    )
                    .ok_or_else(unavailable)?;
                sqlx::query(revoke_sql)
                    .bind(&company_id)
                    .bind(js(plan, "personId"))
                    .bind(now)
                    .bind(js(&op, "id"))
                    .execute(&mut *connection)
                    .await?;
                sqlx::query(pp_write_sql("tech_provision_stmt_7")?)
                    .bind(&company_id)
                    .bind(js(plan, "personId"))
                    .bind(now)
                    .bind(js(&op, "id"))
                    .execute(&mut *connection)
                    .await?;
                sqlx::query(pp_write_sql("tech_provision_stmt_8")?)
                    .bind(&company_id)
                    .bind(js(plan, "personId"))
                    .bind(now)
                    .execute(&mut *connection)
                    .await?;
            }
        }
        let application_id = format!("{}:{}", js(&op, "id"), js(plan, "id"));
        if !revoke_only {
            sqlx::query(pp_write_sql("tech_provision_stmt_9")?)
                .bind(&company_id)
                .bind(js(plan, "id"))
                .bind(now)
                .execute(&mut *connection)
                .await?;
        }
        if revoke_only {
            sqlx::query(pp_write_sql("tech_provision_stmt_10")?)
                .bind(&application_id)
                .bind(now)
                .execute(&mut *connection)
                .await?;
        }
        let old_ids = jstrs(plan, "oldIds");
        sqlx::query(pp_write_sql("tech_provision_stmt_11")?)
            .bind(old_ids.clone())
            .bind(now)
            .execute(&mut *connection)
            .await?;
        let retire_sql =
            crate::adapters::identity_write_generated::generated_sql("w_e38263fec07c")
                .ok_or_else(unavailable)?;
        sqlx::query(retire_sql)
            .bind(old_ids)
            .execute(&mut *connection)
            .await?;
        let plan_definition = plan.get("definition").cloned().unwrap_or(Value::Null);
        let connection_id = js(&plan_definition, "connectionId").to_owned();
        for group_id in jstrs(&plan_definition, "directoryGroupIds") {
            for member_id in jstrs(plan, "directoryMembers") {
                if was_member(&evidence, &connection_id, &group_id, &member_id)
                    && !tracked_source(&evidence, &connection_id, &group_id, &member_id)
                {
                    let external_sql =
                        crate::adapters::identity_write_generated::generated_sql(
                            "w_eb1c107068b8",
                        )
                        .ok_or_else(unavailable)?;
                    sqlx::query(external_sql)
                        .bind(&connection_id)
                        .bind(&group_id)
                        .bind(&member_id)
                        .bind(now)
                        .execute(&mut *connection)
                        .await?;
                }
                let application_sql =
                    crate::adapters::identity_write_generated::generated_sql("w_13b4ed2f8cc9")
                        .ok_or_else(unavailable)?;
                sqlx::query(application_sql)
                    .bind(&connection_id)
                    .bind(&group_id)
                    .bind(&member_id)
                    .bind(&application_id)
                    .bind(now)
                    .execute(&mut *connection)
                    .await?;
            }
        }
        let mut tasks: Vec<Value> =
            jarr(&plan_definition, "tasks").into_iter().cloned().collect();
        for policy in jarr(&plan_definition, "windowsPolicies") {
            tasks.push(json!({
                "kind": "directory",
                "label": format!("Verify shared GPO · {}", js(policy, "name")),
            }));
        }
        for (index, task) in tasks.iter().enumerate() {
            let kind = js(task, "kind");
            sqlx::query(pp_write_sql("tech_provision_stmt_12")?)
                .bind(format!("{application_id}:task:{index}"))
                .bind(&company_id)
                .bind(kind)
                .bind(js(task, "label"))
                .bind(now)
                .bind(!matches!(kind, "equipment" | "handover"))
                .bind(&application_id)
                .execute(&mut *connection)
                .await?;
        }
    }
    sqlx::query(pp_write_sql("tech_provision_stmt_13")?)
        .bind(js(&op, "id"))
        .bind(Value::Array(steps.clone()).to_string())
        .bind(now)
        .execute(&mut *connection)
        .await?;
    append_applied_outbox(connection, &op, now).await?;
    append_applied_audit(connection, &new_id(), &op, &steps, now).await?;
    Ok(DrainOutcome::Completed)
}

pub async fn drain_provisioning(
    connection: &mut PgConnection,
    freshness: &dyn ProvisioningFreshness,
    new_id: &(dyn Fn() -> String + Send + Sync),
    now: i64,
) -> Result<usize, Error> {
    let due_sql = pp_sql(RD_TECH_DUE_OPERATIONS)?;
    let due = sqlx::query(sqlx::AssertSqlSafe(due_sql.as_str()))
        .fetch_all(&mut *connection)
        .await?;
    let mut completed = 0usize;
    for row in &due {
        let operation_id = row.try_get::<String, _>("id")?;
        sqlx::query("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *connection)
            .await?;
        let outcome = match drain_one(connection, freshness, new_id, now, &operation_id).await {
            Ok(outcome) => outcome,
            Err(error) => {
                let reason = blocked_reason(&error);
                let _ = sqlx::query("ROLLBACK").execute(&mut *connection).await;
                record_blocked(connection, &operation_id, reason, now).await?;
                continue;
            }
        };
        match outcome {
            DrainOutcome::LeaseBusy => {
                sqlx::query("COMMIT").execute(&mut *connection).await?;
                break;
            }
            DrainOutcome::Skipped => {
                let _ = sqlx::query("ROLLBACK").execute(&mut *connection).await;
            }
            DrainOutcome::Recorded => {
                sqlx::query("COMMIT").execute(&mut *connection).await?;
            }
            DrainOutcome::Completed => {
                match sqlx::query("COMMIT").execute(&mut *connection).await {
                    Ok(_) => completed += 1,
                    Err(_) => {
                        let _ =
                            sqlx::query("ROLLBACK").execute(&mut *connection).await;
                        record_blocked(
                            connection,
                            &operation_id,
                            "PROVISIONING_RETRY_REQUIRED",
                            now,
                        )
                        .await?;
                    }
                }
            }
        }
    }
    Ok(completed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recipe() -> Value {
        json!({
            "name": "Standard access",
            "account": "active_directory",
            "connectionId": "conn-1",
            "grants": [{"roleId": "role-1", "expectedRoleRevision": 2, "scopeKind": "holding", "validUntil": 2000000000000_i64}],
            "groupIds": ["group-1"],
            "directoryGroupIds": [],
            "windowsPolicies": [],
            "tasks": [{"kind": "equipment", "label": "Laptop"}],
        })
    }

    #[test]
    fn renumbering_matches_registry_placeholders() {
        assert_eq!(renumbered("SELECT ? , ?"), "SELECT $1 , $2");
        assert_eq!(renumbered("SELECT 1"), "SELECT 1");
    }

    #[test]
    fn registry_write_sql_is_byte_identical() {
        // Former local const texts, now owned by the PP registries.
        assert_eq!(
            pp_write_sql("tech_provision_stmt_1").unwrap(),
            "INSERT INTO people_provision_operations(id,company_id,definition,evidence,status,created_by,assignment_id,session_id,created_at,updated_at) VALUES($1,$2,$3::jsonb,$4::jsonb,'queued',$5,$6,$7,$8,$8)"
        );
        assert_eq!(
            pp_write_sql("tech_provision_stmt_2").unwrap(),
            "INSERT INTO people_applied_packages(id,company_id,person_id,engagement_id,position_id,package_id,package_revision,definition,source_kind,scope,operation_id,authorizing_assignment_id,valid_from,valid_until,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8::jsonb,$9,$10::jsonb,$11,$12,$13,$14,$13)"
        );
        assert_eq!(
            pp_write_sql("tech_provision_stmt_3").unwrap(),
            "INSERT INTO people_provision_grants(id,operation_id,application_id,definition,review_id) VALUES($1,$2,$3,$4::jsonb,$5)"
        );
        assert_eq!(
            pp_write_sql("tech_provision_stmt_4").unwrap(),
            "UPDATE people_provision_operations SET steps=$2::jsonb WHERE id=$1"
        );
        assert_eq!(
            pp_write_sql("tech_provision_stmt_15").unwrap(),
            "UPDATE people_provision_operations SET status='queued',session_id=$2,version=version+1,last_error=NULL,updated_at=$3 WHERE id=$1"
        );
        assert_eq!(
            pp_lock_sql(PP_LOCK_TECH_RETRY_OPERATION).unwrap(),
            "SELECT * FROM people_provision_operations WHERE id=$1 AND company_id=$2 FOR UPDATE"
        );
        assert_eq!(RD_TECH_APPLICATIONS, "people_payroll_rd_tech_applications");
        assert_eq!(RD_TECH_OPERATIONS, "people_payroll_rd_tech_operations");
    }

    #[test]
    fn package_definition_parses_and_refines() {
        let parsed = parse_package_definition(&recipe()).unwrap();
        assert_eq!(parsed["connectionId"], json!("conn-1"));
        assert_eq!(parsed["groupIds"], json!(["group-1"]));

        let mut no_connection = recipe();
        no_connection["connectionId"] = Value::Null;
        assert!(parse_package_definition(&no_connection).is_err());

        let mut computer_policy = recipe();
        computer_policy["windowsPolicies"] = json!([{
            "id": "pol-1", "name": "Policy", "processor": "admx",
            "targetOu": "ou-1", "scope": "computer"
        }]);
        assert!(parse_package_definition(&computer_policy).is_err());

        let mut duplicates = recipe();
        duplicates["groupIds"] = json!(["group-1", "group-1"]);
        assert!(parse_package_definition(&duplicates).is_err());
    }

    #[test]
    fn grouping_merges_members_once() {
        let grouped = group_changes(vec![
            change_image("c1", 1, "g1", &["m1".into(), "m2".into()], "add", "reason"),
            change_image("c1", 1, "g1", &["m2".into(), "m3".into()], "add", "reason"),
            change_image("c1", 1, "g1", &["m1".into()], "remove", "reason"),
            change_image("c2", 1, "g1", &["m9".into()], "add", "reason"),
        ]);
        assert_eq!(grouped.len(), 3);
        assert_eq!(grouped[0]["action"]["memberIds"], json!(["m1", "m2", "m3"]));
        assert_eq!(grouped[1]["action"]["action"], json!("remove"));
        assert_eq!(grouped[2]["connectionId"], json!("c2"));
    }

    #[test]
    fn preview_assembly_names_employees_and_warnings() {
        let input = ProvisioningInput::parse(&json!({
            "engagementIds": ["eng-1"],
            "validUntil": 2000000000000_i64,
            "reason": "Provision reviewed access",
        }))
        .unwrap();
        let plans = vec![json!({
            "id": "eng-1",
            "name": "Ada Lovelace",
            "revision": 2,
            "oldIds": ["app-old"],
            "users": ["user-1"],
            "retained": ["Other · supplemental"],
            "definition": recipe(),
        })];
        let before = vec![json!({
            "id": "app-old",
            "definition": {"name": "Legacy access"},
            "package_revision": 1,
        })];
        let evidence = json!({"plans": plans});
        let result = assemble_preview_result(&input, &evidence, &plans, &before);
        assert_eq!(result["token"].as_str().unwrap().len(), 64);
        assert_eq!(
            result["employees"][0]["packageName"],
            json!("Standard access")
        );
        assert_eq!(
            result["employees"][0]["added"],
            json!([
                "ERPX role (independent review): role-1",
                "ERPX group: group-1"
            ])
        );
        assert_eq!(
            result["employees"][0]["removed"],
            json!(["Legacy access · applied revision 1"])
        );
        assert_eq!(result["employees"][0]["reviews"], json!(1));
        assert_eq!(result["warnings"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn drain_steps_follow_child_states() {
        let steps = vec![
            json!({"id": "a", "status": "queued", "label": "A"}),
            json!({"id": "b", "status": "queued"}),
        ];
        let children = vec![json!({"id": "a", "status": "completed", "last_error": null})];
        let mapped = child_steps(&steps, &children);
        assert_eq!(mapped[0]["status"], json!("completed"));
        assert_eq!(mapped[0]["label"], json!("A"));
        assert_eq!(mapped[1]["status"], json!("blocked"));
        assert_eq!(first_child_error(&children), None);
        let failed = vec![json!({"id": "a", "status": "blocked", "last_error": "provider-error"})];
        assert_eq!(
            first_child_error(&failed),
            Some("provider-error".to_owned())
        );
    }

    #[test]
    fn drain_inventory_and_source_checks() {
        let evidence = json!({
            "inventories": [["conn-1", {"inventory": {"objects": [{"id": "g1", "memberIds": ["m1"]}]}}]],
            "sources": [{"connection_id": "conn-1", "group_id": "g2", "member_id": "m1"}],
        });
        assert!(was_member(&evidence, "conn-1", "g1", "m1"));
        assert!(!was_member(&evidence, "conn-1", "g1", "m2"));
        assert!(!was_member(&evidence, "conn-2", "g1", "m1"));
        assert!(tracked_source(&evidence, "conn-1", "g2", "m1"));
        assert!(!tracked_source(&evidence, "conn-1", "g1", "m1"));
    }

    #[test]
    fn drain_registry_statements_are_byte_identical() {
        assert_eq!(
            pp_write_sql("tech_provision_stmt_6").unwrap(),
            "UPDATE people_provision_operations SET status=$2,steps=$3::jsonb,last_error=$4 WHERE id=$1"
        );
        assert_eq!(
            pp_write_sql("tech_provision_stmt_7").unwrap(),
            "UPDATE people_applied_packages SET ended_at=$3 WHERE company_id=$1 AND person_id=$2 AND operation_id IS DISTINCT FROM $4 AND ended_at IS NULL"
        );
        assert_eq!(
            pp_write_sql("tech_provision_stmt_8").unwrap(),
            "UPDATE people_access_cutoffs SET restored_at=$3 WHERE company_id=$1 AND person_id=$2 AND cancelled_at IS NULL AND restored_at IS NULL AND effective_at<=$3"
        );
        assert_eq!(
            pp_write_sql("tech_provision_stmt_9").unwrap(),
            "UPDATE people_preparation_tasks t SET status='completed',version=t.version+1,updated_at=$3 FROM people_lifecycle_cases lc WHERE t.case_id=lc.id AND lc.company_id=$1 AND lc.engagement_id=$2 AND lc.workflow='placement' AND lc.status='completed' AND lc.kind IN ('onboarding','transfer') AND t.title='Prepare access for employee placement' AND t.status='pending'"
        );
        assert_eq!(
            pp_write_sql("tech_provision_stmt_10").unwrap(),
            "UPDATE people_applied_packages SET ended_at=$2 WHERE id=$1"
        );
        assert_eq!(
            pp_write_sql("tech_provision_stmt_11").unwrap(),
            "UPDATE people_applied_packages SET ended_at=$2 WHERE id=ANY($1::text[]) AND ended_at IS NULL"
        );
        assert_eq!(
            pp_write_sql("tech_provision_stmt_12").unwrap(),
            "INSERT INTO people_preparation_tasks(id,company_id,kind,title,updated_at,privileged,application_id) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT DO NOTHING"
        );
        assert_eq!(
            pp_write_sql("tech_provision_stmt_13").unwrap(),
            "UPDATE people_provision_operations SET status='completed',steps=$2::jsonb,version=version+1,updated_at=$3,last_error=NULL WHERE id=$1"
        );
        assert_eq!(
            pp_write_sql("tech_provision_stmt_14").unwrap(),
            "UPDATE people_provision_operations SET status='blocked',last_error=$2,version=version+1,updated_at=$3 WHERE id=$1"
        );
        assert_eq!(
            pp_lock_sql(PP_LOCK_TECH_OPERATION).unwrap(),
            "SELECT * FROM people_provision_operations WHERE id=$1 AND status IN ('queued','running','retry') FOR UPDATE SKIP LOCKED"
        );
        assert_eq!(
            pp_lock_sql(PP_LOCK_TECH_PLACEMENT).unwrap(),
            "SELECT e.version,e.status,p.status person_status FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id WHERE e.id=$1 AND e.company_id=$2 FOR UPDATE OF e"
        );
        assert_eq!(
            pp_sql(RD_TECH_DUE_OPERATIONS).unwrap(),
            "SELECT id FROM people_provision_operations WHERE status IN ('queued','running','retry') ORDER BY created_at LIMIT 30"
        );
        assert_eq!(
            pp_sql(RD_TECH_EFFECTIVE_CUTOFF).unwrap(),
            "SELECT max(effective_at) at FROM people_access_cutoffs WHERE company_id=$1 AND person_id=$2 AND cancelled_at IS NULL AND restored_at IS NULL AND effective_at<=$3"
        );
    }

    #[test]
    fn blocked_reason_preserves_business_codes() {
        let business = PgTransactionError::Business(BusinessError::new(
            FailureKind::Forbidden,
            "FRESH_MFA_REQUIRED",
            "fresh",
        ));
        assert_eq!(blocked_reason(&business), "FRESH_MFA_REQUIRED");
        let persistence = PgTransactionError::Persistence(
            erpx_platform_runtime_server::public::postgres::PersistenceError::new("X"),
        );
        assert_eq!(blocked_reason(&persistence), "PROVISIONING_RETRY_REQUIRED");
    }
}
