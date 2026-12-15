//! Production Pg binding for the native staff dispatch (R3, lane r15w35).
//!
//! Implements the foreign WIP `StaffApiPorts` trait
//! (`adapters::staff_api`, read-only reference for this lane) over the
//! Holding pool: filtered `staffPeople` and the `activeStaff` gate run
//! the owners' own registry/planner statements, `staffSettings` and
//! `companyAuthority` delegate to operations `PgPeopleCorePorts`, the
//! notification-read legacy branch delegates to collaboration
//! `staff_facts`, and the approvals queue/beta lookup delegate to the
//! workflow Pg ports. Every returned payload passes
//! `canonical_staff_data` (`domain::native_r3_staff`), the retained
//! `canonicalDestinationLinks({data})` decoration, exactly once.
//!
//! Three ports cannot be bound from the trait's `StaffApiActor`
//! (`company_id`, `user_id`, `beta` only) and fail closed until the
//! lead supplies the composition seams below or extends the actor:
//! the notifications list executor (TS-only orchestration), the Field
//! state loopback (needs the full work context and request), and the
//! assignment-bound authority facts (`assignmentId` is not on the
//! actor). The approvals reroute mirrors the workflow backend's
//! retained unavailable until its lane B ledger unit lands.

use crate::adapters::staff_api::{RerouteInput, StaffApiActor, StaffApiFuture, StaffApiPorts};
use crate::domain::native_r3_staff::{active_staff_gate, canonical_staff_data, staff_people_binds};
use erpx_collaboration_server::public::staff_facts::{
    mark_staff_notification_read, staff_notification_native_owned,
};
use erpx_identity_access_server::public::control_read_plan::plan;
use erpx_operations_server::public::native_operations_read::{read_statement, RD_STAFF_PEOPLE};
use erpx_operations_server::public::native_operations_read_exec::sql_with_dollar_binds;
use erpx_operations_server::public::native_people_core_ports::{
    staff_settings_object, AuthorityRoles, PgPeopleCorePorts, DEFAULT_AUTHORITY_PERMISSION,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::staff_approvals::staff_queue_payload;
use erpx_workflow_server::public::staff_approvals_postgres::{
    staff_approval_queue_rows, staff_reroute_instance,
};
use serde_json::Value;
use sqlx::Row;
use std::{
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

/// Identity-access planner kind for the active-staff read. The kind
/// constant itself is not re-exported publicly; `plan()` validates the
/// kind and its `[Text, Int, Int, Text]` binds closed.
const STAFF_ACTIVE_PERSON_KIND: &str = "pc_staff_active_person";

/// Notifications list executor seam (collaboration `listStaffNotifications`).
/// No Rust executor exists yet: the TS application resolves href/source
/// per record type through ~40 detail ports over the rendered
/// `staff_notification_list` statement. Composition binds this when the
/// collaboration executor lands; unbound, the port fails closed.
pub trait StaffNotificationsPort: Send + Sync {
    fn list<'a>(&'a self, actor: &'a StaffApiActor) -> StaffApiFuture<'a, Value>;
}

/// Field-service state loopback seam (TS `fieldState` in
/// `native-inbox-write.ts`): context re-validation and the state
/// command over the caller's own request. Needs the full work context
/// and inbound headers, which `StaffApiActor` does not carry.
pub trait FieldNotificationReadPort: Send + Sync {
    fn mark_read<'a>(
        &'a self,
        actor: &'a StaffApiActor,
        id: &'a str,
        key: &'a str,
        now_ms: i64,
    ) -> StaffApiFuture<'a, ()>;
}

/// Selected-assignment resolver (`WorkContext.assignmentId`). The
/// retained `companyAuthority`/`staffSettings` facts bind the actor's
/// assignment; composition supplies it from the sealed work context.
pub type StaffAssignmentOf = Arc<dyn Fn(&StaffApiActor) -> Option<String> + Send + Sync>;

fn unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

fn staff_unavailable() -> BusinessError {
    unavailable(
        "NATIVE_STAFF_UNAVAILABLE",
        "The native Staff service is unavailable.",
    )
}

fn notifications_unavailable() -> BusinessError {
    unavailable(
        "NATIVE_STAFF_NOTIFICATIONS_UNAVAILABLE",
        "The native Staff notifications list is unavailable.",
    )
}

fn assignment_required() -> BusinessError {
    unavailable(
        "NATIVE_STAFF_ASSIGNMENT_REQUIRED",
        "The native Staff assignment context is unavailable.",
    )
}

fn field_read_unavailable() -> BusinessError {
    // TS `fail("NATIVE_FIELD_INBOX_UNAVAILABLE")`: 503 with this message.
    unavailable(
        "NATIVE_FIELD_INBOX_UNAVAILABLE",
        "The native Field Inbox is unavailable.",
    )
}

fn reroute_unavailable() -> BusinessError {
    // Mirrors the workflow approvals backend retained arm byte-for-byte.
    unavailable(
        "STAFF_APPROVAL_REROUTE_UNAVAILABLE",
        "The native Staff approval reroute is unavailable.",
    )
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

fn transaction_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => staff_unavailable(),
    }
}

/// Production `StaffApiPorts` over one Holding pool. Optional seams
/// start unbound (fail-closed); composition binds them with the
/// `with_*` constructors.
pub struct PgStaffApiPorts {
    pool: DatabasePool,
    people_core: PgPeopleCorePorts,
    notifications: Option<Arc<dyn StaffNotificationsPort>>,
    field_read: Option<Arc<dyn FieldNotificationReadPort>>,
    assignment_of: Option<StaffAssignmentOf>,
}

impl PgStaffApiPorts {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            people_core: PgPeopleCorePorts::new(pool.clone()),
            pool,
            notifications: None,
            field_read: None,
            assignment_of: None,
        }
    }

    pub fn with_notifications_port(mut self, port: Arc<dyn StaffNotificationsPort>) -> Self {
        self.notifications = Some(port);
        self
    }

    pub fn with_field_read_port(mut self, port: Arc<dyn FieldNotificationReadPort>) -> Self {
        self.field_read = Some(port);
        self
    }

    pub fn with_assignment_resolver(mut self, resolver: StaffAssignmentOf) -> Self {
        self.assignment_of = Some(resolver);
        self
    }

    fn assignment(&self, actor: &StaffApiActor) -> Result<String, BusinessError> {
        self.assignment_of
            .as_ref()
            .and_then(|resolve| resolve(actor))
            .ok_or_else(assignment_required)
    }
}

fn bind_values<'query>(
    mut query: sqlx::Query<'query, sqlx::Postgres, sqlx::postgres::PgArguments>,
    binds: &[Value],
) -> Result<sqlx::Query<'query, sqlx::Postgres, sqlx::postgres::PgArguments>, BusinessError> {
    for value in binds {
        query = match value {
            Value::String(text) => query.bind(text.clone()),
            Value::Number(number) => {
                let integer = number.as_i64().ok_or_else(staff_unavailable)?;
                query.bind(integer)
            }
            Value::Null => query.bind(None::<String>),
            _ => return Err(staff_unavailable()),
        };
    }
    Ok(query)
}

/// Execute one owner statement rendered to `$n` binds and return each
/// row's `to_jsonb` projection (the operations people-core wrap shape).
async fn fetch_row_json(
    pool: &DatabasePool,
    sql: String,
    binds: &[Value],
) -> Result<Vec<Value>, BusinessError> {
    let query = bind_values(sqlx::query(sqlx::AssertSqlSafe(sql.as_str())), binds)?;
    let rows = query
        .fetch_all(pool.raw())
        .await
        .map_err(|_| staff_unavailable())?;
    rows.iter()
        .map(|row| {
            row.try_get::<Option<Value>, _>("row_json")
                .map(|value| value.unwrap_or(Value::Null))
                .map_err(|_| staff_unavailable())
        })
        .collect()
}

/// Filtered `staffPeople`: the `operations_rd_staff_people` registry
/// statement with TS binds `[company,now,now,dept,dept,level,level,level]`
/// (the operations Pg port only binds the unfiltered null shape).
async fn filtered_staff_people(
    pool: &DatabasePool,
    company_id: &str,
    now: i64,
    department_id: Option<&str>,
    level_id: Option<&str>,
) -> Result<Vec<Value>, BusinessError> {
    let statement = read_statement(RD_STAFF_PEOPLE)
        .filter(|statement| statement.bind_count == 8)
        .ok_or_else(staff_unavailable)?;
    let sql = format!(
        "SELECT to_jsonb(s) row_json FROM ({}) s ORDER BY s.legal_name,s.start_date DESC,s.engagement_id",
        sql_with_dollar_binds(statement.sql)
    );
    let binds = staff_people_binds(company_id, now, department_id, level_id);
    fetch_row_json(pool, sql, &binds).await
}

/// `activeStaff` rows via the identity-access `pc_staff_active_person`
/// planner (binds `[company, now, now, user]`), wrapped for `to_jsonb`.
async fn active_staff_rows(
    pool: &DatabasePool,
    company_id: &str,
    user_id: &str,
    now: i64,
) -> Result<Vec<Value>, BusinessError> {
    let planned = plan(
        STAFF_ACTIVE_PERSON_KIND,
        &[
            serde_json::json!(company_id),
            serde_json::json!(now),
            serde_json::json!(now),
            serde_json::json!(user_id),
        ],
    )?;
    let sql = format!(
        "SELECT to_jsonb(s) row_json FROM ({}) s",
        sql_with_dollar_binds(planned.sql)
    );
    fetch_row_json(pool, sql, &planned.values).await
}

/// TS owned-check unit (`wp_inbox_delivery_native_owned` successor):
/// collaboration `staff_notification_native_owned` on its own Holding
/// transaction, exactly as the retained two-call sequence runs it.
async fn notification_native_owned(
    pool: &DatabasePool,
    company_id: &str,
    user_id: &str,
    id: &str,
) -> Result<bool, BusinessError> {
    let unit = PgUnitOfWork::new(pool.clone());
    let (company, user, id) = (company_id.to_owned(), user_id.to_owned(), id.to_owned());
    unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
        let (company, user, id) = (company.clone(), user.clone(), id.clone());
        Box::pin(async move {
            staff_notification_native_owned(&mut *connection, &company, &user, &id)
                .await
                .map_err(PgTransactionError::Business)
        })
    })
    .await
    .map_err(transaction_business)
}

/// Legacy branch unit: collaboration `mark_staff_notification_read`
/// (`UPDATE staff_notifications SET read_at=$1 WHERE id=$2 AND
/// company_id=$3 AND user_id=$4`; unknown ids still succeed).
async fn mark_notification_read_legacy(
    pool: &DatabasePool,
    company_id: &str,
    user_id: &str,
    id: &str,
    now_ms: i64,
) -> Result<(), BusinessError> {
    let unit = PgUnitOfWork::new(pool.clone());
    let (company, user, id) = (company_id.to_owned(), user_id.to_owned(), id.to_owned());
    unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
        let (company, user, id) = (company.clone(), user.clone(), id.clone());
        Box::pin(async move {
            mark_staff_notification_read(&mut *connection, &company, &user, &id, now_ms)
                .await
                .map_err(PgTransactionError::Business)
        })
    })
    .await
    .map_err(transaction_business)
}

impl StaffApiPorts for PgStaffApiPorts {
    fn list_notifications<'a>(&'a self, actor: &'a StaffApiActor) -> StaffApiFuture<'a, Value> {
        let port = self.notifications.clone();
        Box::pin(async move {
            match port {
                Some(port) => port.list(actor).await.map(canonical_staff_data),
                None => Err(notifications_unavailable()),
            }
        })
    }

    fn active_staff<'a>(&'a self, actor: &'a StaffApiActor) -> StaffApiFuture<'a, Value> {
        let pool = self.pool.clone();
        let (company, user) = (actor.company_id.clone(), actor.user_id.clone());
        Box::pin(async move {
            let rows = active_staff_rows(&pool, &company, &user, now_ms()).await?;
            active_staff_gate(rows.len())?;
            Ok(canonical_staff_data(
                rows.into_iter().next().unwrap_or(Value::Null),
            ))
        })
    }

    fn staff_people<'a>(
        &'a self,
        actor: &'a StaffApiActor,
        department_id: Option<&'a str>,
        level_id: Option<&'a str>,
    ) -> StaffApiFuture<'a, Value> {
        let pool = self.pool.clone();
        let (company, department, level) = (
            actor.company_id.clone(),
            department_id.map(str::to_owned),
            level_id.map(str::to_owned),
        );
        Box::pin(async move {
            let rows = filtered_staff_people(
                &pool,
                &company,
                now_ms(),
                department.as_deref(),
                level.as_deref(),
            )
            .await?;
            Ok(canonical_staff_data(Value::Array(rows)))
        })
    }

    fn staff_settings<'a>(&'a self, actor: &'a StaffApiActor) -> StaffApiFuture<'a, Value> {
        let assignment = self.assignment(actor);
        let company = actor.company_id.clone();
        Box::pin(async move {
            let assignment = assignment?;
            let now = now_ms();
            let levels = self.people_core.staff_levels(&company).await?;
            let people = self.people_core.staff_people(&company, now).await?;
            let departments = self.people_core.staff_departments(&company).await?;
            let can_manage = self
                .people_core
                .company_authority_at(
                    &assignment,
                    &company,
                    AuthorityRoles::Permission(DEFAULT_AUTHORITY_PERMISSION),
                    now,
                )
                .await?;
            Ok(canonical_staff_data(staff_settings_object(
                levels,
                people,
                departments,
                can_manage,
            )))
        })
    }

    fn company_authority<'a>(&'a self, actor: &'a StaffApiActor) -> StaffApiFuture<'a, bool> {
        let assignment = self.assignment(actor);
        let company = actor.company_id.clone();
        Box::pin(async move {
            let assignment = assignment?;
            // TS default roles argument is the permission string itself.
            self.people_core
                .company_authority_at(
                    &assignment,
                    &company,
                    AuthorityRoles::Permission(DEFAULT_AUTHORITY_PERMISSION),
                    now_ms(),
                )
                .await
        })
    }

    fn approval_queue<'a>(
        &'a self,
        actor: &'a StaffApiActor,
        beta_flag: i64,
    ) -> StaffApiFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let company = actor.company_id.clone();
        Box::pin(async move {
            let mut connection = pool
                .raw()
                .acquire()
                .await
                .map_err(|_| staff_unavailable())?;
            let rows = staff_approval_queue_rows(&mut connection, &company, beta_flag != 0)
                .await
                .map_err(|_| staff_unavailable())?;
            match staff_queue_payload(rows) {
                Value::Array(rows) => Ok(rows),
                _ => Err(staff_unavailable()),
            }
        })
    }

    fn beta_approval<'a>(
        &'a self,
        actor: &'a StaffApiActor,
        instance_id: &'a str,
    ) -> StaffApiFuture<'a, Option<Value>> {
        let pool = self.pool.clone();
        let (company, instance) = (actor.company_id.clone(), instance_id.to_owned());
        Box::pin(async move {
            let mut connection = pool
                .raw()
                .acquire()
                .await
                .map_err(|_| staff_unavailable())?;
            let row = staff_reroute_instance(&mut connection, &instance, &company)
                .await
                .map_err(|_| staff_unavailable())?;
            // The dispatch only tests null-ness (TS truthiness); the
            // retained row shape rides along for parity.
            Ok(row.map(|row| {
                serde_json::json!({
                    "id": row.id,
                    "company_id": row.company_id,
                    "record_type": row.record_type,
                    "record_id": row.record_id,
                    "phase": row.phase,
                    "state": row.state,
                    "current_step": row.current_step,
                    "version": row.version,
                })
            }))
        })
    }

    fn mark_notification_read<'a>(
        &'a self,
        actor: &'a StaffApiActor,
        id: &'a str,
        key: &'a str,
        now_ms: i64,
    ) -> StaffApiFuture<'a, ()> {
        let pool = self.pool.clone();
        let field = self.field_read.clone();
        let (company, user, id, key) = (
            actor.company_id.clone(),
            actor.user_id.clone(),
            id.to_owned(),
            key.to_owned(),
        );
        Box::pin(async move {
            if notification_native_owned(&pool, &company, &user, &id).await? {
                return match field {
                    Some(port) => port.mark_read(actor, &id, &key, now_ms).await,
                    None => Err(field_read_unavailable()),
                };
            }
            mark_notification_read_legacy(&pool, &company, &user, &id, now_ms).await
        })
    }

    fn reroute_approval<'a>(
        &'a self,
        _actor: &'a StaffApiActor,
        _instance_id: &'a str,
        _input: &'a RerouteInput,
        _key: &'a str,
    ) -> StaffApiFuture<'a, Value> {
        // Sibling approvals lane B owns the ledger unit; its backend
        // retains this exact unavailable until then.
        Box::pin(async move { Err(reroute_unavailable()) })
    }
}
