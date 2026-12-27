use crate::adapters::native_command_sql::statement as command_statement;
use crate::adapters::native_lock_sql::lock_statement;
use crate::adapters::native_read_sql::read_statement;
use crate::application::people_lifecycle_drain::{
    ClaimedCase, LifecycleClaimMode, LifecycleDrainFailure, LifecycleDrainOutcome,
    LifecycleDrainRepository, LifecycleFuture, LifecycleIdentityPort, LifecycleOrganizationPort,
    LifecycleWorkflowPort, ProjectWorkerTarget, drain_once, retry_code,
};
use crate::domain::people_lifecycle_jobs::{
    LifecycleCase, LifecycleDefinition, LifecycleEngagement, LifecyclePay, LifecyclePolicy,
    LifecyclePriorPolicy, LifecyclePosition, bool_field, text_field,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

pub type LifecycleError = PgTransactionError<BusinessError>;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LIFECYCLE_RETRY_REQUIRED",
        "The people lifecycle drain transaction could not start.",
    )
}

fn persistence(code: &'static str) -> LifecycleError {
    PersistenceError::new(code).into()
}

fn claim_prime(has_target: bool, mode: LifecycleClaimMode) -> bool {
    mode != LifecycleClaimMode::Disabled && !has_target
}

#[derive(Clone, Debug)]
pub struct PurchaseStarted {
    pub boundary_key: String,
    pub state: Value,
}

#[derive(Clone, Debug)]
pub struct ProjectJobStarted {
    pub state: Value,
}

pub trait LifecyclePurchasePort<E>: Send + Sync {
    fn holding_locks<'a>(
        &'a self,
        connection: &'a mut PgConnection,
    ) -> LifecycleFuture<'a, (), E>;
    fn company_locks<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
    ) -> LifecycleFuture<'a, (), E>;
    fn check_and_prime<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        case_id: &'a str,
        outgoing: bool,
    ) -> LifecycleFuture<'a, PurchaseStarted, E>;
    fn finish_boundary<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        started: &'a PurchaseStarted,
    ) -> LifecycleFuture<'a, (), E>;
    fn abandon(&self, started: &PurchaseStarted) {}
}

pub trait LifecycleProjectWorkerPort<E>: Send + Sync {
    fn target<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        now: i64,
    ) -> LifecycleFuture<'a, Option<ProjectWorkerTarget>, E>;
    fn source_locks<'a>(
        &'a self,
        connection: &'a mut PgConnection,
    ) -> LifecycleFuture<'a, (), E>;
    fn prepare<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        target: &'a ProjectWorkerTarget,
    ) -> LifecycleFuture<'a, ProjectJobStarted, E>;
    fn finish<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        started: &'a ProjectJobStarted,
    ) -> LifecycleFuture<'a, (), E>;
    fn abandon(&self, started: &ProjectJobStarted) {}
}

pub trait LifecycleFinanceFlushPort<E>: Send + Sync {
    fn flush<'a>(&'a self, connection: &'a mut PgConnection) -> LifecycleFuture<'a, (), E>;
}

pub trait LifecycleOrgDraftsPort: Send + Sync {
    fn drain<'a>(
        &'a self,
        pool: DatabasePool,
        now: i64,
    ) -> Pin<Box<dyn Future<Output = Result<u32, BusinessError>> + Send + 'a>>;
}

pub struct LifecycleDrainPorts {
    pub identity: Arc<dyn LifecycleIdentityPort<LifecycleError>>,
    pub organization: Arc<dyn LifecycleOrganizationPort<LifecycleError>>,
    pub workflow: Arc<dyn LifecycleWorkflowPort<LifecycleError>>,
    pub purchase: Arc<dyn LifecyclePurchasePort<LifecycleError>>,
    pub project: Arc<dyn LifecycleProjectWorkerPort<LifecycleError>>,
    pub finance: Arc<dyn LifecycleFinanceFlushPort<LifecycleError>>,
    pub org_drafts: Arc<dyn LifecycleOrgDraftsPort>,
}

#[derive(Clone, Debug)]
enum Bind {
    Text(String),
    Int(i64),
    OptText(Option<String>),
}

fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut index = 0usize;
    let mut chars = sql.chars().peekable();
    while let Some(c) = chars.next() {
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

fn bind_all<'q>(
    mut query: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    binds: &[Bind],
) -> sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments> {
    for bind in binds {
        query = match bind {
            Bind::Text(text) => query.bind(text.clone()),
            Bind::Int(value) => query.bind(*value),
            Bind::OptText(value) => query.bind(value.clone()),
        };
    }
    query
}

async fn exec(
    connection: &mut PgConnection,
    sql: &str,
    binds: &[Bind],
) -> Result<u64, LifecycleError> {
    let result = bind_all(sqlx::query(AssertSqlSafe(numbered(sql))), binds)
        .execute(&mut *connection)
        .await?;
    Ok(result.rows_affected())
}

async fn fetch_all(
    connection: &mut PgConnection,
    sql: &str,
    binds: &[Bind],
) -> Result<Vec<sqlx::postgres::PgRow>, LifecycleError> {
    let rows = bind_all(sqlx::query(AssertSqlSafe(numbered(sql))), binds)
        .fetch_all(&mut *connection)
        .await?;
    Ok(rows)
}

async fn fetch_one(
    connection: &mut PgConnection,
    sql: &str,
    binds: &[Bind],
) -> Result<Option<sqlx::postgres::PgRow>, LifecycleError> {
    let row = bind_all(sqlx::query(AssertSqlSafe(numbered(sql))), binds)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(row)
}

fn command_sql(kind: &str) -> Result<&'static str, LifecycleError> {
    command_statement(kind)
        .map(|statement| statement.sql)
        .ok_or_else(|| persistence("LIFECYCLE_STATEMENT_UNAVAILABLE"))
}

fn lock_sql(kind: &str) -> Result<&'static str, LifecycleError> {
    lock_statement(kind)
        .map(|statement| statement.sql)
        .ok_or_else(|| persistence("LIFECYCLE_STATEMENT_UNAVAILABLE"))
}

fn read_sql(kind: &str) -> Result<&'static str, LifecycleError> {
    read_statement(kind)
        .map(|statement| statement.sql)
        .ok_or_else(|| persistence("LIFECYCLE_STATEMENT_UNAVAILABLE"))
}

fn text(row: &sqlx::postgres::PgRow, column: &str) -> String {
    row.try_get::<String, _>(column).unwrap_or_default()
}

fn opt_text(row: &sqlx::postgres::PgRow, column: &str) -> Option<String> {
    if let Ok(value) = row.try_get::<Option<String>, _>(column) {
        return value;
    }
    if let Ok(value) = row.try_get::<Option<Value>, _>(column) {
        return value.and_then(|v| v.as_str().map(str::to_owned));
    }
    None
}

fn int_value(row: &sqlx::postgres::PgRow, column: &str) -> i64 {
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

fn json_value(row: &sqlx::postgres::PgRow, column: &str) -> Option<Value> {
    if let Ok(value) = row.try_get::<Option<Value>, _>(column) {
        return value;
    }
    if let Ok(value) = row.try_get::<Option<String>, _>(column) {
        return value.and_then(|text| serde_json::from_str(&text).ok());
    }
    None
}

fn case_definition(case: &Value) -> LifecycleDefinition {
    let object = case.as_object();
    let get = |key: &str| object.and_then(|o| o.get(key));
    LifecycleDefinition {
        position_id: text_field(get("positionId")),
        manager_person_id: text_field(get("managerPersonId")),
        accept_recommended_pay: bool_field(get("acceptRecommendedPay")),
        accept_recommended_leave: bool_field(get("acceptRecommendedLeave")),
        timezone: text_field(get("timezone")).unwrap_or_default(),
        reason: text_field(get("reason")).unwrap_or_default(),
        last_working_date: text_field(get("lastWorkingDate")),
    }
}

fn case_row(row: &sqlx::postgres::PgRow) -> LifecycleCase {
    let definition = json_value(row, "definition").unwrap_or(Value::Null);
    LifecycleCase {
        id: text(row, "id"),
        company_id: text(row, "company_id"),
        person_id: text(row, "person_id"),
        engagement_id: text(row, "engagement_id"),
        kind: text(row, "kind"),
        workflow: opt_text(row, "workflow"),
        version: int_value(row, "version"),
        effective_at: int_value(row, "effective_at"),
        created_by: text(row, "created_by"),
        authorizing_assignment_id: opt_text(row, "authorizing_assignment_id"),
        definition: case_definition(&definition),
        review_snapshot: json_value(row, "review_snapshot"),
    }
}

fn engagement_row(row: &sqlx::postgres::PgRow) -> LifecycleEngagement {
    LifecycleEngagement {
        status: text(row, "status"),
        version: int_value(row, "version"),
        position_id: opt_text(row, "position_id"),
        branch_id: opt_text(row, "branch_id"),
        department_id: opt_text(row, "department_id"),
        level_id: opt_text(row, "level_id"),
        manager_person_id: opt_text(row, "manager_person_id"),
        currency: text(row, "currency"),
        job_title: opt_text(row, "job_title"),
        start_date: opt_text(row, "start_date"),
        end_date: opt_text(row, "end_date"),
    }
}

pub struct PgLifecycleRepository<'a> {
    connection: &'a mut PgConnection,
    ports: &'a LifecycleDrainPorts,
    target: Option<ProjectWorkerTarget>,
    source_image: Option<Option<String>>,
    queued_authority: Option<String>,
    purchase_started: Option<PurchaseStarted>,
    project_started: Option<ProjectJobStarted>,
}

impl<'a> PgLifecycleRepository<'a> {
    pub fn new(
        connection: &'a mut PgConnection,
        ports: &'a LifecycleDrainPorts,
        target: Option<ProjectWorkerTarget>,
    ) -> Self {
        Self {
            connection,
            ports,
            target,
            source_image: None,
            queued_authority: None,
            purchase_started: None,
            project_started: None,
        }
    }

    fn ready(&self) -> Result<(), LifecycleError> {
        if !self.connection.is_in_transaction() {
            return Err(persistence("LIFECYCLE_TRANSACTION_REQUIRED"));
        }
        Ok(())
    }

    pub fn purchase_started(&self) -> Option<&PurchaseStarted> {
        self.purchase_started.as_ref()
    }

    pub fn project_started(&self) -> Option<&ProjectJobStarted> {
        self.project_started.as_ref()
    }

    pub fn queued_authority(&self) -> Option<&str> {
        self.queued_authority.as_deref()
    }

    pub fn source_image(&self) -> Option<Option<&str>> {
        self.source_image
            .as_ref()
            .map(|image| image.as_deref())
    }

    async fn prepare_project(&mut self) -> Result<(), LifecycleError> {
        if let Some(target) = self.target.clone() {
            if self.project_started.is_none() {
                let started = self
                    .ports
                    .project
                    .prepare(&mut *self.connection, &target)
                    .await?;
                self.project_started = Some(started);
            }
        }
        Ok(())
    }
}

impl LifecycleDrainRepository for PgLifecycleRepository<'_> {
    type Error = LifecycleError;

    fn claim<'a>(
        &'a mut self,
        now: i64,
        mode: LifecycleClaimMode,
    ) -> LifecycleFuture<'a, Option<ClaimedCase>, Self::Error> {
        Box::pin(async move {
            self.ready()?;
            let try_sql = lock_sql("pp_lock_lifecycle_worker_try")?;
            let rows = fetch_all(self.connection, try_sql, &[]).await?;
            let available = rows
                .first()
                .and_then(|row| row.try_get::<bool, _>("available").ok())
                .unwrap_or(false);
            if !available {
                return Ok(None);
            }
            let (kind, binds): (&str, Vec<Bind>) = if let Some(target) = &self.target {
                (
                    "pp_lock_lifecycle_case_claim",
                    vec![
                        Bind::Text(target.case_id.clone()),
                        Bind::Text(target.company_id.clone()),
                        Bind::Int(now),
                        Bind::Int(now),
                    ],
                )
            } else if mode == LifecycleClaimMode::Enforced {
                (
                    "pp_lock_lifecycle_job_claim_enforced",
                    vec![Bind::Int(now), Bind::Int(now)],
                )
            } else {
                (
                    "pp_lock_lifecycle_job_claim_open",
                    vec![Bind::Int(now), Bind::Int(now)],
                )
            };
            let sql = lock_sql(kind)?;
            let Some(row) = fetch_one(self.connection, sql, &binds).await? else {
                return Ok(None);
            };
            let case = case_row(&row);
            let authorizing = case.authorizing_assignment_id.clone();
            if claim_prime(self.target.is_some(), mode) {
                let image_sql = read_sql("people_payroll_rd_lifecycle_case_source_image")?;
                let image_rows = fetch_all(
                    self.connection,
                    image_sql,
                    &[Bind::Text(case.id.clone())],
                )
                .await?;
                self.source_image = Some(
                    image_rows
                        .first()
                        .and_then(|r| r.try_get::<Option<String>, _>("image").ok())
                        .unwrap_or(None),
                );
                if case.placement() {
                    self.queued_authority = authorizing.clone();
                }
                let started = self
                    .ports
                    .purchase
                    .check_and_prime(
                        &mut *self.connection,
                        &case.company_id,
                        &case.id,
                        case.outgoing(),
                    )
                    .await?;
                self.purchase_started = Some(started);
            }
            Ok(Some(ClaimedCase {
                case,
                authorizing_assignment_id: authorizing,
            }))
        })
    }

    fn read_people_status<'a>(
        &'a mut self,
        person_id: &'a str,
        company_id: &'a str,
    ) -> LifecycleFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move {
            self.ready()?;
            self.prepare_project().await?;
            let sql = lock_sql("pp_lock_lifecycle_person_row")?;
            let row = fetch_one(
                self.connection,
                sql,
                &[Bind::Text(person_id.to_owned()), Bind::Text(company_id.to_owned())],
            )
            .await?;
            Ok(row.map(|r| text(&r, "status")))
        })
    }

    fn read_engagement<'a>(
        &'a mut self,
        engagement_id: &'a str,
        person_id: &'a str,
        company_id: &'a str,
    ) -> LifecycleFuture<'a, Option<LifecycleEngagement>, Self::Error> {
        Box::pin(async move {
            self.ready()?;
            let sql = lock_sql("pp_lock_lifecycle_engagement_row")?;
            let row = fetch_one(
                self.connection,
                sql,
                &[
                    Bind::Text(engagement_id.to_owned()),
                    Bind::Text(person_id.to_owned()),
                    Bind::Text(company_id.to_owned()),
                ],
            )
            .await?;
            Ok(row.map(|r| engagement_row(&r)))
        })
    }

    fn identity_revoke_assignments<'a>(
        &'a mut self,
        company_id: &'a str,
        person_id: &'a str,
        effective_at: i64,
    ) -> LifecycleFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready()?;
            self.ports
                .identity
                .revoke_assignments(&mut *self.connection, company_id, person_id, effective_at)
                .await
        })
    }

    fn identity_clear_contexts<'a>(
        &'a mut self,
        company_id: &'a str,
        person_id: &'a str,
    ) -> LifecycleFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready()?;
            self.ports
                .identity
                .clear_active_contexts(&mut *self.connection, company_id, person_id)
                .await
        })
    }

    fn end_engagement<'a>(
        &'a mut self,
        engagement_id: &'a str,
        ended: bool,
        last_working_date: Option<&'a str>,
        now: i64,
    ) -> LifecycleFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready()?;
            let sql = command_sql("pp_people_lifecycle_jobs_stmt_1")?;
            exec(
                self.connection,
                sql,
                &[
                    Bind::Text(engagement_id.to_owned()),
                    Bind::Text(if ended { "ended" } else { "suspended" }.to_owned()),
                    Bind::OptText(last_working_date.map(str::to_owned)),
                    Bind::Int(now),
                ],
            )
            .await?;
            Ok(())
        })
    }

    fn deactivate_employee<'a>(
        &'a mut self,
        company_id: &'a str,
        person_id: &'a str,
    ) -> LifecycleFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready()?;
            let sql = command_sql("pp_operations_people_lifecycle_worker_effects_stmt_1")?;
            exec(
                self.connection,
                sql,
                &[Bind::Text(company_id.to_owned()), Bind::Text(person_id.to_owned())],
            )
            .await?;
            Ok(())
        })
    }

    fn case_active<'a>(
        &'a mut self,
        case_id: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.ready()?;
            let sql = read_sql("people_payroll_rd_lifecycle_case_active")?;
            let rows = fetch_all(
                self.connection,
                sql,
                &[Bind::Text(case_id.to_owned()), Bind::Int(now)],
            )
            .await?;
            Ok(rows
                .first()
                .and_then(|r| r.try_get::<bool, _>("ok").ok())
                .unwrap_or(false))
        })
    }

    fn authority_valid<'a>(
        &'a mut self,
        authorizing_assignment_id: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.ready()?;
            self.ports
                .identity
                .authority_valid(
                    &mut *self.connection,
                    authorizing_assignment_id,
                    now,
                )
                .await
        })
    }

    fn saved_snapshot<'a>(
        &'a mut self,
        case_id: &'a str,
    ) -> LifecycleFuture<'a, Option<Value>, Self::Error> {
        Box::pin(async move {
            self.ready()?;
            let sql = read_sql("people_payroll_rd_lifecycle_job_saved")?;
            let rows = fetch_all(
                self.connection,
                sql,
                &[Bind::Text(case_id.to_owned())],
            )
            .await?;
            Ok(rows.first().and_then(|r| json_value(r, "review_snapshot")))
        })
    }

    fn read_position<'a>(
        &'a mut self,
        company_id: &'a str,
        position_id: Option<&'a str>,
    ) -> LifecycleFuture<'a, Option<LifecyclePosition>, Self::Error> {
        Box::pin(async move {
            self.ready()?;
            self.ports
                .organization
                .read_position(&mut *self.connection, company_id, position_id)
                .await
        })
    }

    fn manager_eligible<'a>(
        &'a mut self,
        manager: &'a str,
        company_id: &'a str,
        level_id: &'a str,
    ) -> LifecycleFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.ready()?;
            self.ports
                .organization
                .manager_eligible(&mut *self.connection, manager, company_id, level_id)
                .await
        })
    }

    fn identity_revoke_case_assignments<'a>(
        &'a mut self,
        company_id: &'a str,
        person_id: &'a str,
        effective_at: i64,
        case_id: &'a str,
    ) -> LifecycleFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready()?;
            self.ports
                .identity
                .revoke_case_assignments(
                    &mut *self.connection,
                    company_id,
                    person_id,
                    effective_at,
                    case_id,
                )
                .await
        })
    }

    fn identity_revoke_cutoff<'a>(
        &'a mut self,
        company_id: &'a str,
        person_id: &'a str,
        effective_at: i64,
        case_id: &'a str,
    ) -> LifecycleFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready()?;
            self.ports
                .identity
                .revoke_cutoff(
                    &mut *self.connection,
                    company_id,
                    person_id,
                    effective_at,
                    case_id,
                )
                .await
        })
    }

    fn restore_access_cutoffs<'a>(
        &'a mut self,
        company_id: &'a str,
        person_id: &'a str,
        effective_at: i64,
    ) -> LifecycleFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready()?;
            let sql = command_sql("pp_people_lifecycle_jobs_stmt_2")?;
            exec(
                self.connection,
                sql,
                &[
                    Bind::Text(company_id.to_owned()),
                    Bind::Text(person_id.to_owned()),
                    Bind::Int(effective_at),
                ],
            )
            .await?;
            Ok(())
        })
    }

    fn end_applied_packages<'a>(
        &'a mut self,
        company_id: &'a str,
        person_id: &'a str,
        effective_at: i64,
    ) -> LifecycleFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready()?;
            let sql = command_sql("pp_people_lifecycle_jobs_stmt_3")?;
            exec(
                self.connection,
                sql,
                &[
                    Bind::Text(company_id.to_owned()),
                    Bind::Text(person_id.to_owned()),
                    Bind::Int(effective_at),
                ],
            )
            .await?;
            Ok(())
        })
    }

    fn stage_applied_package<'a>(
        &'a mut self,
        case_id: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready()?;
            let sql = command_sql("pp_identity_applied_package_effects_stmt_1")?;
            exec(
                self.connection,
                sql,
                &[Bind::Text(case_id.to_owned()), Bind::Int(now)],
            )
            .await?;
            Ok(())
        })
    }

    fn complete_case_early<'a>(
        &'a mut self,
        case_id: &'a str,
    ) -> LifecycleFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready()?;
            let sql = command_sql("pp_people_lifecycle_jobs_stmt_4")?;
            exec(self.connection, sql, &[Bind::Text(case_id.to_owned())]).await?;
            Ok(())
        })
    }

    fn set_payroll_date<'a>(
        &'a mut self,
        date: &'a str,
    ) -> LifecycleFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready()?;
            let sql = read_sql("people_payroll_rd_lifecycle_payroll_date")?;
            exec(self.connection, sql, &[Bind::Text(date.to_owned())]).await?;
            Ok(())
        })
    }

    fn local_date<'a>(
        &'a mut self,
        effective_at: i64,
        timezone: &'a str,
    ) -> LifecycleFuture<'a, String, Self::Error> {
        Box::pin(async move {
            self.ready()?;
            let date: String = sqlx::query_scalar(
                "SELECT to_char(to_timestamp($1::double precision / 1000.0) AT TIME ZONE $2, 'YYYY-MM-DD')",
            )
            .bind(effective_at as f64)
            .bind(timezone)
            .fetch_one(&mut *self.connection)
            .await?;
            Ok(date)
        })
    }

    fn apply_engagement_placement<'a>(
        &'a mut self,
        engagement_id: &'a str,
        position_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        level_id: &'a str,
        manager: Option<&'a str>,
        title: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready()?;
            let sql = command_sql("pp_people_lifecycle_jobs_stmt_5")?;
            exec(
                self.connection,
                sql,
                &[
                    Bind::Text(engagement_id.to_owned()),
                    Bind::Text(position_id.to_owned()),
                    Bind::OptText(branch_id.map(str::to_owned)),
                    Bind::OptText(department_id.map(str::to_owned)),
                    Bind::Text(level_id.to_owned()),
                    Bind::OptText(manager.map(str::to_owned)),
                    Bind::Text(title.to_owned()),
                    Bind::Int(now),
                ],
            )
            .await?;
            Ok(())
        })
    }

    fn read_pay<'a>(
        &'a mut self,
        company_id: &'a str,
        position_id: &'a str,
    ) -> LifecycleFuture<'a, Option<LifecyclePay>, Self::Error> {
        Box::pin(async move {
            self.ready()?;
            self.ports
                .organization
                .read_pay(&mut *self.connection, company_id, position_id)
                .await
        })
    }

    fn compensation_exists<'a>(
        &'a mut self,
        engagement_id: &'a str,
    ) -> LifecycleFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.ready()?;
            let sql = read_sql("people_payroll_rd_lifecycle_compensation_exists")?;
            let rows = fetch_all(
                self.connection,
                sql,
                &[Bind::Text(engagement_id.to_owned())],
            )
            .await?;
            Ok(!rows.is_empty())
        })
    }

    fn set_pay_group<'a>(
        &'a mut self,
        engagement_id: &'a str,
        pay_group_id: &'a str,
    ) -> LifecycleFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready()?;
            let sql = command_sql("pp_people_lifecycle_jobs_stmt_6")?;
            exec(
                self.connection,
                sql,
                &[
                    Bind::Text(engagement_id.to_owned()),
                    Bind::Text(pay_group_id.to_owned()),
                ],
            )
            .await?;
            Ok(())
        })
    }

    fn insert_compensation<'a>(
        &'a mut self,
        id: &'a str,
        engagement_id: &'a str,
        date: &'a str,
        monthly_amount_minor: i64,
        currency: &'a str,
        created_by: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready()?;
            let sql = command_sql("pp_people_lifecycle_jobs_stmt_7")?;
            exec(
                self.connection,
                sql,
                &[
                    Bind::Text(id.to_owned()),
                    Bind::Text(engagement_id.to_owned()),
                    Bind::Text(date.to_owned()),
                    Bind::Int(monthly_amount_minor),
                    Bind::Text(currency.to_owned()),
                    Bind::Text(created_by.to_owned()),
                    Bind::Int(now),
                ],
            )
            .await?;
            Ok(())
        })
    }

    fn read_policy<'a>(
        &'a mut self,
        company_id: &'a str,
        level_id: &'a str,
    ) -> LifecycleFuture<'a, Option<LifecyclePolicy>, Self::Error> {
        Box::pin(async move {
            self.ready()?;
            self.ports
                .organization
                .read_policy(&mut *self.connection, company_id, level_id)
                .await
        })
    }

    fn read_prior_policy<'a>(
        &'a mut self,
        company_id: &'a str,
        engagement_id: &'a str,
        date: &'a str,
    ) -> LifecycleFuture<'a, Option<LifecyclePriorPolicy>, Self::Error> {
        Box::pin(async move {
            self.ready()?;
            let sql = read_sql("people_payroll_rd_lifecycle_prior_policy")?;
            let row = fetch_one(
                self.connection,
                sql,
                &[
                    Bind::Text(company_id.to_owned()),
                    Bind::Text(engagement_id.to_owned()),
                    Bind::Text(date.to_owned()),
                ],
            )
            .await?;
            Ok(row.map(|r| LifecyclePriorPolicy {
                id: text(&r, "id"),
                effective_from: text(&r, "effective_from"),
                effective_to: opt_text(&r, "effective_to"),
                policy_key: text(&r, "policy_key"),
            }))
        })
    }

    fn close_prior_policy<'a>(
        &'a mut self,
        until: &'a str,
        prior_id: &'a str,
    ) -> LifecycleFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready()?;
            let sql = command_sql("pp_people_lifecycle_jobs_stmt_8")?;
            exec(
                self.connection,
                sql,
                &[Bind::Text(until.to_owned()), Bind::Text(prior_id.to_owned())],
            )
            .await?;
            Ok(())
        })
    }

    fn insert_leave_assignment<'a>(
        &'a mut self,
        id: &'a str,
        company_id: &'a str,
        engagement_id: &'a str,
        policy_version_id: &'a str,
        effective: &'a str,
        created_by: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready()?;
            let sql = command_sql("pp_people_lifecycle_jobs_stmt_9")?;
            exec(
                self.connection,
                sql,
                &[
                    Bind::Text(id.to_owned()),
                    Bind::Text(company_id.to_owned()),
                    Bind::Text(engagement_id.to_owned()),
                    Bind::Text(policy_version_id.to_owned()),
                    Bind::Text(effective.to_owned()),
                    Bind::Text(created_by.to_owned()),
                    Bind::Int(now),
                ],
            )
            .await?;
            Ok(())
        })
    }

    fn activate_employee<'a>(
        &'a mut self,
        company_id: &'a str,
        person_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> LifecycleFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready()?;
            let sql = command_sql("pp_operations_people_lifecycle_worker_effects_stmt_2")?;
            exec(
                self.connection,
                sql,
                &[
                    Bind::Text(company_id.to_owned()),
                    Bind::Text(person_id.to_owned()),
                    Bind::OptText(branch_id.map(str::to_owned)),
                    Bind::OptText(department_id.map(str::to_owned)),
                ],
            )
            .await?;
            Ok(())
        })
    }

    fn insert_history<'a>(
        &'a mut self,
        id: &'a str,
        company_id: &'a str,
        engagement_id: &'a str,
        before_json: &'a str,
        after_json: &'a str,
        created_by: &'a str,
        reason: &'a str,
        case_id: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready()?;
            let sql = command_sql("pp_operations_people_lifecycle_worker_effects_stmt_3")?;
            exec(
                self.connection,
                sql,
                &[
                    Bind::Text(id.to_owned()),
                    Bind::Text(company_id.to_owned()),
                    Bind::Text(engagement_id.to_owned()),
                    Bind::Text(before_json.to_owned()),
                    Bind::Text(after_json.to_owned()),
                    Bind::Text(created_by.to_owned()),
                    Bind::Text(reason.to_owned()),
                    Bind::Text(case_id.to_owned()),
                    Bind::Int(now),
                ],
            )
            .await?;
            Ok(())
        })
    }

    fn complete_case<'a>(
        &'a mut self,
        case_id: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready()?;
            let sql = command_sql("pp_people_lifecycle_jobs_stmt_10")?;
            exec(
                self.connection,
                sql,
                &[Bind::Text(case_id.to_owned()), Bind::Int(now)],
            )
            .await?;
            Ok(())
        })
    }

    fn applied_audit_insert<'a>(
        &'a mut self,
        value: &'a str,
        company_id: &'a str,
        case_id: &'a str,
        payload: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready()?;
            self.ports
                .identity
                .applied_audit_insert(
                    &mut *self.connection,
                    value,
                    company_id,
                    case_id,
                    payload,
                    now,
                )
                .await
        })
    }

    fn applied_outbox<'a>(
        &'a mut self,
        value: &'a str,
        actor: &'a str,
        case_id: &'a str,
        version: i64,
        payload: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready()?;
            self.ports
                .workflow
                .applied_outbox(
                    &mut *self.connection,
                    value,
                    actor,
                    case_id,
                    version,
                    payload,
                    now,
                )
                .await
        })
    }

    fn stamp_retry<'a>(
        &'a mut self,
        case_id: &'a str,
        now: i64,
        code: &'a str,
    ) -> LifecycleFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready()?;
            let sql = command_sql("pp_people_lifecycle_jobs_stmt_11")?;
            exec(
                self.connection,
                sql,
                &[
                    Bind::Text(case_id.to_owned()),
                    Bind::Int(now),
                    Bind::Text(code.to_owned()),
                ],
            )
            .await?;
            Ok(())
        })
    }
}

pub struct PgLifecycleDrain {
    pool: DatabasePool,
    ports: Arc<LifecycleDrainPorts>,
}

impl PgLifecycleDrain {
    pub fn new(pool: DatabasePool, ports: Arc<LifecycleDrainPorts>) -> Self {
        Self { pool, ports }
    }

    pub async fn drain(
        &self,
        now: i64,
        mode: LifecycleClaimMode,
    ) -> Result<u32, BusinessError> {
        let mut processed: u32 = 0;
        for _ in 0..50 {
            let current = Arc::new(Mutex::new(None::<String>));
            let cell = current.clone();
            let ports = self.ports.clone();
            let attempt = PgUnitOfWork::new(self.pool.clone())
                .run_once(TransactionOptions::default(), move |connection| {
                    let cell = cell.clone();
                    let ports = ports.clone();
                    Box::pin(async move {
                        let target = ports
                            .project
                            .target(&mut *connection, now)
                            .await?;
                        if target.is_some() {
                            ports.project.source_locks(&mut *connection).await?;
                            let company_id = target
                                .as_ref()
                                .map(|t| t.company_id.clone())
                                .unwrap_or_default();
                            ports
                                .purchase
                                .company_locks(&mut *connection, &company_id)
                                .await?;
                        } else if mode != LifecycleClaimMode::Disabled {
                            ports.purchase.holding_locks(&mut *connection).await?;
                        }
                        let mut repository =
                            PgLifecycleRepository::new(connection, &*ports, target);
                        match drain_once(&mut repository, now, mode).await {
                            Ok(LifecycleDrainOutcome::Empty) => Ok(false),
                            Ok(LifecycleDrainOutcome::Applied { case_id }) => {
                                *cell.lock().unwrap() = Some(case_id.clone());
                                if let Some(started) =
                                    repository.project_started().cloned()
                                {
                                    if let Err(error) = ports
                                        .project
                                        .finish(repository.connection, &started)
                                        .await
                                    {
                                        ports.project.abandon(&started);
                                        return Err(error);
                                    }
                                } else if let Some(started) =
                                    repository.purchase_started().cloned()
                                {
                                    if let Err(error) =
                                        ports.finance.flush(repository.connection).await
                                    {
                                        ports.purchase.abandon(&started);
                                        return Err(error);
                                    }
                                    if let Some(authority) = repository
                                        .queued_authority()
                                        .map(str::to_owned)
                                    {
                                        let valid = match ports
                                            .identity
                                            .authority_valid(
                                                repository.connection,
                                                &authority,
                                                now,
                                            )
                                            .await
                                        {
                                            Ok(valid) => valid,
                                            Err(error) => {
                                                ports.purchase.abandon(&started);
                                                return Err(error);
                                            }
                                        };
                                        if !valid {
                                            ports.purchase.abandon(&started);
                                            return Err(PgTransactionError::Business(
                                                BusinessError::new(
                                                    FailureKind::Conflict,
                                                    "LIFECYCLE_AUTHORITY_CHANGED",
                                                    "The authorizing assignment changed.",
                                                ),
                                            ));
                                        }
                                    }
                                    let image_sql = match read_sql(
                                        "people_payroll_rd_lifecycle_case_source_image",
                                    ) {
                                        Ok(image_sql) => image_sql,
                                        Err(error) => {
                                            ports.purchase.abandon(&started);
                                            return Err(error);
                                        }
                                    };
                                    let rows = match fetch_all(
                                        repository.connection,
                                        image_sql,
                                        &[Bind::Text(case_id.clone())],
                                    )
                                    .await
                                    {
                                        Ok(rows) => rows,
                                        Err(error) => {
                                            ports.purchase.abandon(&started);
                                            return Err(error);
                                        }
                                    };
                                    let current = rows
                                        .first()
                                        .and_then(|r| {
                                            r.try_get::<Option<String>, _>("image").ok()
                                        })
                                        .unwrap_or(None);
                                    let captured = repository
                                        .source_image()
                                        .unwrap_or(None)
                                        .map(str::to_owned);
                                    if captured.is_none() || captured != current {
                                        ports.purchase.abandon(&started);
                                        return Err(PgTransactionError::Business(
                                            BusinessError::new(
                                                FailureKind::Conflict,
                                                "LIFECYCLE_PURCHASE_SOURCE_CHANGED",
                                                "The lifecycle case source changed during the drain.",
                                            ),
                                        ));
                                    }
                                    if let Err(error) = ports
                                        .purchase
                                        .finish_boundary(
                                            repository.connection,
                                            &started,
                                        )
                                        .await
                                    {
                                        ports.purchase.abandon(&started);
                                        return Err(error);
                                    }
                                }
                                Ok(true)
                            }
                            Err(failure) => {
                                *cell.lock().unwrap() =
                                    failure.case_id().map(str::to_owned);
                                if let Some(started) = repository.project_started() {
                                    ports.project.abandon(started);
                                }
                                if let Some(started) = repository.purchase_started() {
                                    ports.purchase.abandon(started);
                                }
                                Err(match failure {
                                    LifecycleDrainFailure::Business { error, .. } => {
                                        PgTransactionError::Business(error)
                                    }
                                    LifecycleDrainFailure::Repository { error, .. } => error,
                                })
                            }
                        }
                    })
                })
                .await;
            match attempt {
                Ok(true) => processed += 1,
                Ok(false) => break,
                Err(error) => {
                    let claimed: Option<String> = current.lock().unwrap().clone();
                    let Some(id) = claimed else {
                        return Err(match error {
                            PgTransactionError::Business(error) => error,
                            PgTransactionError::Persistence(_) => unavailable(),
                        });
                    };
                    let code = match &error {
                        PgTransactionError::Business(error) => {
                            let failure: LifecycleDrainFailure<LifecycleError> =
                                LifecycleDrainFailure::Business {
                                case_id: Some(id.clone()),
                                error: error.clone(),
                            };
                            retry_code(&failure)
                        }
                        PgTransactionError::Persistence(_) => {
                            "LIFECYCLE_RETRY_REQUIRED".to_owned()
                        }
                    };
                    self.stamp_retry(&id, code, now).await?;
                }
            }
        }
        let drafts = self
            .ports
            .org_drafts
            .drain(self.pool.clone(), now)
            .await?;
        Ok(processed + drafts)
    }

    async fn stamp_retry(
        &self,
        case_id: &str,
        code: String,
        now: i64,
    ) -> Result<(), BusinessError> {
        let case_id = case_id.to_owned();
        let ports = self.ports.clone();
        PgUnitOfWork::new(self.pool.clone())
            .run_once(TransactionOptions::default(), move |connection| {
                let case_id = case_id.clone();
                let code = code.clone();
                let ports = ports.clone();
                Box::pin(async move {
                    let mut repository =
                        PgLifecycleRepository::new(connection, &ports, None);
                    repository.stamp_retry(&case_id, now, &code).await
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
    }
}

pub async fn drain_people_lifecycle(
    pool: DatabasePool,
    now: i64,
    mode: LifecycleClaimMode,
    ports: Arc<LifecycleDrainPorts>,
) -> Result<u32, BusinessError> {
    PgLifecycleDrain::new(pool, ports).drain(now, mode).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claim_prime_skips_project_worker_target() {
        assert!(!claim_prime(true, LifecycleClaimMode::Enforced));
        assert!(!claim_prime(true, LifecycleClaimMode::Shadow));
        assert!(!claim_prime(true, LifecycleClaimMode::Disabled));
        assert!(claim_prime(false, LifecycleClaimMode::Enforced));
        assert!(claim_prime(false, LifecycleClaimMode::Shadow));
        assert!(!claim_prime(false, LifecycleClaimMode::Disabled));
    }
}
