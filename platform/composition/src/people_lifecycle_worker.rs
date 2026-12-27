use erpx_commercial_server::public::people_purchase_controls::people_enforcement_mode;
use erpx_commercial_server::public::purchase_command_boundary::{
    PurchaseCommandBoundary, PurchaseCommandScope, lock_company_purchase_read_sources,
    lock_holding_purchase_read_sources,
};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PackageEnforcementMode, current_package_catalogue,
};
use erpx_identity_access_server::public::control_read_plan::plan as identity_plan;
use erpx_commercial_server::public::owner_read::{
    SETTLEMENT_SOURCES, statement as commercial_statement,
};
use erpx_identity_access_server::public::queued_command_lock::lock_queued_command_authority;
use erpx_identity_access_server::public::queued_iam_authority::{
    CapturedIamAuthority, QueuedIamAuthority, require_queued_iam_authority,
};
use erpx_people_payroll_server::public::native_r3_learning_worker_startup::{
    PgWsBackend, WsConsumer, WsPurpose, ws_policy, ws_releases,
};
use erpx_pms_server::public::feature_availability::assert_production_module_enabled_pg;
use erpx_pms_server::public::scheduled_legal::{
    ScheduledReleaseMode, lock_scheduled_legal_sources,
};
use erpx_platform_administration_server::public::native_lock_plan::{
    PL_LOCK_SCHEDULED_RELEASE_SOURCES, execute_lock_plan,
};
use erpx_people_payroll_server::public::people_lifecycle_drain::{
    LifecycleClaimMode, LifecycleDrainPorts, LifecycleFinanceFlushPort, LifecycleFuture,
    LifecycleIdentityPort, LifecycleOrgDraftsPort, LifecycleOrganizationPort, LifecyclePay,
    LifecyclePolicy, LifecyclePosition, LifecyclePurchasePort, LifecycleProjectWorkerPort,
    LifecycleWorkflowPort, ProjectJobStarted, ProjectWorkerTarget, PurchaseStarted,
    drain_people_lifecycle,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, PgTransactionError, PoolLimits, connect_pool,
};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use erpx_workflow_server::public::workflow_wave3::{
    WF_NATIVE_LIFECYCLE_WORKER_OUTBOX, WF_NATIVE_PROJECT_WORKER_COMMAND_EVIDENCE,
    plan as workflow_plan,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgConnection, Row};
use sqlx::Column;
use std::collections::BTreeMap;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

type LifecycleError = PgTransactionError<BusinessError>;

fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut index = 0usize;
    for c in sql.chars() {
        if c == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(c);
        }
    }
    out
}

fn bind_values<'q>(
    mut query: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    values: &[Value],
) -> sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments> {
    for value in values {
        query = match value {
            Value::String(text) => match serde_json::from_str::<Value>(text) {
                Ok(parsed @ (Value::Object(_) | Value::Array(_))) => query.bind(parsed),
                _ => query.bind(text.clone()),
            },
            Value::Number(number) => query.bind(number.as_i64().unwrap_or(0)),
            Value::Null => query.bind(Option::<String>::None),
            Value::Object(_) | Value::Array(_) => query.bind(value.clone()),
            _ => query.bind(value.to_string()),
        };
    }
    query
}

fn biz(error: BusinessError) -> LifecycleError {
    PgTransactionError::Business(error)
}

fn unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

async fn run_identity(
    connection: &mut PgConnection,
    kind: &str,
    values: Vec<Value>,
) -> Result<Vec<sqlx::postgres::PgRow>, LifecycleError> {
    let plan = identity_plan(kind, &values).map_err(biz)?;
    let rows = bind_values(sqlx::query(plan.sql), &plan.values)
        .fetch_all(&mut *connection)
        .await?;
    Ok(rows)
}

async fn run_org(
    connection: &mut PgConnection,
    kind: &str,
    values: Vec<Value>,
) -> Result<Vec<sqlx::postgres::PgRow>, LifecycleError> {
    let sql = erpx_organization_server::public::sql_for(kind, &values).ok_or_else(|| {
        biz(unavailable(
            "LIFECYCLE_RETRY_REQUIRED",
            "The organization statement is unavailable.",
        ))
    })?;
    let rows = bind_values(sqlx::query(AssertSqlSafe(numbered(&sql))), &values)
        .fetch_all(&mut *connection)
        .await?;
    Ok(rows)
}

fn text_of(row: &sqlx::postgres::PgRow, column: &str) -> String {
    row.try_get::<String, _>(column).unwrap_or_default()
}

fn opt_text_of(row: &sqlx::postgres::PgRow, column: &str) -> Option<String> {
    row.try_get::<Option<String>, _>(column).ok().flatten()
}

fn int_of(row: &sqlx::postgres::PgRow, column: &str) -> i64 {
    if let Ok(value) = row.try_get::<i64, _>(column) {
        return value;
    }
    if let Ok(value) = row.try_get::<i32, _>(column) {
        return value as i64;
    }
    if let Ok(value) = row.try_get::<f64, _>(column) {
        return value as i64;
    }
    0
}

fn json_of(row: &sqlx::postgres::PgRow, column: &str) -> Value {
    if let Ok(Some(value)) = row.try_get::<Option<Value>, _>(column) {
        return value;
    }
    match row.try_get::<Option<String>, _>(column) {
        Ok(Some(text)) => serde_json::from_str(&text).unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

fn row_value(row: &sqlx::postgres::PgRow) -> Value {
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

fn millis_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn consumer_of(name: &str) -> Option<WsConsumer> {
    match name {
        "projects" => Some(WsConsumer::Projects),
        "learn" => Some(WsConsumer::Learn),
        _ => None,
    }
}

fn source_changed(consumer: WsConsumer) -> BusinessError {
    match consumer {
        WsConsumer::Learn => BusinessError::new(
            FailureKind::Conflict,
            "LEARNING_WORKER_SOURCE_CHANGED",
            "The selected Company account, worker or reviewed placement changed. Reload this worker preparation.",
        ),
        WsConsumer::Projects => BusinessError::new(
            FailureKind::Conflict,
            "PROJECT_WORKER_SOURCE_CHANGED",
            "The selected Company account, worker or reviewed placement changed. Reload this worker preparation.",
        ),
    }
}

async fn people_read(
    connection: &mut PgConnection,
    kind: &str,
    values: Vec<Value>,
) -> Result<Option<sqlx::postgres::PgRow>, LifecycleError> {
    let statement =
        erpx_people_payroll_server::public::native_read_sql::read_statement(kind).ok_or_else(|| {
            biz(unavailable(
                "LIFECYCLE_RETRY_REQUIRED",
                "The project worker statement is unavailable.",
            ))
        })?;
    let row = bind_values(
        sqlx::query(AssertSqlSafe(numbered(statement.sql))),
        &values,
    )
    .fetch_optional(&mut *connection)
    .await?;
    Ok(row)
}

fn account_with_updated_at(
    mut account: Value,
    updated_at: Option<i64>,
) -> Result<Value, LifecycleError> {
    let Some(updated_at) = updated_at else {
        return Err(biz(unavailable(
            "LIFECYCLE_RETRY_REQUIRED",
            "The project worker account is unavailable.",
        )));
    };
    let Some(object) = account.as_object_mut() else {
        return Err(biz(unavailable(
            "LIFECYCLE_RETRY_REQUIRED",
            "The project worker account is unavailable.",
        )));
    };
    object.insert("updatedAt".to_owned(), json!(updated_at));
    Ok(account)
}

async fn project_subject(
    connection: &mut PgConnection,
    control: Option<&DatabasePool>,
    company_id: &str,
    account_id: &str,
) -> Result<Option<String>, LifecycleError> {
    let members = run_identity(
        connection,
        "pc_worker_startup_members",
        vec![json!(company_id), json!(account_id)],
    )
    .await?;
    if members.is_empty() {
        return Ok(None);
    }
    let Some(control) = control else {
        return Ok(None);
    };
    let plan = identity_plan("pc_user_extended_name_email", &vec![json!(account_id)])
        .map_err(biz)?;
    let mut control_connection = control.raw().acquire().await.map_err(|_| {
        biz(unavailable(
            "LIFECYCLE_RETRY_REQUIRED",
            "The project worker account is unavailable.",
        ))
    })?;
    let account_row = bind_values(sqlx::query(plan.sql), &plan.values)
        .fetch_optional(&mut *control_connection)
        .await?;
    let Some(account_row) = account_row else {
        return Ok(None);
    };
    let updated_at = account_row
        .try_get::<Option<i64>, _>("updatedAt")
        .ok()
        .flatten()
        .or_else(|| opt_text_of(&account_row, "updatedAt").and_then(|text| text.parse().ok()));
    let account = account_with_updated_at(row_value(&account_row), updated_at)?;
    let linkage = run_identity(
        connection,
        "pc_worker_startup_linkage",
        vec![json!(company_id), json!(account_id)],
    )
    .await?;
    let members: Vec<Value> = members.iter().map(row_value).collect();
    let linkage: Vec<Value> = linkage.iter().map(row_value).collect();
    Ok(Some(
        json!({"account": account, "members": members, "linkage": linkage}).to_string(),
    ))
}



async fn project_authority(
    connection: &mut PgConnection,
    company_id: &str,
    actor_id: &str,
    saved: &Value,
) -> Result<Option<Value>, LifecycleError> {
    let iam = saved
        .get("iam")
        .filter(|value| value.is_object())
        .cloned()
        .unwrap_or_else(|| json!({}));
    let assignment_id = saved.get("assignmentId").cloned().unwrap_or(Value::Null);
    let role = saved.get("role").cloned().unwrap_or(Value::Null);
    let queued_version = iam
        .get("queuedAssignmentVersion")
        .filter(|value| !value.is_null())
        .or_else(|| {
            saved
                .get("assignmentVersion")
                .filter(|value| !value.is_null())
        })
        .cloned()
        .unwrap_or(Value::Null);
    let session_id = saved
        .get("sessionId")
        .filter(|value| !value.is_null())
        .cloned()
        .unwrap_or(Value::Null);
    let rows = run_identity(
        connection,
        "pc_worker_startup_job_authority",
        vec![
            assignment_id,
            json!(actor_id),
            json!(company_id),
            role.clone(),
            queued_version,
            session_id.clone(),
        ],
    )
    .await?;
    let Some(row) = rows.first() else {
        return Ok(None);
    };
    let role_text = role.as_str().unwrap_or_default();
    let current = require_queued_iam_authority(
        connection,
        &QueuedIamAuthority {
            company_id,
            user_id: actor_id,
            role: role_text,
            session_id: session_id.as_str(),
            captured: CapturedIamAuthority::default(),
            permission: None,
            scope: None,
        },
        millis_now(),
    )
    .await?;
    if !current.permissions.iter().any(|item| item == "people.manage")
        || !current
            .permissions
            .iter()
            .any(|item| item == "organization.manage")
    {
        return Ok(None);
    }
    let iam_object = iam.as_object();
    let field = |key: &str| iam_object.and_then(|object| object.get(key));
    let retained = match field("identityVersion") {
        None => true,
        Some(value) => value.as_i64() == Some(current.identity_version),
    } && match field("roleRevision") {
        None => true,
        Some(value) => value.as_i64() == Some(current.role_revision),
    } && match field("hrAppointmentVersion") {
        None => true,
        Some(value) if value.is_null() => false,
        Some(value) => match value.as_i64() {
            Some(number) => current.hr_appointment_version == Some(number),
            None => false,
        },
    } && match field("emergencyUntil") {
        None => true,
        Some(value) if value.is_null() => current.emergency_until.is_none(),
        Some(value) => match value.as_i64() {
            Some(number) => current.emergency_until == Some(number),
            None => false,
        },
    };
    if !retained {
        return Ok(None);
    }
    Ok(Some(json!({
        "row": row_value(row),
        "current": {
            "identityVersion": current.identity_version,
            "roleRevision": current.role_revision,
            "hrAppointmentVersion": current.hr_appointment_version,
            "emergencyUntil": current.emergency_until,
            "permissions": current.permissions,
            "grantablePermissions": current.grantable_permissions,
            "principalId": current.principal_id,
            "personId": current.person_id,
            "personUserIds": current.person_user_ids,
            "freshUntil": current.fresh_until,
        },
    })))
}

async fn project_positions(
    connection: &mut PgConnection,
    company_id: &str,
) -> Result<Vec<Value>, LifecycleError> {
    let rows = run_org(
        connection,
        "project_worker_positions",
        vec![json!(company_id)],
    )
    .await?;
    Ok(rows
        .iter()
        .map(|row| json!({"id": text_of(row, "id"), "level_id": text_of(row, "level_id")}))
        .collect())
}

async fn project_org_image(
    connection: &mut PgConnection,
    company_id: &str,
) -> Result<Option<String>, LifecycleError> {
    let rows = run_org(
        connection,
        "project_worker_source_image",
        vec![
            json!(company_id),
            json!(company_id),
            json!(company_id),
            json!(company_id),
        ],
    )
    .await?;
    Ok(rows.first().and_then(|row| opt_text_of(row, "image")))
}

async fn project_evidence(
    connection: &mut PgConnection,
    company_id: &str,
    record_id: &str,
) -> Result<Option<String>, LifecycleError> {
    let plan = workflow_plan(
        WF_NATIVE_PROJECT_WORKER_COMMAND_EVIDENCE,
        vec![
            json!(record_id),
            json!(company_id),
            json!(record_id),
            json!(company_id),
            json!(record_id),
            json!(company_id),
        ],
    )
    .map_err(biz)?;
    let row = bind_values(
        sqlx::query(AssertSqlSafe(numbered(&plan.sql))),
        &plan.values,
    )
    .fetch_optional(&mut *connection)
    .await?;
    Ok(row.and_then(|row| opt_text_of(&row, "image")))
}

fn state_text(state: &Value, key: &str) -> String {
    state
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn state_int(state: &Value, key: &str) -> i64 {
    state.get(key).and_then(Value::as_i64).unwrap_or(0)
}

struct IdentityPort;

impl LifecycleIdentityPort<LifecycleError> for IdentityPort {
    fn revoke_assignments<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        person_id: &'a str,
        effective_at: i64,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move {
            run_identity(
                connection,
                "pc_lifecycle_worker_revoke_assignments",
                vec![json!(company_id), json!(person_id), json!(effective_at)],
            )
            .await?;
            Ok(())
        })
    }

    fn clear_active_contexts<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        person_id: &'a str,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move {
            run_identity(
                connection,
                "pc_lifecycle_worker_clear_active_contexts",
                vec![json!(company_id), json!(person_id)],
            )
            .await?;
            Ok(())
        })
    }

    fn authority_valid<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        authorizing_assignment_id: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, bool, LifecycleError> {
        Box::pin(async move {
            let rows = run_identity(
                connection,
                "pc_lifecycle_worker_authority",
                vec![json!(authorizing_assignment_id), json!(now)],
            )
            .await?;
            Ok(!rows.is_empty())
        })
    }

    fn revoke_case_assignments<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        person_id: &'a str,
        effective_at: i64,
        case_id: &'a str,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move {
            run_identity(
                connection,
                "pc_lifecycle_worker_revoke_case_assignments",
                vec![
                    json!(company_id),
                    json!(person_id),
                    json!(effective_at),
                    json!(case_id),
                ],
            )
            .await?;
            Ok(())
        })
    }

    fn revoke_cutoff<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        person_id: &'a str,
        effective_at: i64,
        case_id: &'a str,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move {
            run_identity(
                connection,
                "pc_lifecycle_worker_revoke_cutoff",
                vec![
                    json!(company_id),
                    json!(person_id),
                    json!(effective_at),
                    json!(case_id),
                ],
            )
            .await?;
            Ok(())
        })
    }

    fn applied_audit_insert<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        value: &'a str,
        company_id: &'a str,
        case_id: &'a str,
        payload: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move {
            run_identity(
                connection,
                "pc_lifecycle_applied_audit_insert",
                vec![
                    json!(value),
                    json!(company_id),
                    json!(case_id),
                    json!(payload),
                    json!(now),
                ],
            )
            .await?;
            Ok(())
        })
    }
}

struct OrganizationPort;

impl LifecycleOrganizationPort<LifecycleError> for OrganizationPort {
    fn read_position<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        position_id: Option<&'a str>,
    ) -> LifecycleFuture<'a, Option<LifecyclePosition>, LifecycleError> {
        Box::pin(async move {
            let rows = run_org(
                connection,
                "lifecycle_read_rehire_position",
                vec![json!(company_id), json!(position_id)],
            )
            .await?;
            Ok(rows.first().map(|row| {
                let is_ceo = row
                    .try_get::<i64, _>("is_ceo")
                    .map(|v| v != 0)
                    .unwrap_or_else(|_| {
                        row.try_get::<i32, _>("is_ceo")
                            .map(|v| v != 0)
                            .unwrap_or(false)
                    });
                LifecyclePosition {
                    id: text_of(row, "id"),
                    is_ceo,
                    level_id: text_of(row, "level_id"),
                    branch_id: opt_text_of(row, "branch_id"),
                    department_id: opt_text_of(row, "department_id"),
                    title: text_of(row, "title"),
                }
            }))
        })
    }

    fn manager_eligible<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        manager: &'a str,
        company_id: &'a str,
        level_id: &'a str,
    ) -> LifecycleFuture<'a, bool, LifecycleError> {
        Box::pin(async move {
            let rows = run_org(
                connection,
                "lifecycle_read_rehire_engagement",
                vec![json!(level_id), json!(manager), json!(company_id)],
            )
            .await?;
            Ok(!rows.is_empty())
        })
    }

    fn read_pay<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        position_id: &'a str,
    ) -> LifecycleFuture<'a, Option<LifecyclePay>, LifecycleError> {
        Box::pin(async move {
            let rows = run_org(
                connection,
                "lifecycle_read_position_pay",
                vec![json!(company_id), json!(position_id)],
            )
            .await?;
            Ok(rows.first().map(|row| LifecyclePay {
                pay_group_id: text_of(row, "pay_group_id"),
                currency: text_of(row, "currency"),
                monthly_amount_minor: row
                    .try_get::<i64, _>("monthly_amount_minor")
                    .unwrap_or(0),
            }))
        })
    }

    fn read_policy<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        level_id: &'a str,
    ) -> LifecycleFuture<'a, Option<LifecyclePolicy>, LifecycleError> {
        Box::pin(async move {
            let rows = run_org(
                connection,
                "lifecycle_read_leave_default",
                vec![json!(company_id), json!(level_id)],
            )
            .await?;
            Ok(rows.first().map(|row| LifecyclePolicy {
                policy_version_id: text_of(row, "policy_version_id"),
                effective_from: text_of(row, "effective_from"),
            }))
        })
    }
}

struct WorkflowPort;

impl LifecycleWorkflowPort<LifecycleError> for WorkflowPort {
    fn applied_outbox<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        value: &'a str,
        actor: &'a str,
        case_id: &'a str,
        version: i64,
        payload: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move {
            let plan = workflow_plan(
                WF_NATIVE_LIFECYCLE_WORKER_OUTBOX,
                vec![
                    json!(value),
                    json!(actor),
                    json!(case_id),
                    json!(version),
                    json!(payload),
                    json!(now),
                ],
            )
            .map_err(biz)?;
            bind_values(
                sqlx::query(AssertSqlSafe(numbered(&plan.sql))),
                &plan.values,
            )
            .execute(&mut *connection)
            .await?;
            Ok(())
        })
    }
}

fn discard_boundaries(
    live: &std::sync::Mutex<std::collections::HashMap<String, PurchaseCommandBoundary>>,
    keys: &[String],
) {
    if keys.is_empty() {
        return;
    }
    let mut live = live.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    for key in keys {
        live.remove(key);
    }
}

struct PurchasePort {
    holding: HoldingId,
    mode: PackageEnforcementMode,
    live: std::sync::Mutex<std::collections::HashMap<String, PurchaseCommandBoundary>>,
}

impl LifecyclePurchasePort<LifecycleError> for PurchasePort {
    fn holding_locks<'a>(
        &'a self,
        connection: &'a mut PgConnection,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move {
            lock_holding_purchase_read_sources(connection).await?;
            Ok(())
        })
    }

    fn company_locks<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move {
            let company = CompanyId::new(company_id).map_err(biz)?;
            lock_company_purchase_read_sources(connection, &company).await?;
            Ok(())
        })
    }

    fn check_and_prime<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        _case_id: &'a str,
        outgoing: bool,
    ) -> LifecycleFuture<'a, PurchaseStarted, LifecycleError> {
        Box::pin(async move {
            let company = CompanyId::new(company_id).map_err(biz)?;
            let catalogue = current_package_catalogue().map_err(biz)?;
            let key = format!("people-lifecycle-job:{}", uuid::Uuid::new_v4().simple());
            let purpose = if outgoing {
                CapabilityPurpose::SettleExisting
            } else {
                CapabilityPurpose::NewWork
            };
            let scope = PurchaseCommandScope {
                company_id: company.clone(),
                capability: "people.lifecycle".to_owned(),
                purpose,
            };
            let Some(mut boundary) =
                PurchaseCommandBoundary::new(self.mode, key.clone(), scope).map_err(biz)?
            else {
                return Ok(PurchaseStarted {
                    boundary_key: key,
                    state: Value::Null,
                });
            };
            boundary.begin(connection, &self.holding, &catalogue).await?;
            self.live
                .lock()
                .map_err(|_| {
                    biz(unavailable(
                        "LIFECYCLE_RETRY_REQUIRED",
                        "The purchase boundary store is unavailable.",
                    ))
                })?
                .insert(key.clone(), boundary);
            Ok(PurchaseStarted {
                boundary_key: key,
                state: json!({
                    "company_id": company.as_str(),
                    "purpose": if outgoing { "settle-existing" } else { "new-work" },
                }),
            })
        })
    }

    fn finish_boundary<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        started: &'a PurchaseStarted,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move {
            if started.state.is_null() {
                return Ok(());
            }
            let catalogue = current_package_catalogue().map_err(biz)?;
            let Some(mut boundary) = self
                .live
                .lock()
                .map_err(|_| {
                    biz(unavailable(
                        "LIFECYCLE_RETRY_REQUIRED",
                        "The purchase boundary store is unavailable.",
                    ))
                })?
                .remove(&started.boundary_key)
            else {
                return Err(biz(unavailable(
                    "LIFECYCLE_RETRY_REQUIRED",
                    "The purchase boundary is no longer available to complete.",
                )));
            };
            boundary.complete(connection, &self.holding, &catalogue).await?;
            Ok(())
        })
    }

    fn abandon(&self, started: &PurchaseStarted) {
        if started.state.is_null() {
            return;
        }
        discard_boundaries(&self.live, std::slice::from_ref(&started.boundary_key));
    }
}

struct ProjectPort {
    holding: HoldingId,
    control: Option<DatabasePool>,
    live: std::sync::Mutex<std::collections::HashMap<String, PurchaseCommandBoundary>>,
}

impl LifecycleProjectWorkerPort<LifecycleError> for ProjectPort {
    fn target<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        now: i64,
    ) -> LifecycleFuture<'a, Option<ProjectWorkerTarget>, LifecycleError> {
        Box::pin(async move {
            if self.control.is_none() {
                return Ok(None);
            }
            let statement =
                erpx_people_payroll_server::public::native_read_sql::read_statement(
                    "people_payroll_rd_project_worker_job_preflight",
                )
                .ok_or_else(|| {
                    biz(unavailable(
                        "LIFECYCLE_RETRY_REQUIRED",
                        "The project worker preflight statement is unavailable.",
                    ))
                })?;
            let row = sqlx::query(AssertSqlSafe(numbered(statement.sql)))
                .bind(now)
                .bind(now)
                .fetch_optional(&mut *connection)
                .await?;
            Ok(row.map(|row| ProjectWorkerTarget {
                case_id: text_of(&row, "id"),
                company_id: text_of(&row, "company_id"),
                consumer: text_of(&row, "consumer"),
            }))
        })
    }

    fn source_locks<'a>(
        &'a self,
        connection: &'a mut PgConnection,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move {
            let settlement =
                commercial_statement(SETTLEMENT_SOURCES).ok_or_else(|| {
                    biz(unavailable(
                        "LIFECYCLE_RETRY_REQUIRED",
                        "The project worker lock statement is unavailable.",
                    ))
                })?;
            sqlx::query(AssertSqlSafe(settlement))
                .execute(&mut *connection)
                .await?;
            let backend = PgWsBackend;
            backend
                .receipts_lock_on(connection, true)
                .await
                .map_err(biz)?;
            backend
                .sources_lock_on(connection, true)
                .await
                .map_err(biz)?;
            run_org(connection, "org_lock_project_worker_sources", vec![]).await?;
            run_org(connection, "org_lock_staff_history_write", vec![]).await?;
            backend
                .startup_table_lock_on(connection)
                .await
                .map_err(biz)?;
            lock_queued_command_authority(connection).await?;
            if std::env::var("NODE_ENV").as_deref() == Ok("production") {
                lock_scheduled_legal_sources(
                    connection,
                    ScheduledReleaseMode::Production,
                )
                .await?;
                execute_lock_plan(
                    connection,
                    PL_LOCK_SCHEDULED_RELEASE_SOURCES,
                    &[],
                )
                .await
                .map_err(biz)?;
            }
            Ok(())
        })
    }

    fn prepare<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        target: &'a ProjectWorkerTarget,
    ) -> LifecycleFuture<'a, ProjectJobStarted, LifecycleError> {
        Box::pin(async move {
            let Some(consumer) = consumer_of(&target.consumer) else {
                return Err(biz(unavailable(
                    "LIFECYCLE_RETRY_REQUIRED",
                    "The project worker consumer is unavailable.",
                )));
            };
            let source = people_read(
                connection,
                "people_payroll_rd_project_worker_job_source",
                vec![
                    json!(target.case_id),
                    json!(target.company_id),
                    json!(target.consumer),
                ],
            )
            .await?
            .ok_or_else(|| biz(source_changed(consumer)))?;
            if text_of(&source, "status") != "scheduled" {
                return Err(biz(source_changed(consumer)));
            }
            let company_id = text_of(&source, "company_id");
            let person_id = text_of(&source, "person_id");
            let engagement_id = text_of(&source, "engagement_id");
            let account_id = text_of(&source, "account_id");
            let actor_id = text_of(&source, "actor_id");
            let authorizing_assignment_id = text_of(&source, "authorizing_assignment_id");
            let created_by = text_of(&source, "created_by");
            let saved = json_of(&source, "authority_json");
            let definition = json_of(&source, "definition");
            let proof = json_of(&source, "proof");
            let account_image =
                project_subject(connection, self.control.as_ref(), &company_id, &account_id)
                    .await?;
            let authority =
                project_authority(connection, &company_id, &actor_id, &saved).await?;
            let positions = project_positions(connection, &company_id).await?;
            let org_image = project_org_image(connection, &company_id).await?;
            let engagement = people_read(
                connection,
                "people_payroll_rd_project_worker_engagement",
                vec![
                    json!(engagement_id),
                    json!(person_id),
                    json!(company_id),
                ],
            )
            .await?;
            if account_image.is_none()
                || authority.is_none()
                || engagement.is_none()
                || saved.get("assignmentId").and_then(Value::as_str)
                    != Some(authorizing_assignment_id.as_str())
                || created_by != actor_id
            {
                return Err(biz(source_changed(consumer)));
            }
            let engagement_version = engagement
                .as_ref()
                .map(|row| int_of(row, "version"))
                .unwrap_or(0);
            let manager_image =
                match definition.get("managerPersonId").and_then(Value::as_str) {
                    Some(manager_id) => Some(
                        PgWsBackend
                            .person_image_on(connection, &company_id, manager_id)
                            .await
                            .map_err(biz)?,
                    ),
                    None => None,
                };
            let person_user = people_read(
                connection,
                "people_payroll_rd_project_worker_person_user",
                vec![json!(person_id), json!(company_id)],
            )
            .await?;
            if person_user
                .as_ref()
                .and_then(|row| opt_text_of(row, "user_id"))
                .as_deref()
                != Some(account_id.as_str())
            {
                return Err(biz(source_changed(consumer)));
            }
            for module in ws_releases(consumer) {
                assert_production_module_enabled_pg(connection, &company_id, module).await?;
            }
            let catalogue = current_package_catalogue().map_err(biz)?;
            PgWsBackend
                .require_purchases_on(
                    connection,
                    &catalogue,
                    &company_id,
                    consumer,
                    WsPurpose::SettleExisting,
                    TimestampMillis::new(millis_now()),
                )
                .await
                .map_err(biz)?;
            let company = CompanyId::new(&company_id).map_err(biz)?;
            let unit_key = format!("project-worker-job:{}", uuid::Uuid::new_v4());
            let mut boundary_keys = Vec::new();
            for (index, capability) in ws_policy(consumer).capabilities.iter().enumerate() {
                let key = format!("{}:{}", unit_key, index);
                let scope = PurchaseCommandScope {
                    company_id: company.clone(),
                    capability: (*capability).to_owned(),
                    purpose: CapabilityPurpose::SettleExisting,
                };
                let mut boundary = match PurchaseCommandBoundary::new(
                    PackageEnforcementMode::Enforced,
                    key.clone(),
                    scope,
                )
                .map_err(biz)
                {
                    Ok(Some(boundary)) => boundary,
                    Ok(None) => {
                        discard_boundaries(&self.live, &boundary_keys);
                        return Err(biz(unavailable(
                            "LIFECYCLE_RETRY_REQUIRED",
                            "The project worker purchase boundary is unavailable.",
                        )));
                    }
                    Err(error) => {
                        discard_boundaries(&self.live, &boundary_keys);
                        return Err(error);
                    }
                };
                if let Err(error) =
                    boundary.begin(connection, &self.holding, &catalogue).await
                {
                    discard_boundaries(&self.live, &boundary_keys);
                    return Err(error);
                }
                match self.live.lock() {
                    Ok(mut live) => {
                        live.insert(key.clone(), boundary);
                    }
                    Err(_) => {
                        discard_boundaries(&self.live, &boundary_keys);
                        return Err(biz(unavailable(
                            "LIFECYCLE_RETRY_REQUIRED",
                            "The project worker purchase boundary store is unavailable.",
                        )));
                    }
                }
                boundary_keys.push(key);
            }
            Ok(ProjectJobStarted {
                state: json!({
                    "consumer": target.consumer,
                    "id": text_of(&source, "id"),
                    "company_id": company_id,
                    "person_id": person_id,
                    "engagement_id": engagement_id,
                    "account_id": account_id,
                    "version": int_of(&source, "version"),
                    "actor_id": actor_id,
                    "authorizing_assignment_id": authorizing_assignment_id,
                    "created_by": created_by,
                    "proof_command_id": proof
                        .get("commandId")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                    "saved": saved,
                    "definition": definition,
                    "account_image": account_image,
                    "authority": authority,
                    "positions": positions,
                    "org_image": org_image,
                    "engagement_version": engagement_version,
                    "manager_image": manager_image,
                    "boundary_keys": boundary_keys,
                }),
            })
        })
    }

    fn finish<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        started: &'a ProjectJobStarted,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move {
            let state = &started.state;
            let Some(consumer) = consumer_of(&state_text(state, "consumer")) else {
                return Err(biz(unavailable(
                    "LIFECYCLE_RETRY_REQUIRED",
                    "The project worker consumer is unavailable.",
                )));
            };
            let case_id = state_text(state, "id");
            let company_id = state_text(state, "company_id");
            let person_id = state_text(state, "person_id");
            let engagement_id = state_text(state, "engagement_id");
            let account_id = state_text(state, "account_id");
            let definition = state
                .get("definition")
                .cloned()
                .unwrap_or(Value::Null);
            let after = people_read(
                connection,
                "people_payroll_rd_project_worker_job_status",
                vec![json!(case_id), json!(company_id)],
            )
            .await?
            .ok_or_else(|| biz(source_changed(consumer)))?;
            let engagement = people_read(
                connection,
                "people_payroll_rd_project_worker_engagement",
                vec![
                    json!(engagement_id),
                    json!(person_id),
                    json!(company_id),
                ],
            )
            .await?
            .ok_or_else(|| biz(source_changed(consumer)))?;
            let position_id = definition
                .get("positionId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let position = state
                .get("positions")
                .and_then(Value::as_array)
                .and_then(|positions| {
                    positions.iter().find(|row| {
                        row.get("id").and_then(Value::as_str) == Some(position_id.as_str())
                    })
                })
                .ok_or_else(|| biz(source_changed(consumer)))?;
            let position_level = position
                .get("level_id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            if text_of(&after, "status") != "completed"
                || int_of(&after, "version") != state_int(state, "version") + 1
                || text_of(&engagement, "status") != "active"
                || int_of(&engagement, "version")
                    != state_int(state, "engagement_version") + 1
                || opt_text_of(&engagement, "position_id").as_deref()
                    != Some(position_id.as_str())
                || opt_text_of(&engagement, "level_id").as_deref()
                    != Some(position_level.as_str())
                || opt_text_of(&engagement, "manager_person_id")
                    != definition
                        .get("managerPersonId")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
            {
                return Err(biz(source_changed(consumer)));
            }
            let expected_person = PgWsBackend
                .person_image_on(connection, &company_id, &person_id)
                .await
                .map_err(biz)?;
            let expected_evidence =
                project_evidence(connection, &company_id, &case_id).await?;
            let expected_applied_rows = run_identity(
                connection,
                "pc_worker_startup_evidence",
                vec![json!(company_id), json!(case_id)],
            )
            .await?;
            let expected_applied = expected_applied_rows
                .first()
                .and_then(|row| opt_text_of(row, "image"));
            let catalogue = current_package_catalogue().map_err(biz)?;
            let boundary_keys: Vec<String> = state
                .get("boundary_keys")
                .and_then(Value::as_array)
                .map(|keys| {
                    keys.iter()
                        .filter_map(|key| key.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            for key in &boundary_keys {
                let mut boundary = self
                    .live
                    .lock()
                    .map_err(|_| {
                        biz(unavailable(
                            "LIFECYCLE_RETRY_REQUIRED",
                            "The project worker purchase boundary store is unavailable.",
                        ))
                    })?
                    .remove(key)
                    .ok_or_else(|| {
                        biz(unavailable(
                            "LIFECYCLE_RETRY_REQUIRED",
                            "The project worker purchase boundary is no longer available to complete.",
                        ))
                    })?;
                boundary.complete(connection, &self.holding, &catalogue).await?;
            }
            erpx_finance_server::public::finance_deferred_effects::flush_finance_deferred_effects(
                connection,
            )
            .await?;
            let saved = state.get("saved").cloned().unwrap_or(Value::Null);
            let actor_id = state_text(state, "actor_id");
            let account_image =
                project_subject(connection, self.control.as_ref(), &company_id, &account_id)
                    .await?;
            let authority =
                project_authority(connection, &company_id, &actor_id, &saved).await?;
            let org_image = project_org_image(connection, &company_id).await?;
            let person_image = PgWsBackend
                .person_image_on(connection, &company_id, &person_id)
                .await
                .map_err(biz)?;
            let retained_kind = match consumer {
                WsConsumer::Learn => "people_payroll_rd_project_worker_retained_learn",
                WsConsumer::Projects => "people_payroll_rd_project_worker_retained_projects",
            };
            let retained = people_read(
                connection,
                retained_kind,
                vec![
                    json!(case_id),
                    json!(company_id),
                    json!(state_text(state, "proof_command_id")),
                ],
            )
            .await?
            .is_some();
            let manager_image =
                match definition.get("managerPersonId").and_then(Value::as_str) {
                    Some(manager_id) => Some(
                        PgWsBackend
                            .person_image_on(connection, &company_id, manager_id)
                            .await
                            .map_err(biz)?,
                    ),
                    None => None,
                };
            let terminal = people_read(
                connection,
                "people_payroll_rd_project_worker_terminal",
                vec![json!(case_id), json!(company_id)],
            )
            .await?
            .is_some();
            let evidence = project_evidence(connection, &company_id, &case_id).await?;
            let applied_rows = run_identity(
                connection,
                "pc_worker_startup_evidence",
                vec![json!(company_id), json!(case_id)],
            )
            .await?;
            let applied = applied_rows
                .first()
                .and_then(|row| opt_text_of(row, "image"));
            let before_manager = state
                .get("manager_image")
                .and_then(Value::as_str)
                .map(str::to_owned);
            if !terminal
                || evidence != expected_evidence
                || applied != expected_applied
                || manager_image != before_manager
                || account_image.as_deref()
                    != Some(state_text(state, "account_image").as_str())
                || authority.as_ref() != state.get("authority")
                || org_image.as_deref()
                    != state.get("org_image").and_then(Value::as_str)
                || person_image != expected_person
                || !retained
            {
                return Err(biz(source_changed(consumer)));
            }
            for module in ws_releases(consumer) {
                assert_production_module_enabled_pg(connection, &company_id, module).await?;
            }
            PgWsBackend
                .require_purchases_on(
                    connection,
                    &catalogue,
                    &company_id,
                    consumer,
                    WsPurpose::SettleExisting,
                    TimestampMillis::new(millis_now()),
                )
                .await
                .map_err(biz)?;
            Ok(())
        })
    }

    fn abandon(&self, started: &ProjectJobStarted) {
        let keys: Vec<String> = started
            .state
            .get("boundary_keys")
            .and_then(Value::as_array)
            .map(|keys| {
                keys.iter()
                    .filter_map(|key| key.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        discard_boundaries(&self.live, &keys);
    }
}


struct FinancePort;

impl LifecycleFinanceFlushPort<LifecycleError> for FinancePort {
    fn flush<'a>(
        &'a self,
        connection: &'a mut PgConnection,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move {
            erpx_finance_server::public::finance_deferred_effects::flush_finance_deferred_effects(
                connection,
            )
            .await?;
            Ok(())
        })
    }
}

const PEOPLE_ORG_DRAFTS_OWNER_INVALID: &str = "PEOPLE_ORG_DRAFTS_OWNER_INVALID";

fn org_drafts_owner(raw: Option<&str>) -> Result<bool, &'static str> {
    match raw {
        None | Some("typescript") => Ok(false),
        Some("rust") => Ok(true),
        Some(_) => Err(PEOPLE_ORG_DRAFTS_OWNER_INVALID),
    }
}

fn org_drafts_owner_from_env() -> Result<bool, &'static str> {
    match std::env::var("ERPX_PEOPLE_ORG_DRAFTS_OWNER") {
        Ok(value) => org_drafts_owner(Some(&value)),
        Err(std::env::VarError::NotUnicode(_)) => Err(PEOPLE_ORG_DRAFTS_OWNER_INVALID),
        Err(std::env::VarError::NotPresent) => org_drafts_owner(None),
    }
}

struct OrgDraftsPort {
    finance: Arc<dyn LifecycleFinanceFlushPort<LifecycleError>>,
}

impl LifecycleOrgDraftsPort for OrgDraftsPort {
    fn drain<'a>(
        &'a self,
        pool: DatabasePool,
        now: i64,
    ) -> Pin<Box<dyn Future<Output = Result<u32, BusinessError>> + Send + 'a>> {
        Box::pin(async move {
            match org_drafts_owner_from_env() {
                Ok(true) => {
                    erpx_people_payroll_server::public::native_r3_people_org_drafts::drain_organization_drafts(pool, now, self.finance.clone()).await
                }
                Ok(false) => Ok(0),
                Err(code) => Err(unavailable(
                    code,
                    "The organization draft owner selection is invalid.",
                )),
            }
        })
    }
}

pub fn ports(holding: HoldingId, mode: PackageEnforcementMode) -> Arc<LifecycleDrainPorts> {
    ports_with_control(holding, mode, None)
}

pub fn ports_with_control(
    holding: HoldingId,
    mode: PackageEnforcementMode,
    control: Option<DatabasePool>,
) -> Arc<LifecycleDrainPorts> {
    let finance = Arc::new(FinancePort);
    Arc::new(LifecycleDrainPorts {
        identity: Arc::new(IdentityPort),
        organization: Arc::new(OrganizationPort),
        workflow: Arc::new(WorkflowPort),
        purchase: Arc::new(PurchasePort {
            holding: holding.clone(),
            mode,
            live: std::sync::Mutex::new(std::collections::HashMap::new()),
        }),
        project: Arc::new(ProjectPort {
            holding,
            control,
            live: std::sync::Mutex::new(std::collections::HashMap::new()),
        }),
        finance: finance.clone(),
        org_drafts: Arc::new(OrgDraftsPort { finance }),
    })
}

pub async fn run_once(
    pool: DatabasePool,
    holding: HoldingId,
    now: i64,
) -> Result<u32, BusinessError> {
    run_once_with_control(pool, None, holding, now).await
}

pub async fn run_once_with_control(
    pool: DatabasePool,
    control: Option<DatabasePool>,
    holding: HoldingId,
    now: i64,
) -> Result<u32, BusinessError> {
    let mode = people_enforcement_mode()?;
    let claim_mode = match mode {
        PackageEnforcementMode::Disabled => LifecycleClaimMode::Disabled,
        PackageEnforcementMode::Shadow => LifecycleClaimMode::Shadow,
        PackageEnforcementMode::Enforced => LifecycleClaimMode::Enforced,
    };
    drain_people_lifecycle(pool, now, claim_mode, ports_with_control(holding, mode, control))
        .await
}

#[derive(Deserialize)]
struct DatabaseManifest {
    version: u8,
    databases: BTreeMap<String, String>,
    slots: Vec<DatabaseManifestSlot>,
}

#[derive(Deserialize)]
struct DatabaseManifestSlot {
    id: String,
    write: String,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn holding_url<'a>(manifest: &'a DatabaseManifest, holding: &str) -> Result<&'a str, &'static str> {
    let mut slots = manifest
        .slots
        .iter()
        .filter(|slot| slot.id == holding);
    let slot = slots
        .next()
        .ok_or("PEOPLE_LIFECYCLE_HOLDING_NOT_FOUND")?;
    if slots.next().is_some() {
        return Err("PEOPLE_LIFECYCLE_AMBIGUOUS");
    }
    manifest
        .databases
        .get(&slot.write)
        .map(String::as_str)
        .ok_or("PEOPLE_LIFECYCLE_DATABASE_NOT_CONFIGURED")
}

async fn open_pool(url: &str) -> Result<DatabasePool, &'static str> {
    let config =
        DatabaseConfig::from_url(url).map_err(|_| "PEOPLE_LIFECYCLE_DATABASE_INVALID")?;
    connect_pool(
        &config,
        PoolLimits {
            max_connections: 1,
            acquire_timeout: Duration::from_secs(5),
        },
    )
    .await
    .map_err(|_| "PEOPLE_LIFECYCLE_DATABASE_UNAVAILABLE")
}

async fn open_control(
    manifest: &DatabaseManifest,
) -> Result<Option<DatabasePool>, &'static str> {
    match manifest.databases.get("CONTROL_DB") {
        Some(control_url) => open_pool(control_url).await.map(Some),
        None => Ok(None),
    }
}

pub async fn run_once_file(path: &Path, holding: &str) -> Result<String, &'static str> {
    let document =
        std::fs::read_to_string(path).map_err(|_| "PEOPLE_LIFECYCLE_MANIFEST_UNREADABLE")?;
    let manifest: DatabaseManifest =
        serde_json::from_str(&document).map_err(|_| "PEOPLE_LIFECYCLE_MANIFEST_INVALID")?;
    if manifest.version != 1 {
        return Err("PEOPLE_LIFECYCLE_MANIFEST_VERSION");
    }
    let url = holding_url(&manifest, holding)?;
    let holding_id = HoldingId::new(holding).map_err(|_| "PEOPLE_LIFECYCLE_HOLDING_INVALID")?;
    let config =
        DatabaseConfig::from_url(url).map_err(|_| "PEOPLE_LIFECYCLE_DATABASE_INVALID")?;
    let pool = connect_pool(
        &config,
        PoolLimits {
            max_connections: 1,
            acquire_timeout: Duration::from_secs(5),
        },
    )
    .await
    .map_err(|_| "PEOPLE_LIFECYCLE_DATABASE_UNAVAILABLE")?;
    let control = match open_control(&manifest).await {
        Ok(control) => control,
        Err(code) => {
            pool.close().await;
            return Err(code);
        }
    };
    let result =
        run_once_with_control(pool.clone(), control.clone(), holding_id.clone(), now()).await;
    pool.close().await;
    if let Some(control) = control {
        control.close().await;
    }
    match result {
        Ok(processed) => Ok(serde_json::json!({
            "holdings": [{
                "holdingId": holding_id.as_str(),
                "processed": processed,
            }]
        })
        .to_string()),
        Err(error) => Err(error.code),
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_consumer_maps_fixed_consumers_only() {
        assert!(matches!(consumer_of("projects"), Some(WsConsumer::Projects)));
        assert!(matches!(consumer_of("learn"), Some(WsConsumer::Learn)));
        assert!(matches!(consumer_of("other"), None));
        assert!(matches!(consumer_of(""), None));
    }

    #[test]
    fn project_source_changed_codes_follow_consumer() {
        assert_eq!(
            source_changed(WsConsumer::Projects).code,
            "PROJECT_WORKER_SOURCE_CHANGED"
        );
        assert_eq!(
            source_changed(WsConsumer::Learn).code,
            "LEARNING_WORKER_SOURCE_CHANGED"
        );
        assert!(matches!(
            source_changed(WsConsumer::Projects).kind,
            FailureKind::Conflict
        ));
    }

    #[test]
    fn account_updated_at_is_preserved_or_retries() {
        let mut object = serde_json::Map::new();
        object.insert("id".to_owned(), Value::String("user-1".to_owned()));
        object.insert("updatedAt".to_owned(), Value::Null);
        let account = account_with_updated_at(Value::Object(object), Some(42)).unwrap();
        assert_eq!(account["updatedAt"].as_i64(), Some(42));
        assert_eq!(account["id"].as_str(), Some("user-1"));
        let err = account_with_updated_at(Value::Object(serde_json::Map::new()), None).unwrap_err();
        let PgTransactionError::Business(err) = err else {
            panic!("expected a business error");
        };
        assert_eq!(err.code, "LIFECYCLE_RETRY_REQUIRED");
    }

    #[tokio::test]
    async fn control_pool_absent_is_off_and_invalid_is_configured_failure() {
        let absent: DatabaseManifest =
            serde_json::from_str(r#"{"version":1,"databases":{},"slots":[]}"#).unwrap();
        assert!(matches!(open_control(&absent).await, Ok(None)));
        let invalid: DatabaseManifest = serde_json::from_str(
            r#"{"version":1,"databases":{"CONTROL_DB":"not-a-url"},"slots":[]}"#,
        )
        .unwrap();
        assert!(matches!(
            open_control(&invalid).await,
            Err("PEOPLE_LIFECYCLE_DATABASE_INVALID")
        ));
    }

    #[test]
    fn org_drafts_owner_selection_defaults_to_typescript() {
        assert_eq!(super::org_drafts_owner(None), Ok(false));
        assert_eq!(super::org_drafts_owner(Some("typescript")), Ok(false));
        assert_eq!(super::org_drafts_owner(Some("rust")), Ok(true));
        assert_eq!(
            super::org_drafts_owner(Some("")),
            Err(super::PEOPLE_ORG_DRAFTS_OWNER_INVALID)
        );
        assert_eq!(
            super::org_drafts_owner(Some("native")),
            Err(super::PEOPLE_ORG_DRAFTS_OWNER_INVALID)
        );
        assert_eq!(
            super::PEOPLE_ORG_DRAFTS_OWNER_INVALID,
            "PEOPLE_ORG_DRAFTS_OWNER_INVALID"
        );
    }

    fn test_boundary(key: &str, company: &str) -> PurchaseCommandBoundary {
        PurchaseCommandBoundary::new(
            PackageEnforcementMode::Shadow,
            key.to_owned(),
            PurchaseCommandScope {
                company_id: CompanyId::new(company).unwrap(),
                capability: "people.lifecycle".to_owned(),
                purpose: CapabilityPurpose::NewWork,
            },
        )
        .unwrap()
        .unwrap()
    }

    #[test]
    fn purchase_abandon_evicts_only_its_own_key() {
        let port = PurchasePort {
            holding: HoldingId::new("holding-a").unwrap(),
            mode: PackageEnforcementMode::Shadow,
            live: std::sync::Mutex::new(std::collections::HashMap::from([
                (
                    "people-lifecycle-job:aaa".to_owned(),
                    test_boundary("people-lifecycle-job:aaa", "company-a"),
                ),
                (
                    "people-lifecycle-job:bbb".to_owned(),
                    test_boundary("people-lifecycle-job:bbb", "company-b"),
                ),
            ])),
        };
        port.abandon(&PurchaseStarted {
            boundary_key: "people-lifecycle-job:aaa".to_owned(),
            state: serde_json::json!({"company_id": "company-a", "purpose": "new-work"}),
        });
        let live = port.live.lock().unwrap();
        assert!(!live.contains_key("people-lifecycle-job:aaa"));
        assert!(live.contains_key("people-lifecycle-job:bbb"));
    }

    #[test]
    fn purchase_abandon_with_null_state_keeps_entries() {
        let port = PurchasePort {
            holding: HoldingId::new("holding-a").unwrap(),
            mode: PackageEnforcementMode::Shadow,
            live: std::sync::Mutex::new(std::collections::HashMap::from([(
                "people-lifecycle-job:bbb".to_owned(),
                test_boundary("people-lifecycle-job:bbb", "company-b"),
            )])),
        };
        port.abandon(&PurchaseStarted {
            boundary_key: "people-lifecycle-job:bbb".to_owned(),
            state: Value::Null,
        });
        assert!(port.live.lock().unwrap().contains_key("people-lifecycle-job:bbb"));
    }

    #[test]
    fn project_abandon_evicts_only_listed_keys() {
        let port = ProjectPort {
            holding: HoldingId::new("holding-a").unwrap(),
            control: None,
            live: std::sync::Mutex::new(std::collections::HashMap::from([
                ("unit-a:0".to_owned(), test_boundary("unit-a:0", "company-a")),
                ("unit-a:1".to_owned(), test_boundary("unit-a:1", "company-a")),
                ("unit-b:0".to_owned(), test_boundary("unit-b:0", "company-b")),
            ])),
        };
        port.abandon(&ProjectJobStarted {
            state: serde_json::json!({
                "company_id": "company-a",
                "boundary_keys": ["unit-a:0", "unit-a:1", "unit-a:2"],
            }),
        });
        let live = port.live.lock().unwrap();
        assert!(!live.contains_key("unit-a:0"));
        assert!(!live.contains_key("unit-a:1"));
        assert!(live.contains_key("unit-b:0"));
        assert_eq!(live.len(), 1);
    }
}
