//! Composition binds for the native workflow flow HTTP router
//! (`GET|POST /api/v1/holdings/{holding_slug}/flows/{kind}/{id}`).
//!
//! The gateway resolves the Account session into `x-erpx-context-*`
//! headers; [`flow_actor_of`] turns them into the header-derived
//! `FlowHttpContext` synchronously (the owner backend never mints an
//! actor). [`FlowAssignPortsImpl`] supplies the retained owner guards
//! and the assignee notification behind the generic assign executor;
//! [`flow_port_impl`] wires the owner-local generic `FlowHttpPort`
//! over the same guard instances the work probe composes.

use erpx_collaboration_server::public::notification_statement::{
    NotificationStatementInput, plan_notification_statement,
};
use erpx_identity_access_server::public::control_read_plan::SQL_STAFF_COMPANY_AUTHORITY_GUARD;
use erpx_identity_access_server::public::iam_mutation_guards::{
    IamGuardActor, IamGuardFacts, iam_mutation_guards,
};
use erpx_operations_server::public::guided_intake::stage_statement;
use erpx_people_payroll_server::public::assistant_quota_sql::expense_authority_snapshot;
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, UserId,
};
use erpx_pms_server::public::feature_availability::{
    assert_production_module_enabled_pg, execute_production_feature_guard,
};
use erpx_workflow_server::public::command_guards::work_context_guards;
use erpx_workflow_server::public::commands::{CommandActor, CommandField, WorkAuthority};
use erpx_workflow_server::public::flow_assign::{FlowAssignPorts, FlowAssignScope};
#[cfg(feature = "private-field-api")]
use erpx_platform_shared_server::public::TimestampMillis;
#[cfg(feature = "private-field-api")]
use erpx_workflow_server::public::flow_resolution::{
    CommerceFlowPurchaseGuard, ExpenseFlowGuard, InventoryFlowPurchaseGuard, InvoiceFlowGuard,
    JournalFlowGuard, WorkforceFlowPurchaseGuard,
};
#[cfg(feature = "private-field-api")]
use erpx_workflow_server::public::routing_attention_ports::RoutingFlowAccessPort;
#[cfg(feature = "private-field-api")]
use erpx_operations_server::public::staff_tasks::{
    PgStaffTaskSources, PgStaffTasks, StaffTaskActor, task_detail,
};
#[cfg(feature = "private-field-api")]
use erpx_records_server::public::employee_request_source::EmployeeRequestScope;
#[cfg(feature = "private-field-api")]
use erpx_records_server::public::request_access::{
    EmployeeRequestAccessActor, read_employee_request_access,
};
#[cfg(feature = "private-field-api")]
use sqlx::Row;
#[cfg(feature = "private-field-api")]
use erpx_workflow_server::public::flow_http_impl::{FlowGuards, FlowHttpPortImpl};
use erpx_workflow_server::public::flow_http_postgres::{FlowHttpActorOf, FlowHttpContext};
use erpx_workflow_server::public::flow_resolution::FlowResolutionActor;
use erpx_workflow_server::public::native_command::NativeStatement;
use erpx_workflow_server::public::routing_attention::FlowKind;
use erpx_workflow_server::public::workflow_wave3::{
    WF_NATIVE_COMMAND_ASSERTIONS_3, WF_NATIVE_FLOW_NOTIFICATION, assertion_statement,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::sync::Arc;

/// Composition-bound owner ports for the generic flow assign. Guard
/// methods that have a wave3 assertion kind return staged specs; the
/// production feature guard and the commit context/IAM guards execute
/// their owner statements on the caller's transaction in place
/// (guided-intake precedent) and stage nothing.
pub struct FlowAssignPortsImpl;

fn assertion(key: &str, step: &str, args: Vec<Value>, condition: &str) -> NativeStatement {
    let mut values = vec![
        Value::String(key.to_owned()),
        Value::String(step.to_owned()),
    ];
    values.extend(args);
    values.push(Value::String(condition.to_owned()));
    NativeStatement {
        kind: WF_NATIVE_COMMAND_ASSERTIONS_3.to_owned(),
        values,
    }
}

fn text(value: &str) -> Value {
    Value::String(value.to_owned())
}

impl FlowAssignPorts for FlowAssignPortsImpl {
    fn assert_production_module<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        owner: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            assert_production_module_enabled_pg(connection, company_id, owner).await?;
            Ok(())
        })
    }

    fn production_feature_guards<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        key: &'a str,
        company_id: &'a str,
        owner: &'a str,
    ) -> PgWorkFuture<'a, Vec<NativeStatement>, BusinessError> {
        Box::pin(async move {
            execute_production_feature_guard(connection, key, company_id, owner).await?;
            Ok(Vec::new())
        })
    }

    fn context_guards<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        key: &'a str,
    ) -> PgWorkFuture<'a, Vec<NativeStatement>, BusinessError> {
        Box::pin(async move {
            // The work-context planner reads only the authority triple
            // plus user/company/assignment/role/scope ids; the scope
            // kind fields it never binds stay at the unselected values.
            let command_actor = CommandActor {
                user_id: UserId::new(actor.user_id.clone())?,
                assignment_id: AssignmentId::new(actor.assignment_id.clone())?,
                role: actor.role.clone(),
                company_id: CompanyId::new(actor.company_id.clone())?,
                branch_id: actor
                    .branch_id
                    .clone()
                    .map(CommandField::Value)
                    .unwrap_or(CommandField::Null),
                department_id: actor
                    .department_id
                    .clone()
                    .map(CommandField::Value)
                    .unwrap_or(CommandField::Null),
                authority: match (
                    &actor.session_id,
                    actor.authority_revision,
                    actor.assignment_version,
                ) {
                    (Some(session_id), Some(revision), Some(assignment_version)) => {
                        CommandField::Value(WorkAuthority {
                            session_id: session_id.clone(),
                            revision,
                            assignment_version,
                        })
                    }
                    _ => CommandField::Omitted,
                },
                iam: CommandField::Omitted,
                assignment_scope_kind: "holding".to_owned(),
                assignment_scope_node_id: None,
            };
            let iam_actor = IamGuardActor {
                user_id: actor.user_id.clone(),
                company_id: actor.company_id.clone(),
                assignment_id: actor.assignment_id.clone(),
                role: actor.role.clone(),
                session_id: actor.session_id.clone(),
                iam: Some(IamGuardFacts {
                    queued_assignment_version: actor.assignment_version,
                    identity_version: actor.identity_version,
                    emergency_until: actor.emergency_until,
                    role_revision: actor.role_revision,
                    hr_appointment_version: actor.hr_appointment_version,
                }),
            };
            let connection = &mut *connection;
            let work = work_context_guards(connection, &command_actor, key)?;
            for statement in &work {
                stage_statement(&mut *connection, &statement.sql, &statement.values).await?;
            }
            let iam = iam_mutation_guards(connection, &iam_actor, key)?;
            for statement in &iam {
                stage_statement(&mut *connection, &statement.sql, &statement.values).await?;
            }
            // Retained `workflowAssignmentGuard` (step `assignment`):
            // the one commit guard staged as a wave3 assertion spec.
            Ok(vec![assertion(
                key,
                "assignment",
                vec![
                    text(&actor.assignment_id),
                    text(&actor.user_id),
                    text(&actor.role),
                    text(&actor.company_id),
                    actor.branch_id.as_deref().map_or(Value::Null, text),
                    actor.department_id.as_deref().map_or(Value::Null, text),
                ],
                "identity.workflow_assignment_guard",
            )])
        })
    }

    fn authority_guard<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        key: &'a str,
        now: i64,
    ) -> PgWorkFuture<'a, Vec<NativeStatement>, BusinessError> {
        Box::pin(async move {
            // Retained `authorityGuard(key, actor)` with the default
            // roles argument: the string permission passes through.
            let statement = assertion_statement(
                key,
                "company-authority",
                SQL_STAFF_COMPANY_AUTHORITY_GUARD,
                vec![
                    text(&actor.assignment_id),
                    text(&actor.company_id),
                    text("organization.manage"),
                    Value::Number(now.into()),
                    Value::Number(now.into()),
                ],
            )?;
            stage_statement(&mut *connection, &statement.sql, &statement.values).await?;
            Ok(Vec::new())
        })
    }

    fn expense_authority_guard<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        key: &'a str,
    ) -> PgWorkFuture<'a, Vec<NativeStatement>, BusinessError> {
        Box::pin(async move {
            let snapshot = expense_authority_snapshot(connection, company_id).await?;
            let mut args: Vec<Value> = snapshot.args.iter().map(|arg| text(arg)).collect();
            args.push(text(&snapshot.snapshot));
            let statement = assertion_statement(key, "flow-authority", &snapshot.condition, args)?;
            stage_statement(&mut *connection, &statement.sql, &statement.values).await?;
            Ok(Vec::new())
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn notification_statement<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        scope: &'a FlowAssignScope,
        user_id: &'a str,
        kind: FlowKind,
        id: &'a str,
        record_version: i64,
        message: &'a str,
        notification_id: &'a str,
        now: i64,
    ) -> PgWorkFuture<'a, Vec<NativeStatement>, BusinessError> {
        Box::pin(async move {
            // Pure owner planner (no serializable-unit probe): the
            // executor's transaction owns the write, and the wave3
            // kind carries the owner's INSERT + 8 binds verbatim.
            let company = CompanyId::new(scope.company_id.clone())?;
            let planned = plan_notification_statement(
                &company,
                &NotificationStatementInput {
                    company_id: scope.company_id.clone(),
                    user_id: user_id.to_owned(),
                    record_type: kind.as_str().to_owned(),
                    record_id: id.to_owned(),
                    record_version,
                    message: message.to_owned(),
                    now,
                    idempotency_key: notification_id.to_owned(),
                    ..Default::default()
                },
            )?;
            Ok(vec![NativeStatement {
                kind: WF_NATIVE_FLOW_NOTIFICATION.to_owned(),
                values: planned.values,
            }])
        })
    }
    // `receipt_iam` keeps the trait default (`None`): the header actor
    // carries no retained `actor.iam` text, so the receipt authority
    // object omits the key exactly as `JSON.stringify` drops it.
}

const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_ASSIGNMENT_VERSION: HeaderName =
    HeaderName::from_static("x-erpx-context-assignment-version");
const CONTEXT_REVISION: HeaderName = HeaderName::from_static("x-erpx-context-revision");
const CONTEXT_ROLE: HeaderName = HeaderName::from_static("x-erpx-context-role");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-context-branch-id");
const CONTEXT_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-context-department-id");
const CONTEXT_SESSION: HeaderName = HeaderName::from_static("x-erpx-context-session");
const COOKIE: HeaderName = HeaderName::from_static("cookie");

fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "WORKFLOW_FLOW_UNAUTHENTICATED",
        "Sign in with a current work context.",
    )
}

fn header(headers: &HeaderMap, name: HeaderName) -> Result<&str, BusinessError> {
    bounded_header(headers, name, 200)
}

fn bounded_header(
    headers: &HeaderMap,
    name: HeaderName,
    max: usize,
) -> Result<&str, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(unauthenticated());
    }
    first
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty() && value.len() <= max)
        .ok_or_else(unauthenticated)
}

fn number(headers: &HeaderMap, name: HeaderName) -> Result<i64, BusinessError> {
    header(headers, name)?
        .parse::<i64>()
        .map_err(|_| unauthenticated())
}

fn optional_id(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    let value = header(headers, name)?;
    if value == "-" {
        return Ok(None);
    }
    Ok(Some(value.to_owned()))
}

/// Header-derived [`FlowHttpContext`] for `PgFlowHttpBackend`. The
/// field mapping mirrors the work probe's authorized-context actor;
/// permission facts come from the gateway-evaluated permission list.
pub fn flow_actor_of() -> FlowHttpActorOf {
    Arc::new(|headers: &HeaderMap| {
        let permissions: Vec<String> = bounded_header(headers, CONTEXT_PERMISSIONS, 8192)?
            .split(',')
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .collect();
        let mut cookies = headers.get_all(COOKIE).iter();
        let cookie = match (cookies.next(), cookies.next()) {
            (Some(value), None) => value.to_str().ok().map(str::to_owned),
            _ => None,
        };
        Ok(FlowHttpContext {
            actor: FlowResolutionActor {
                user_id: header(headers, CONTEXT_USER)?.to_owned(),
                company_id: header(headers, CONTEXT_COMPANY)?.to_owned(),
                assignment_id: header(headers, CONTEXT_ASSIGNMENT)?.to_owned(),
                role: header(headers, CONTEXT_ROLE)?.to_owned(),
                branch_id: optional_id(headers, CONTEXT_BRANCH)?,
                department_id: optional_id(headers, CONTEXT_DEPARTMENT)?,
                has_inventory_read: permissions.iter().any(|id| id == "inventory.read"),
                has_commerce_read: permissions.iter().any(|id| id == "commerce.read"),
                has_leave_evidence_read: permissions.iter().any(|id| id == "leave.evidence.read"),
                has_authority_context: true,
                session_id: Some(header(headers, CONTEXT_SESSION)?.to_owned()),
                authority_revision: Some(number(headers, CONTEXT_REVISION)?),
                assignment_version: Some(number(headers, CONTEXT_ASSIGNMENT_VERSION)?),
                role_revision: None,
                identity_version: None,
                emergency_until: None,
                hr_appointment_version: None,
                permissions: Some(permissions),
                display_name: None,
            },
            cookie,
        })
    })
}

#[cfg(feature = "private-field-api")]
fn flow_access_reader_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ROUTING_FLOW_ACCESS_PORT_UNAVAILABLE",
        "The routing flow-access port is not bound.",
    )
}

#[cfg(feature = "private-field-api")]
struct RoutingFlowAccessPortImpl {
    inventory: crate::work_probe::OtherFlowInventoryGuard,
    authority: crate::work_probe::OtherFlowMarkedAuthority,
    workforce: crate::work_probe::OtherFlowWorkforceGuard,
    journal: crate::work_probe::OtherFlowJournalGuard,
    order: crate::work_probe::OrderFlowGuard,
    invoice: crate::work_probe::OtherFlowInvoiceGuard,
    expense: crate::expenses_flow::PgExpenseFlowGuardAdapter,
}

#[cfg(feature = "private-field-api")]
fn request_actor(
    actor: &FlowResolutionActor,
    person_user_ids: Vec<String>,
) -> EmployeeRequestAccessActor {
    EmployeeRequestAccessActor {
        user_id: actor.user_id.clone(),
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        person_user_ids,
        role: actor.role.clone(),
        assignment_id: actor.assignment_id.clone(),
        permissions: actor.permissions.clone().unwrap_or_default(),
    }
}

#[cfg(feature = "private-field-api")]
fn holding_scope(actor: &FlowResolutionActor) -> EmployeeRequestScope {
    EmployeeRequestScope {
        company_id: actor.company_id.clone(),
        branch_id: None,
        department_id: None,
    }
}

#[cfg(feature = "private-field-api")]
fn staff_actor(actor: &FlowResolutionActor, modules: Vec<String>) -> StaffTaskActor {
    StaffTaskActor {
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        permissions: actor.permissions.clone().unwrap_or_default(),
        modules,
        expires_at: 9_007_199_254_740_991,
    }
}

#[cfg(feature = "private-field-api")]
async fn staff_modules(
    connection: &mut PgConnection,
    actor: &FlowResolutionActor,
    now: i64,
) -> Result<Vec<String>, PgTransactionError<BusinessError>> {
    let unavailable = || PgTransactionError::Business(flow_access_reader_unavailable());
    let version = actor.assignment_version.ok_or_else(unavailable)?;
    let row = sqlx::query(
        "SELECT a.modules_json::text AS modules_json,a.version::bigint AS version \
         FROM assignments a WHERE a.id=$1 AND a.user_id=$2 AND a.company_id=$3 \
         AND a.revoked_at IS NULL AND iam_assignment_active(a.id,$4)",
    )
    .bind(&actor.assignment_id)
    .bind(&actor.user_id)
    .bind(&actor.company_id)
    .bind(now)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?
    .ok_or_else(unavailable)?;
    let stored: i64 = row.try_get("version").map_err(|_| unavailable())?;
    if stored != version {
        return Err(unavailable());
    }
    let text: String = row.try_get("modules_json").map_err(|_| unavailable())?;
    Ok(crate::attachment_dispatcher_ports::string_list(&text)?)
}

#[cfg(feature = "private-field-api")]
impl RoutingFlowAccessPort for RoutingFlowAccessPortImpl {
    fn require_flow_access<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            match kind {
                FlowKind::Expense => {
                    self.expense.expense_access(connection, actor, id, now).await?;
                }
                FlowKind::Leave => {
                    self.workforce.leave_access(connection, actor, id, now).await?;
                }
                FlowKind::StockCount => {
                    self.inventory
                        .count_access(connection, actor, id, &self.authority, now)
                        .await?;
                }
                FlowKind::Transfer => {
                    self.inventory.transfer_access(connection, actor, id, now).await?;
                }
                FlowKind::Order => {
                    self.order.order_access(connection, actor, id, now).await?;
                }
                FlowKind::Invoice => {
                    self.invoice.invoice_access(connection, actor, id, now).await?;
                }
                FlowKind::Journal => {
                    self.journal.journal_guard(connection, actor, id, now).await?;
                }
                FlowKind::Payroll => {
                    self.workforce.payroll_access(connection, actor, id, now).await?;
                }
                FlowKind::Request => {
                    let person_user_ids =
                        crate::attachment_dispatcher_ports::person_user_ids(
                            connection,
                            &actor.company_id,
                            &actor.user_id,
                        )
                        .await?;
                    let access_actor = request_actor(actor, person_user_ids);
                    read_employee_request_access(
                        connection,
                        &holding_scope(actor),
                        &access_actor,
                        id,
                        false,
                        now.get(),
                    )
                    .await?;
                }
                FlowKind::StaffTask => {
                    let modules = staff_modules(connection, actor, now.get()).await?;
                    let owner_actor = staff_actor(actor, modules);
                    let mut repository = PgStaffTasks::new(connection);
                    let mut sources = PgStaffTaskSources::new(crate::operations::StaffWorkFactDelegates {
                        now: now.get(),
                        actor_user_id: actor.user_id.clone(),
                        actor_company_id: actor.company_id.clone(),
                        actor_assignment_id: actor.assignment_id.clone(),
                        actor_role: actor.role.clone(),
                    });
                    task_detail(&owner_actor, &mut repository, &mut sources, id, now.get()).await?;
                }
                FlowKind::Record => {
                    return Err(PgTransactionError::Business(
                        flow_access_reader_unavailable(),
                    ));
                }
            }
            Ok(())
        })
    }
}

/// Owner-local generic flow port over the work-probe guard instances
/// plus [`FlowAssignPortsImpl`]. `production` is the composition
/// environment verdict (`environment == "production"`).
#[cfg(feature = "private-field-api")]
pub(crate) fn flow_port_impl(
    holding: erpx_platform_shared_server::public::HoldingId,
    production: bool,
) -> FlowHttpPortImpl<
    crate::work_probe::OtherFlowInventoryGuard,
    crate::work_probe::OtherFlowWorkforceGuard,
    crate::work_probe::OtherFlowJournalGuard,
    crate::work_probe::OrderFlowGuard,
    crate::work_probe::OrderFlowFactsAdapter,
    crate::work_probe::OtherFlowInvoiceGuard,
    crate::work_probe::OtherFlowInvoiceFacts,
    crate::expenses_flow::PgExpenseFlowGuardAdapter,
    crate::expenses_flow::PgExpenseFlowFactsAdapter,
    crate::work_probe::OtherFlowRequestFacts,
    crate::work_probe::OtherFlowMarkedAuthority,
    FlowAssignPortsImpl,
> {
    let access = Arc::new(RoutingFlowAccessPortImpl {
        inventory: crate::work_probe::OtherFlowInventoryGuard {
            holding: holding.clone(),
        },
        authority: crate::work_probe::OtherFlowMarkedAuthority,
        workforce: crate::work_probe::OtherFlowWorkforceGuard,
        journal: crate::work_probe::OtherFlowJournalGuard,
        order: crate::work_probe::OrderFlowGuard {
            holding: holding.clone(),
        },
        invoice: crate::work_probe::OtherFlowInvoiceGuard,
        expense: crate::expenses_flow::PgExpenseFlowGuardAdapter,
    });
    FlowHttpPortImpl::new(
        FlowGuards {
            inventory: crate::work_probe::OtherFlowInventoryGuard {
                holding: holding.clone(),
            },
            authority: crate::work_probe::OtherFlowMarkedAuthority,
            workforce: crate::work_probe::OtherFlowWorkforceGuard,
            journal: crate::work_probe::OtherFlowJournalGuard,
            order: crate::work_probe::OrderFlowGuard { holding },
            order_facts: crate::work_probe::OrderFlowFactsAdapter,
            invoice: crate::work_probe::OtherFlowInvoiceGuard,
            invoice_facts: crate::work_probe::OtherFlowInvoiceFacts,
            expense: crate::expenses_flow::PgExpenseFlowGuardAdapter,
            expense_facts: crate::expenses_flow::PgExpenseFlowFactsAdapter::new(),
            request_facts: crate::work_probe::OtherFlowRequestFacts,
        },
        FlowAssignPortsImpl,
        production,
    )
    .with_flow_access(access)
}

#[cfg(all(test, feature = "private-field-api"))]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderValue;

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(
                HeaderName::from_bytes(name.as_bytes()).unwrap(),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        map
    }

    fn stamped(permissions: &str) -> HeaderMap {
        headers(&[
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-assignment-version", "3"),
            ("x-erpx-context-revision", "2"),
            ("x-erpx-context-role", "role-1"),
            ("x-erpx-context-permissions", permissions),
            ("x-erpx-context-branch-id", "branch-1"),
            ("x-erpx-context-department-id", "-"),
            ("x-erpx-context-session", "session-1"),
        ])
    }

    fn fixture() -> FlowResolutionActor {
        FlowResolutionActor {
            user_id: "user-1".to_owned(),
            company_id: "company-1".to_owned(),
            assignment_id: "assignment-1".to_owned(),
            role: "role-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: Some("department-1".to_owned()),
            has_inventory_read: false,
            has_commerce_read: false,
            has_leave_evidence_read: false,
            has_authority_context: true,
            session_id: Some("session-1".to_owned()),
            authority_revision: Some(7),
            assignment_version: Some(3),
            role_revision: None,
            identity_version: None,
            emergency_until: None,
            hr_appointment_version: None,
            permissions: None,
            display_name: None,
        }
    }

    #[test]
    fn staff_actor_projection_carries_modules_and_empty_permissions() {
        let actor = fixture();
        let projected = staff_actor(&actor, vec!["operations".to_owned()]);
        assert_eq!(projected.user_id, "user-1");
        assert_eq!(projected.company_id, "company-1");
        assert_eq!(projected.assignment_id, "assignment-1");
        assert_eq!(projected.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(projected.department_id.as_deref(), Some("department-1"));
        assert_eq!(projected.modules, vec!["operations".to_owned()]);
        assert!(projected.permissions.is_empty());
        assert_eq!(projected.expires_at, 9_007_199_254_740_991);
    }

    #[test]
    fn request_actor_and_holding_scope_projection() {
        let mut actor = fixture();
        actor.permissions = Some(vec!["records.read".to_owned()]);
        let projected = request_actor(&actor, vec!["user-1".to_owned(), "alias-1".to_owned()]);
        assert_eq!(projected.user_id, "user-1");
        assert_eq!(projected.company_id, "company-1");
        assert_eq!(projected.assignment_id, "assignment-1");
        assert_eq!(projected.role, "role-1");
        assert_eq!(projected.person_user_ids.len(), 2);
        assert_eq!(projected.permissions, vec!["records.read".to_owned()]);
        assert!(request_actor(&fixture(), Vec::new()).permissions.is_empty());
        let scope = holding_scope(&actor);
        assert_eq!(scope.company_id, "company-1");
        assert!(scope.branch_id.is_none());
        assert!(scope.department_id.is_none());
    }

    #[test]
    fn long_permissions_header_is_accepted() {
        let mut joined = String::from("inventory.read,commerce.read");
        for i in 0..40 {
            joined.push_str(&format!(",perm{i:02}.read.write"));
        }
        assert!(joined.len() > 200);
        let context = flow_actor_of()(&stamped(&joined)).unwrap();
        let permissions = context.actor.permissions.unwrap();
        assert_eq!(permissions.len(), 42);
        assert!(context.actor.has_inventory_read);
        assert!(context.actor.has_commerce_read);
    }

    #[test]
    fn oversized_permissions_header_stays_unauthenticated() {
        let joined = "perm.read,".repeat(900);
        assert!(joined.len() > 8192);
        let error = flow_actor_of()(&stamped(&joined)).unwrap_err();
        assert_eq!(error.code, "WORKFLOW_FLOW_UNAUTHENTICATED");
    }

    #[test]
    fn record_gate_stays_fail_closed() {
        let error = flow_access_reader_unavailable();
        assert_eq!(error.code, "ROUTING_FLOW_ACCESS_PORT_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }
}
