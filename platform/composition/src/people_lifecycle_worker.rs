use erpx_commercial_server::public::people_purchase_controls::people_enforcement_mode;
use erpx_commercial_server::public::purchase_command_boundary::{
    PurchaseCommandBoundary, PurchaseCommandScope, lock_company_purchase_read_sources,
    lock_holding_purchase_read_sources,
};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PackageEnforcementMode, current_package_catalogue,
};
use erpx_identity_access_server::public::control_read_plan::plan as identity_plan;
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
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, HoldingId};
use erpx_workflow_server::public::workflow_wave3::{WF_NATIVE_LIFECYCLE_WORKER_OUTBOX, plan as workflow_plan};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgConnection, Row};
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
}

struct ProjectPort;

impl LifecycleProjectWorkerPort<LifecycleError> for ProjectPort {
    fn target<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _now: i64,
    ) -> LifecycleFuture<'a, Option<ProjectWorkerTarget>, LifecycleError> {
        Box::pin(async move { Ok(None) })
    }

    fn source_locks<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move { Ok(()) })
    }

    fn prepare<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _target: &'a ProjectWorkerTarget,
    ) -> LifecycleFuture<'a, ProjectJobStarted, LifecycleError> {
        Box::pin(async move {
            Err(biz(unavailable(
                "LIFECYCLE_RETRY_REQUIRED",
                "The project worker preparation is not bound natively.",
            )))
        })
    }

    fn finish<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _started: &'a ProjectJobStarted,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move { Ok(()) })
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

struct OrgDraftsPort;

impl LifecycleOrgDraftsPort for OrgDraftsPort {
    fn drain<'a>(
        &'a self,
        _pool: DatabasePool,
        _now: i64,
    ) -> Pin<Box<dyn Future<Output = Result<u32, BusinessError>> + Send + 'a>> {
        Box::pin(async move {
            Err(unavailable(
                "ORG_DRAFT_DRAIN_UNAVAILABLE",
                "The organization draft drain is not bound natively.",
            ))
        })
    }
}

pub fn ports(holding: HoldingId, mode: PackageEnforcementMode) -> Arc<LifecycleDrainPorts> {
    Arc::new(LifecycleDrainPorts {
        identity: Arc::new(IdentityPort),
        organization: Arc::new(OrganizationPort),
        workflow: Arc::new(WorkflowPort),
        purchase: Arc::new(PurchasePort {
            holding,
            mode,
            live: std::sync::Mutex::new(std::collections::HashMap::new()),
        }),
        project: Arc::new(ProjectPort),
        finance: Arc::new(FinancePort),
        org_drafts: Arc::new(OrgDraftsPort),
    })
}

pub async fn run_once(
    pool: DatabasePool,
    holding: HoldingId,
    now: i64,
) -> Result<u32, BusinessError> {
    let mode = people_enforcement_mode()?;
    let claim_mode = match mode {
        PackageEnforcementMode::Disabled => LifecycleClaimMode::Disabled,
        PackageEnforcementMode::Shadow => LifecycleClaimMode::Shadow,
        PackageEnforcementMode::Enforced => LifecycleClaimMode::Enforced,
    };
    drain_people_lifecycle(pool, now, claim_mode, ports(holding, mode)).await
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
    let result = run_once(pool.clone(), holding_id.clone(), now()).await;
    pool.close().await;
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
