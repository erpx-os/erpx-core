//! Production `ExpenseCommandPort` for the native R3 expenses ingress.
//!
//! One serializable Holding unit per command: the sealed actor is
//! resolved by composition, [`PgExpenseCommand`] owns the People rows
//! plus the command receipt/audit/outbox ledger, and the retained
//! `application::expense` use cases own per-branch ordering (policy,
//! replay, optimistic versions, stage plans). Staff and spending
//! route are People-owned and bridged here on the caller's
//! connection; Workflow approval, Files evidence and Finance
//! settlement stay composition ports behind factories, exactly as
//! the leave backend binds its cross ports
//! (`native_r3_leave_requests::backend`). The default constructor
//! binds the fail-closed `No*` ports, so every branch that needs a
//! cross-owner write fails closed with its exact
//! `EXPENSE_*_PORT_UNAVAILABLE` code instead of fabricating effects.
//! Blocked until composition binds real bridges (no workflow/files/
//! finance dependency exists in this crate):
//! - approval open/prepare/apply/close/view/payers — production
//!   workflow writes are `open_owner_approval`
//!   (`modules/workflow/server/src/adapters/staff_approval.rs:705`),
//!   `prepare_owner_decision` (`:1312`) and `close_owner_approvals`
//!   (`:1682`); the only application-port impls here are the
//!   fail-closed defaults (`application/expense.rs:236`).
//! - evidence facts/binding/removal — only the fail-closed default
//!   (`application/expense.rs:369`) exists for this port shape.
//! - settlement payable/post/confirm/reverse — only the fail-closed
//!   default (`application/expense.rs:501`) exists; the Finance
//!   journal/invoice writes stay with the finance owner.

use super::application::{ExpenseCommandPort, OwnerFuture};
use super::domain::{ExpenseActor, ExpensePath, invalid, not_found};
use super::postgres::renumber;
use crate::adapters::expense::PgExpenseCommand;
use crate::adapters::expense_ports::PgExpenseDepartmentPort;
use crate::adapters::expense_route::{SpendingKind, expense_route};
use crate::adapters::native_read_sql as rd;
use crate::adapters::staff_facts::staff_people;
use crate::application::expense as app;
use crate::domain::expense::{
    expense_route_port_unavailable, expense_staff_port_unavailable, not_found as expense_not_found,
};
use crate::domain::workforce::WorkforceCommandActor;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, CommandKey, FailureKind, TimestampMillis,
};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// Sealed-authority resolver supplied by composition: the
/// header-derived [`ExpenseActor`] alone never mints the
/// `WorkforceCommandActor` (holding, role, permissions, work
/// context, expiry) the retained use cases require.
pub type ExpenseActorResolver =
    Arc<dyn Fn(&ExpenseActor, i64) -> Result<WorkforceCommandActor, BusinessError> + Send + Sync>;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

fn business<T>(result: Result<T, PgTransactionError<BusinessError>>) -> Result<T, BusinessError> {
    match result {
        Ok(value) => Ok(value),
        Err(PgTransactionError::Business(error)) => Err(error),
        Err(PgTransactionError::Persistence(_)) => Err(super::domain::unavailable()),
    }
}

/// Path-authoritative body field: the transport path already carries
/// the action / attachment id, and the retained parsers read them
/// from the body. A non-object body stays untouched so the parser
/// rejects it as invalid input.
fn with_field(body: &Value, field: &str, value: &str) -> Value {
    let mut body = body.clone();
    if let Some(object) = body.as_object_mut() {
        object.insert(field.to_owned(), json!(value));
    }
    body
}

/// Owner Pg staff port on the caller's connection: retained
/// `activeStaff` (exactly one current engagement, else `None` or
/// `STAFF_LINK_REQUIRED` for duplicates) plus engagement dates,
/// worker type and the active-level fact, mirroring
/// `PgExpenseStaff::facts` in `postgres.rs`.
#[derive(Clone, Copy, Debug, Default)]
pub struct PgExpenseCommandStaff;

impl PgExpenseCommandStaff {
    pub fn new() -> Self {
        Self
    }
}

fn staff_link_multiple() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "STAFF_LINK_REQUIRED",
        "Multiple active engagements need correction before this action.",
    )
}

impl app::ExpenseStaffPort for PgExpenseCommandStaff {
    fn active_staff<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
        user_id: &'a str,
    ) -> app::ExpenseCommandFuture<'a, Option<app::ExpenseStaffFacts>, BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(expense_staff_port_unavailable());
            };
            let people = staff_people(connection, company_id)
                .await
                .map_err(|_| expense_staff_port_unavailable())?;
            let mut rows = people.iter().filter(|person| person.user_id == user_id);
            let staff = match (rows.next(), rows.next()) {
                (None, _) => return Ok(None),
                (Some(one), None) => one.clone(),
                _ => return Err(staff_link_multiple()),
            };
            let row = sqlx::query(
                "SELECT start_date::text start_date,end_date::text end_date,worker_type \
                 FROM hr_engagements WHERE id=$1 AND company_id=$2",
            )
            .bind(&staff.engagement_id)
            .bind(company_id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| expense_staff_port_unavailable())?
            .ok_or_else(expense_staff_port_unavailable)?;
            let level_active = match staff.level_id.as_deref() {
                None => false,
                Some(level) => {
                    let statement = rd::read_statement(rd::RD_EXPENSE_ACTIVE_LEVEL)
                        .ok_or_else(expense_staff_port_unavailable)?;
                    if statement.bind_count != 2 {
                        return Err(expense_staff_port_unavailable());
                    }
                    sqlx::query(sqlx::AssertSqlSafe(renumber(statement.sql)))
                        .bind(level)
                        .bind(company_id)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| expense_staff_port_unavailable())?
                        .is_some()
                }
            };
            Ok(Some(app::ExpenseStaffFacts {
                person_id: staff.person_id,
                engagement_id: staff.engagement_id,
                engagement_version: staff.engagement_version,
                branch_id: staff.branch_id,
                department_id: staff.department_id,
                legal_name: staff.legal_name,
                worker_type: row
                    .try_get("worker_type")
                    .map_err(|_| expense_staff_port_unavailable())?,
                level_active,
                start_date: row
                    .try_get("start_date")
                    .map_err(|_| expense_staff_port_unavailable())?,
                end_date: row
                    .try_get("end_date")
                    .map_err(|_| expense_staff_port_unavailable())?,
            }))
        })
    }
}

/// Owner Pg route port on the caller's connection: the retained
/// modern `expense_route` over the owner department port, mapped
/// to the application route shape (first stage wins on submit;
/// the stage label falls back to the step authority exactly as
/// the preview route assembly in `postgres.rs` does).
#[derive(Clone, Copy, Debug, Default)]
pub struct PgExpenseCommandRoute;

impl PgExpenseCommandRoute {
    pub fn new() -> Self {
        Self
    }
}

impl app::ExpenseRoutePort for PgExpenseCommandRoute {
    fn route<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
        claimant_user_id: &'a str,
        prepared_by: &'a [String],
        request_kind: &'a str,
    ) -> app::ExpenseCommandFuture<'a, app::ExpenseRoute, BusinessError> {
        let kind = SpendingKind::parse(request_kind).ok_or_else(invalid);
        Box::pin(async move {
            let kind = kind?;
            let Some(connection) = unit else {
                return Err(expense_route_port_unavailable());
            };
            let mut department = PgExpenseDepartmentPort;
            let route = expense_route(
                connection,
                &mut department,
                company_id,
                claimant_user_id,
                prepared_by,
                false,
                kind,
                TimestampMillis::new(now_ms()),
            )
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => expense_route_port_unavailable(),
            })?;
            Ok(app::ExpenseRoute {
                steps: route
                    .steps
                    .into_iter()
                    .map(|step| app::ExpenseRouteStep {
                        user_id: step.user_id,
                        authority: step.authority,
                        candidate_user_ids: step.candidate_user_ids,
                        required_role: step.required_role,
                        stage: step.stage,
                        snapshot: step.snapshot,
                    })
                    .collect(),
                branch_id: route.scope.branch_id,
                department_id: route.scope.department_id,
                blocked_reason: route.blocked_reason,
            })
        })
    }
}

/// Production command port. Cross-owner write ports are factories
/// (one fresh `&mut` port per command attempt, mirroring the leave
/// backend); composition binds the real Workflow/Files/Finance
/// bridges at mount time.
pub struct PgExpenseCommandPort<A, E, T, N>
where
    A: app::ExpenseApprovalPort + 'static,
    E: app::ExpenseEvidencePort + 'static,
    T: app::ExpenseSettlementPort + 'static,
    N: app::ExpensePaymentNotifyPort + 'static,
{
    pool: DatabasePool,
    resolve_actor: ExpenseActorResolver,
    approval: Arc<dyn Fn() -> A + Send + Sync>,
    evidence: Arc<dyn Fn() -> E + Send + Sync>,
    settlement: Arc<dyn Fn() -> T + Send + Sync>,
    notify: Arc<dyn Fn() -> N + Send + Sync>,
}

impl<A, E, T, N> PgExpenseCommandPort<A, E, T, N>
where
    A: app::ExpenseApprovalPort + 'static,
    E: app::ExpenseEvidencePort + 'static,
    T: app::ExpenseSettlementPort + 'static,
    N: app::ExpensePaymentNotifyPort + 'static,
{
    pub fn new(
        pool: DatabasePool,
        resolve_actor: ExpenseActorResolver,
        approval: impl Fn() -> A + Send + Sync + 'static,
        evidence: impl Fn() -> E + Send + Sync + 'static,
        settlement: impl Fn() -> T + Send + Sync + 'static,
        notify: impl Fn() -> N + Send + Sync + 'static,
    ) -> Self {
        Self {
            pool,
            resolve_actor,
            approval: Arc::new(approval),
            evidence: Arc::new(evidence),
            settlement: Arc::new(settlement),
            notify: Arc::new(notify),
        }
    }
}

/// Command port with the fail-closed cross ports: draft create /
/// update execute for real; every branch needing Workflow, Files
/// or Finance writes fails closed until composition binds bridges.
pub type PgExpenseCommandPortDefault = PgExpenseCommandPort<
    app::NoExpenseApprovalPort,
    app::NoExpenseEvidencePort,
    app::NoExpenseSettlementPort,
    app::NoExpensePaymentNotifyPort,
>;

/// Exact constructor for the composition mount step.
pub fn pg_expense_command_port(
    pool: DatabasePool,
    resolve_actor: ExpenseActorResolver,
) -> Arc<dyn ExpenseCommandPort> {
    Arc::new(PgExpenseCommandPort::new(
        pool,
        resolve_actor,
        || app::NoExpenseApprovalPort,
        || app::NoExpenseEvidencePort,
        || app::NoExpenseSettlementPort,
        || app::NoExpensePaymentNotifyPort,
    ))
}

fn write_json<T: serde::Serialize>(result: T) -> Result<Value, BusinessError> {
    serde_json::to_value(result).map_err(|_| invalid())
}

impl<A, E, T, N> PgExpenseCommandPort<A, E, T, N>
where
    A: app::ExpenseApprovalPort + 'static,
    E: app::ExpenseEvidencePort + 'static,
    T: app::ExpenseSettlementPort + 'static,
    N: app::ExpensePaymentNotifyPort + 'static,
{
    /// Command on a caller-owned connection with a sealed actor already
    /// resolved by composition (the authorizer path; the leave
    /// `command_on` twin). The caller owns the serializable transaction.
    pub async fn execute_on(
        &self,
        connection: &mut PgConnection,
        workforce: &WorkforceCommandActor,
        path: &ExpensePath,
        body: &Value,
        key: &str,
    ) -> Result<Value, BusinessError> {
        business(
            Self::run_on(
                &self.approval,
                &self.evidence,
                &self.settlement,
                &self.notify,
                connection,
                workforce,
                path,
                body,
                key,
            )
            .await,
        )
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_on(
        approval: &Arc<dyn Fn() -> A + Send + Sync>,
        evidence: &Arc<dyn Fn() -> E + Send + Sync>,
        settlement: &Arc<dyn Fn() -> T + Send + Sync>,
        notify: &Arc<dyn Fn() -> N + Send + Sync>,
        connection: &mut PgConnection,
        workforce: &WorkforceCommandActor,
        path: &ExpensePath,
        body: &Value,
        key: &str,
    ) -> Result<Value, PgTransactionError<BusinessError>> {
        // AI request is diverted to `ExpenseAiPort` by the router
        // and AI status is a GET read; neither is a command.
        if matches!(path, ExpensePath::AiStatus(_) | ExpensePath::RequestAi(_)) {
            return Err(not_found().into());
        }
        let now = TimestampMillis::new(now_ms());
        let command_key = CommandKey::new(key)?;
        use app::ExpenseCommandRepository as _;
        let mut repo = PgExpenseCommand::new(connection, workforce);
        let mut staff = PgExpenseCommandStaff::new();
        let mut route = PgExpenseCommandRoute::new();
        let mut approval_port = approval();
        let mut evidence_port = evidence();
        let mut settlement_port = settlement();
        let mut notify_port = notify();
        let value = match path {
                            ExpensePath::Root => write_json(
                                app::save_expense(
                                    &workforce,
                                    None,
                                    &body,
                                    &command_key,
                                    &mut repo,
                                    &mut staff,
                                    now,
                                )
                                .await?,
                            )?,
                            ExpensePath::Detail(id) => write_json(
                                app::save_expense(
                                    &workforce,
                                    Some(id),
                                    &body,
                                    &command_key,
                                    &mut repo,
                                    &mut staff,
                                    now,
                                )
                                .await?,
                            )?,
                            ExpensePath::Submit(id) => {
                                let body = with_field(&body, "action", "submit");
                                write_json(
                                    app::submit_expense(
                                        &workforce,
                                        id,
                                        &body,
                                        &command_key,
                                        &mut repo,
                                        &mut staff,
                                        &mut route,
                                        &mut approval_port,
                                        &mut evidence_port,
                                        now,
                                    )
                                    .await?,
                                )?
                            }
                            ExpensePath::Accounting(id) => write_json(
                                app::save_expense_accounting(
                                    &workforce,
                                    id,
                                    &body,
                                    &command_key,
                                    &mut repo,
                                    &mut approval_port,
                                    now,
                                )
                                .await?,
                            )?,
                            ExpensePath::Payments(id) => write_json(
                                app::prepare_expense_payment(
                                    &workforce,
                                    id,
                                    &body,
                                    &command_key,
                                    &mut repo,
                                    &mut approval_port,
                                    now,
                                )
                                .await?,
                            )?,
                            ExpensePath::PaymentSave(expense_id, draft_id) => write_json(
                                app::save_expense_payment(
                                    &workforce,
                                    expense_id,
                                    draft_id,
                                    &body,
                                    &command_key,
                                    &mut repo,
                                    &mut approval_port,
                                    &mut evidence_port,
                                    &mut settlement_port,
                                    now,
                                )
                                .await?,
                            )?,
                            ExpensePath::PaymentCancel(expense_id, draft_id) => write_json(
                                app::cancel_expense_payment(
                                    &workforce,
                                    expense_id,
                                    draft_id,
                                    &body,
                                    &command_key,
                                    &mut repo,
                                    &mut approval_port,
                                    now,
                                )
                                .await?,
                            )?,
                            ExpensePath::PaymentConfirm(expense_id, draft_id) => {
                                // The retained confirm derives the expense
                                // from the draft; keep the path expense id
                                // authoritative as the retired route did.
                                if let Some(draft) =
                                    repo.payment_draft(&workforce.company_id, draft_id).await?
                                    && draft.expense_id != *expense_id
                                {
                                    return Err(expense_not_found("PAYMENT_DRAFT_NOT_FOUND").into());
                                }
                                write_json(
                                    app::confirm_expense_payment(
                                        &workforce,
                                        draft_id,
                                        &body,
                                        &command_key,
                                        &mut repo,
                                        &mut approval_port,
                                        &mut evidence_port,
                                        &mut settlement_port,
                                        &mut notify_port,
                                        now,
                                    )
                                    .await?,
                                )?
                            }
                            ExpensePath::PaymentSlipRevoke(expense_id, draft_id, attachment_id) => {
                                let body = with_field(&body, "attachmentId", attachment_id);
                                write_json(
                                    app::remove_payment_slip(
                                        &workforce,
                                        expense_id,
                                        draft_id,
                                        &body,
                                        &command_key,
                                        &mut repo,
                                        &mut evidence_port,
                                        super::cross_ports::expense_attachments_read_only(),
                                        now,
                                    )
                                    .await?,
                                )?
                            }
                            ExpensePath::Decision(id, super::domain::Decision::Approve) => {
                                write_json(
                                    app::decide_expense(
                                        &workforce,
                                        id,
                                        &body,
                                        &command_key,
                                        true,
                                        &mut repo,
                                        &mut approval_port,
                                        now,
                                    )
                                    .await?,
                                )?
                            }
                            ExpensePath::Decision(id, super::domain::Decision::Reject) => {
                                write_json(
                                    app::decide_expense(
                                        &workforce,
                                        id,
                                        &body,
                                        &command_key,
                                        false,
                                        &mut repo,
                                        &mut approval_port,
                                        now,
                                    )
                                    .await?,
                                )?
                            }
                            ExpensePath::Decision(id, super::domain::Decision::Cancel) => {
                                let body = with_field(&body, "action", "cancel");
                                write_json(
                                    app::cancel_expense(
                                        &workforce,
                                        id,
                                        &body,
                                        &command_key,
                                        &mut repo,
                                        &mut approval_port,
                                        now,
                                    )
                                    .await?,
                                )?
                            }
                            ExpensePath::Reverse(id) => write_json(
                                app::reverse_expense(
                                    &workforce,
                                    id,
                                    &body,
                                    &command_key,
                                    &mut repo,
                                    &mut settlement_port,
                                    now,
                                )
                                .await?,
                            )?,
                            ExpensePath::Post(id) => write_json(
                                app::post_expense(
                                    &workforce,
                                    id,
                                    &body,
                                    &command_key,
                                    &mut repo,
                                    &mut evidence_port,
                                    &mut settlement_port,
                                    now,
                                )
                                .await?,
                            )?,
                            ExpensePath::AttachmentRevoke(id, attachment_id) => {
                                let body = with_field(&body, "attachmentId", attachment_id);
                                write_json(
                                    app::remove_expense_attachment(
                                        &workforce,
                                        id,
                                        &body,
                                        &command_key,
                                        &mut repo,
                                        &mut evidence_port,
                                        super::cross_ports::expense_attachments_read_only(),
                                        now,
                                    )
                                    .await?,
                                )?
                            }
                            ExpensePath::AiStatus(_) | ExpensePath::RequestAi(_) => {
                                return Err(not_found().into());
                            }
        };
        Ok(value)
    }
}

impl<A, E, T, N> ExpenseCommandPort for PgExpenseCommandPort<A, E, T, N>
where
    A: app::ExpenseApprovalPort + 'static,
    E: app::ExpenseEvidencePort + 'static,
    T: app::ExpenseSettlementPort + 'static,
    N: app::ExpensePaymentNotifyPort + 'static,
{
    /// Pool-owning path: the resolver mints the sealed actor from the
    /// header actor, then the command runs in its own serializable
    /// unit. `host`/`headers` are unused here (the authorizer-backed
    /// composition wrapper calls `execute_on` instead).
    fn execute<'a>(
        &'a self,
        _host: &'a str,
        _headers: &'a erpx_platform_runtime_server::public::http_support::HeaderMap,
        actor: &'a ExpenseActor,
        path: &'a ExpensePath,
        body: &'a Value,
        key: &'a str,
    ) -> OwnerFuture<'a, Value> {
        let actor = actor.clone();
        let path = path.clone();
        let body = body.clone();
        let key = key.to_owned();
        let pool = self.pool.clone();
        let resolve_actor = self.resolve_actor.clone();
        let approval = self.approval.clone();
        let evidence = self.evidence.clone();
        let settlement = self.settlement.clone();
        let notify = self.notify.clone();
        Box::pin(async move {
            let now = TimestampMillis::new(now_ms());
            let workforce = resolve_actor(&actor, now.get())?;
            let unit = PgUnitOfWork::new(pool);
            business(
                unit.run::<_, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let workforce = workforce.clone();
                        let path = path.clone();
                        let body = body.clone();
                        let key = key.clone();
                        let approval = approval.clone();
                        let evidence = evidence.clone();
                        let settlement = settlement.clone();
                        let notify = notify.clone();
                        Box::pin(async move {
                            PgExpenseCommandPort::<A, E, T, N>::run_on(
                                &approval,
                                &evidence,
                                &settlement,
                                &notify,
                                connection,
                                &workforce,
                                &path,
                                &body,
                                &key,
                            )
                            .await
                        })
                    },
                )
                .await,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_field_inserts_path_authoritative_value() {
        let body = json!({"expectedVersion": 3});
        assert_eq!(
            with_field(&body, "action", "submit"),
            json!({"expectedVersion": 3, "action": "submit"})
        );
        // Path wins over a conflicting body field, matching the
        // retired route where the action came from the URL.
        let body = json!({"action": "cancel", "attachmentId": "other"});
        assert_eq!(
            with_field(&body, "action", "submit")["action"],
            json!("submit")
        );
        assert_eq!(
            with_field(&body, "attachmentId", "att-1")["attachmentId"],
            json!("att-1")
        );
        // Non-object bodies are left for the parser to reject.
        assert_eq!(with_field(&json!([]), "action", "submit"), json!([]));
        assert_eq!(with_field(&Value::Null, "action", "submit"), Value::Null);
    }
}
