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
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(unauthenticated());
    }
    first
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty() && value.len() <= 200)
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
        let permissions: Vec<String> = header(headers, CONTEXT_PERMISSIONS)?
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
                FlowKind::StaffTask | FlowKind::Request | FlowKind::Record => {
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
