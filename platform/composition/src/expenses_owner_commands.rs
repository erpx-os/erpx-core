//! Self-contained native R3 expenses composition slice (OC596 packet
//! ranking: approval bridge → evidence facts → evidence remove →
//! settlement).
//!
//! `mount` registers one authorizer-backed command port per Holding
//! with a Company binding: commands parse the Account proof from the
//! request headers, resolve the sealed work context through
//! `HoldingWorkAuthorizer` (selected assignment; canonical headers
//! required for mutations), mint the `WorkforceCommandActor` from the
//! resolved context (the leave `command_actor` twin), and run the
//! owner command core on that authorizer connection via
//! `PgExpenseCommandPort::execute_on`. The header-derived
//! `ExpenseActor` is cross-checked against the proven session user
//! and assignment. Reads (list/detail/options/preview/AI status)
//! keep the header-actor owner ports, which are already real.
//!
//! Cross-owner bridges bound here:
//! * approval — `WorkflowExpenseApprovalPort` forwarding 1:1 to the
//!   landed Workflow owner ports (`open_owner_approval`,
//!   `prepare_owner_decision_override_with_next_recipients` /
//!   `prepare_owner_decision_with_evidence_and_next_recipients`,
//!   `close_owner_approvals`);
//! * evidence — people-local facts/binding reads are bound inside
//!   the owner bridge; removal binds the real Files port
//!   (`PgExpenseEvidenceRemovePort`: withdraw link, audit event,
//!   revoke attachment, in retained order);
//! * settlement — composition-only `FinanceExpenseSettlement`
//!   forwarding 1:1 to the Finance-owned settlement fns
//!   (`expense_payable`, `post_expense_payable`,
//!   `confirm_expense_payment`, `reverse_expense_posting`); no
//!   finance SQL lives here. A missing caller unit still fails
//!   closed with `EXPENSE_SETTLEMENT_PORT_UNAVAILABLE`.
//!
//! Lead integration line:
//!
//! `router = crate::expenses_owner_commands::mount(router, config, pools)?;`

use crate::private_development_api::DevelopmentApiConfiguration;
use axum::{
    Router,
    body::{Body, to_bytes},
    extract::{Request, State},
    http::{Method, header},
    middleware::{self, Next},
    response::Response,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience, SystemAccountClock,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest, WorkPermissionRequirement,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_people_payroll_server::public::expense::{
    ExpenseCommandFuture, ExpensePayable, ExpensePaymentNotice, ExpensePaymentNotifyPort,
    ExpensePaymentSettlement, ExpensePaymentSettlementRequest, ExpensePostingRequest,
    ExpensePostingSettlement, ExpenseReversalRequest, ExpenseReversalSettlement,
    ExpenseSettlementPort, expense_payment_notify_port_unavailable,
    expense_settlement_port_unavailable,
};
use erpx_operations_server::public::staff_tasks::notify_staff_record;
use erpx_finance_server::public::expense_settlement::{
    ConfirmExpensePaymentRequest as FinanceConfirmRequest,
    PostExpensePayableRequest, ReverseExpensePostingRequest as FinanceReverseRequest,
    confirm_expense_payment, expense_payable, post_expense_payable, reverse_expense_posting,
};
use erpx_people_payroll_server::public::assistant_quota_sql::expense_authority_snapshot;
use erpx_people_payroll_server::public::expense_ports::{
    PgExpenseDepartmentPort, PgExpenseIdentityPort,
};
use erpx_people_payroll_server::public::expense_route::{
    PoolInstanceFact, PoolStepFact, expense_pool_candidates,
};
use erpx_people_payroll_server::public::native_r3_expenses::{
    ExpenseActor, ExpenseApprovalOpenStep, ExpenseCommandPort, ExpenseCrossPorts, ExpensePath,
    ExpensePorts, ExpenseTarget,
    ExpenseWorkflowApprovalPort, ExpenseWorkflowCloseRequest, ExpenseWorkflowDecisionOutcome,
    ExpenseWorkflowOpenRequest, ExpenseWorkflowPrepareRequest, NativeExpensePreview,
    OwnerFuture, PgExpenseAiAllowed, PgExpenseAiStatus,
    PgExpenseApproval, PgExpenseApprovalBridge, PgExpenseAttachmentsFlags, PgExpenseCommandPort,
    PgExpenseDepartment, PgExpenseEvidenceBridge, PgExpenseEvidencePromotePort,
    PgExpenseEvidenceRemovePort,
    PgExpenseHeartbeat, PgExpenseOptions,
    PgExpenseOwnerRead, PgExpensePayers, PgExpensePeople, PgExpensePreviewRoute,
    PgExpenseProvider, PgExpensePurchase, PgExpenseStaff, router_with_ports,
};
use erpx_people_payroll_server::public::workforce::WorkforceCommandActor;
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use erpx_workflow_server::public::approval_decision_guards::{
    ApprovalDecisionGuardFacts, stage_and_execute_decision_guards,
};
use erpx_workflow_server::public::approval_open_guards::{
    ApprovalOpenGuardFacts, stage_and_execute_open_guards,
};
use erpx_workflow_server::public::approval_planning::{
    CloseOwnerApprovals, DecisionOverride, OpenOwnerApproval, PrepareOwnerDecision,
    StaffApprovalStep, close_owner_approvals, current_approval, open_owner_approval,
    prepare_owner_decision_override_with_next_recipients,
    prepare_owner_decision_with_evidence_and_next_recipients,
};
use erpx_workflow_server::public::workflow_wave3::{WorkflowWave3Statement, assertion_statement};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
use std::{
    collections::BTreeSet,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_EXPENSES_BACKEND_UNAVAILABLE",
        "The native expenses backend is unavailable.",
    )
}

fn missing_context() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "EXPENSES_CONTEXT_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn now_ms() -> Result<i64, BusinessError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .map_err(|_| unavailable())
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your selected work context changed. Review the current workspace and role.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// 64-hex SHA-256 over the canonical selection facts (the
/// `leave_r3::work_context_for` twin): the owner domain requires
/// exactly this shape and binds idempotency hashes to it.
#[allow(clippy::too_many_arguments)]
fn work_context_for(
    user_id: &str,
    holding_id: &str,
    company_id: &str,
    assignment_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    revision: i64,
    assignment_version: i64,
    role_revision: i64,
) -> String {
    let canonical = serde_json::json!({
        "assignmentId": assignment_id,
        "assignmentVersion": assignment_version,
        "branchId": branch_id,
        "companyId": company_id,
        "departmentId": department_id,
        "holdingId": holding_id,
        "revision": revision,
        "roleRevision": role_revision,
        "userId": user_id,
    })
    .to_string();
    hex::encode(Sha256::digest(canonical.as_bytes()))
}

/// Mint the owner command actor from a sealed authorizer context,
/// bound to the header-derived actor the router already resolved.
fn command_actor(
    current: &AuthorizedWorkContext,
    holding: &HoldingId,
    company: &CompanyId,
    header: &ExpenseActor,
) -> Result<WorkforceCommandActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    if current.holding_id() != holding
        || workspace.company_id != *company
        || current.user_id().as_str() != header.user_id
        || assignment.id.as_str() != header.assignment_id
    {
        return Err(missing_context());
    }
    if current.expires_at() <= now_ms()? {
        return Err(changed());
    }
    if assignment.role.is_empty() {
        return Err(unavailable());
    }
    let metadata = current.command_iam_metadata();
    Ok(WorkforceCommandActor {
        user_id: current.user_id().as_str().to_owned(),
        holding_id: current.holding_id().clone(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace.branch_id.clone(),
        department_id: workspace.department_id.clone(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        permissions: metadata.permissions.clone(),
        work_context: work_context_for(
            current.user_id().as_str(),
            current.holding_id().as_str(),
            workspace.company_id.as_str(),
            assignment.id.as_str(),
            workspace.branch_id.as_ref().map(|value| value.as_str()),
            workspace.department_id.as_ref().map(|value| value.as_str()),
            selected.revision(),
            assignment.version,
            selected.role_revision(),
        ),
        expires_at: current.expires_at(),
        beta: current.beta(),
    })
}

/// Explicit requested workspace path selectors only (the leave
/// `scope_slugs` twin); the authorizer resolves their actual current
/// lineage after the Account proof.
fn scope_slugs(headers: &HeaderMap) -> Result<(Option<String>, Option<String>), BusinessError> {
    let slug = |key: &'static str| -> Result<Option<String>, BusinessError> {
        unique_request_header(headers, key)?
            .map(|value| {
                if value.is_empty()
                    || value.len() > 128
                    || !value.bytes().all(|byte| {
                        byte.is_ascii_lowercase()
                            || byte.is_ascii_digit()
                            || matches!(byte, b'-' | b'_')
                    })
                {
                    return Err(missing_context());
                }
                Ok(value.to_owned())
            })
            .transpose()
    };
    Ok((
        slug("x-erpx-workspace-branch")?,
        slug("x-erpx-workspace-department")?,
    ))
}

struct DecisionStepRow {
    id: String,
    ordinal: i64,
    approver_user_id: String,
    authority: String,
    required_role: Option<String>,
    stage: Option<String>,
    state: String,
    approver_pool_json: Option<String>,
    route_snapshot_json: Option<String>,
}

fn pooled(pool: &Option<String>) -> bool {
    pool.as_deref().is_some_and(|value| !value.is_empty())
}

fn pool_ids(raw: Option<&str>) -> Vec<String> {
    raw.and_then(|value| serde_json::from_str::<Vec<String>>(value).ok())
        .unwrap_or_default()
}

fn current_step<'a>(steps: &'a [DecisionStepRow], ordinal: i64) -> Option<&'a DecisionStepRow> {
    steps.iter().find(|step| step.ordinal == ordinal)
}

fn has_next(steps: &[DecisionStepRow], ordinal: i64) -> bool {
    steps
        .iter()
        .any(|step| step.ordinal > ordinal && step.state == "pending")
}

struct LoadedDecisionFacts {
    instance_id: String,
    instance_version: i64,
    requester: String,
    assignee: Option<String>,
    branch: Option<String>,
    department: Option<String>,
    step: StaffApprovalStep,
    step_id: String,
    step_ordinal: i64,
    pool_present: bool,
    record_version: i64,
    has_next: bool,
    next_step: Option<PoolStepFact>,
    next_pool_present: bool,
    pool_steps: Vec<PoolStepFact>,
    authority_guard: Option<WorkflowWave3Statement>,
}

fn pool_step(step: &DecisionStepRow) -> PoolStepFact {
    PoolStepFact {
        ordinal: step.ordinal,
        approver_user_id: step.approver_user_id.clone(),
        state: step.state.clone(),
        stage: step.stage.clone(),
        required_role: step.required_role.clone(),
        candidate_user_ids: pool_ids(step.approver_pool_json.as_deref()),
        snapshot: Some(
            serde_json::from_str(step.route_snapshot_json.as_deref().unwrap_or("{}"))
                .unwrap_or(Value::Null),
        ),
    }
}

async fn load_decision_facts(
    connection: &mut PgConnection,
    request: &ExpenseWorkflowPrepareRequest,
) -> Result<LoadedDecisionFacts, BusinessError> {
    let instance = sqlx::query(
        "SELECT id,branch_id,department_id,requester_user_id,assignee_user_id,state,current_step,version \
         FROM approval_instances WHERE record_type=$1 AND record_id=$2 AND company_id=$3 \
         ORDER BY insertion_order DESC LIMIT 1",
    )
    .bind(&request.kind)
    .bind(&request.record_id)
    .bind(&request.company_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?
    .ok_or_else(unavailable)?;
    let instance_id: String = instance.try_get("id").map_err(|_| unavailable())?;
    let current_step_ordinal: i64 = instance
        .try_get("current_step")
        .map_err(|_| unavailable())?;
    let steps = sqlx::query(
        "SELECT id,ordinal,approver_user_id,authority,required_role,stage,state,approver_pool_json,route_snapshot_json \
         FROM approval_steps WHERE instance_id=$1 ORDER BY ordinal LIMIT 100",
    )
    .bind(&instance_id)
    .fetch_all(&mut *connection)
    .await
    .map_err(|_| unavailable())?
    .iter()
    .map(|row| {
        Ok(DecisionStepRow {
            id: row.try_get("id").map_err(|_| unavailable())?,
            ordinal: row.try_get("ordinal").map_err(|_| unavailable())?,
            approver_user_id: row
                .try_get("approver_user_id")
                .map_err(|_| unavailable())?,
            authority: row.try_get("authority").map_err(|_| unavailable())?,
            required_role: row.try_get("required_role").map_err(|_| unavailable())?,
            stage: row.try_get("stage").map_err(|_| unavailable())?,
            state: row.try_get("state").map_err(|_| unavailable())?,
            approver_pool_json: row
                .try_get("approver_pool_json")
                .map_err(|_| unavailable())?,
            route_snapshot_json: row
                .try_get("route_snapshot_json")
                .map_err(|_| unavailable())?,
        })
    })
    .collect::<Result<Vec<DecisionStepRow>, BusinessError>>()?;
    let current = current_step(&steps, current_step_ordinal).ok_or_else(unavailable)?;
    let record_version: i64 = sqlx::query_scalar::<_, i64>(
        "SELECT version FROM finance_expenses WHERE id=$1 AND company_id=$2",
    )
    .bind(&request.record_id)
    .bind(&request.company_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?
    .ok_or_else(unavailable)?;
    let authority_guard = if request.kind == "expense" {
        let snapshot = expense_authority_snapshot(connection, &request.company_id)
            .await
            .map_err(business)?;
        let mut binds: Vec<Value> = snapshot
            .args
            .iter()
            .map(|arg| Value::String(arg.clone()))
            .collect();
        binds.push(Value::String(snapshot.snapshot.clone()));
        Some(assertion_statement(
            &request.key,
            "expense-authority-snapshot",
            &snapshot.condition,
            binds,
        )?)
    } else {
        None
    };
    let pool_steps: Vec<PoolStepFact> = steps.iter().map(pool_step).collect();
    let next_row = steps
        .iter()
        .filter(|step| step.ordinal > current.ordinal && step.state == "pending")
        .min_by_key(|step| step.ordinal);
    let next_pool_present = next_row.is_some_and(|step| pooled(&step.approver_pool_json));
    let next_step = next_row.map(pool_step);
    Ok(LoadedDecisionFacts {
        instance_id,
        instance_version: instance.try_get("version").map_err(|_| unavailable())?,
        requester: instance
            .try_get("requester_user_id")
            .map_err(|_| unavailable())?,
        assignee: instance
            .try_get("assignee_user_id")
            .map_err(|_| unavailable())?,
        branch: instance.try_get("branch_id").map_err(|_| unavailable())?,
        department: instance
            .try_get("department_id")
            .map_err(|_| unavailable())?,
        step: StaffApprovalStep {
            user_id: current.approver_user_id.clone(),
            authority: current.authority.clone(),
            candidate_user_ids: pool_ids(current.approver_pool_json.as_deref()),
            required_role: current.required_role.clone(),
            stage: current.stage.clone(),
            snapshot_json: current.route_snapshot_json.clone(),
        },
        step_id: current.id.clone(),
        step_ordinal: current.ordinal,
        pool_present: pooled(&current.approver_pool_json),
        record_version,
        has_next: has_next(&steps, current.ordinal),
        next_step,
        next_pool_present,
        pool_steps,
        authority_guard,
    })
}

async fn live_next_recipients(
    connection: &mut PgConnection,
    request: &ExpenseWorkflowPrepareRequest,
    loaded: &LoadedDecisionFacts,
) -> Result<Vec<String>, BusinessError> {
    if !request.approve || request.kind != "expense" || !loaded.next_pool_present {
        return Ok(Vec::new());
    }
    let Some(next) = &loaded.next_step else {
        return Ok(Vec::new());
    };
    let instance = PoolInstanceFact {
        record_id: request.record_id.clone(),
        company_id: request.company_id.clone(),
        branch_id: loaded.branch.clone(),
        department_id: loaded.department.clone(),
    };
    let pool_steps: Vec<PoolStepFact> = loaded
        .pool_steps
        .iter()
        .map(|step| {
            if step.ordinal == loaded.step_ordinal {
                PoolStepFact {
                    state: "approved".to_owned(),
                    approver_user_id: request.user_id.clone(),
                    ..step.clone()
                }
            } else {
                step.clone()
            }
        })
        .collect();
    let mut department = PgExpenseDepartmentPort;
    let mut identities = PgExpenseIdentityPort;
    expense_pool_candidates(
        connection,
        &mut department,
        &mut identities,
        &instance,
        next,
        &pool_steps,
        TimestampMillis::new(request.now),
    )
    .await
    .map_err(business)
}

/// Composition binding of the owner narrow Workflow approval port:
/// converts each mirror request 1:1 into the landed Workflow owner
/// port call and propagates `BusinessError` unchanged (no route or
/// authority logic lives here; the Workflow ports own the
/// instance/step/decision rows on the caller's transaction). The
/// decision arm stages and executes the retained decision guards on
/// the same transaction before the decide writes, from facts loaded
/// from the persisted instance/step rows. `kind` is fixed
/// `"expense"` by the owner bridge.
#[derive(Clone, Copy, Debug, Default)]
struct WorkflowExpenseApprovalPort;

fn open_guard_facts<'a>(
    request: &'a ExpenseWorkflowOpenRequest,
    steps: &'a [StaffApprovalStep],
) -> ApprovalOpenGuardFacts<'a> {
    ApprovalOpenGuardFacts {
        key: &request.key,
        company_id: &request.company_id,
        branch_id: request.branch_id.as_deref(),
        department_id: request.department_id.as_deref(),
        kind: &request.kind,
        record_id: &request.record_id,
        phase: &request.phase,
        record_version: request.record_version,
        now: request.now,
        checks: &[],
        steps,
    }
}

fn open_steps(request: &ExpenseWorkflowOpenRequest) -> Vec<StaffApprovalStep> {
    request
        .steps
        .iter()
        .map(|step: &ExpenseApprovalOpenStep| StaffApprovalStep {
            user_id: step.user_id.clone(),
            authority: step.authority.clone(),
            candidate_user_ids: step.candidate_user_ids.clone(),
            required_role: step.required_role.clone(),
            stage: step.stage.clone(),
            snapshot_json: step.snapshot_json.clone(),
        })
        .collect()
}

fn open_blocked(request: &ExpenseWorkflowOpenRequest) -> bool {
    request
        .blocked_reason
        .as_deref()
        .is_some_and(|reason| !reason.is_empty())
}

fn open_replay(instance_id: &str, key: &str) -> bool {
    instance_id == format!("approval-{key}")
}

async fn stage_expense_open_guards(
    connection: &mut PgConnection,
    request: &ExpenseWorkflowOpenRequest,
    steps: &[StaffApprovalStep],
) -> Result<(), BusinessError> {
    if steps.is_empty() || open_blocked(request) {
        return Ok(());
    }
    let current = current_approval(
        connection,
        &request.company_id,
        &request.kind,
        &request.record_id,
    )
    .await?;
    if current.is_some_and(|instance| open_replay(&instance.id, &request.key)) {
        return Ok(());
    }
    let facts = open_guard_facts(request, steps);
    stage_and_execute_open_guards(
        connection,
        &crate::approval_open_policy::OwnerPolicy,
        &facts,
    )
    .await?;
    Ok(())
}

impl ExpenseWorkflowApprovalPort for WorkflowExpenseApprovalPort {
    fn open_owner<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a ExpenseWorkflowOpenRequest,
    ) -> PgWorkFuture<'a, String, BusinessError> {
        Box::pin(async move {
            let steps = open_steps(request);
            stage_expense_open_guards(connection, request, &steps).await?;
            let input = OpenOwnerApproval {
                key: &request.key,
                company_id: &request.company_id,
                branch_id: request.branch_id.as_deref(),
                department_id: request.department_id.as_deref(),
                record_id: &request.record_id,
                phase: &request.phase,
                requester_user_id: &request.requester_user_id,
                assignee_user_id: request.assignee_user_id.as_deref(),
                record_version: request.record_version,
                steps: &steps,
                now: request.now,
                kind: &request.kind,
                blocked_reason: request.blocked_reason.as_deref(),
            };
            open_owner_approval(connection, input)
                .await
                .map_err(PgTransactionError::from)
        })
    }

    fn prepare_owner<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a ExpenseWorkflowPrepareRequest,
    ) -> PgWorkFuture<'a, ExpenseWorkflowDecisionOutcome, BusinessError> {
        Box::pin(async move {
            let loaded = load_decision_facts(connection, request).await?;
            let next_recipients = live_next_recipients(connection, request, &loaded).await?;
            let facts = ApprovalDecisionGuardFacts {
                key: &request.key,
                company_id: &request.company_id,
                kind: &request.kind,
                record_id: &request.record_id,
                actor_user_id: &request.user_id,
                actor_assignment_id: &request.assignment_id,
                actor_role: &request.role,
                approve: request.approve,
                is_override: request.override_decision,
                instance_id: &loaded.instance_id,
                instance_version: loaded.instance_version,
                instance_requester_user_id: &loaded.requester,
                instance_assignee_user_id: loaded.assignee.as_deref(),
                instance_branch_id: loaded.branch.as_deref(),
                instance_department_id: loaded.department.as_deref(),
                step: &loaded.step,
                step_id: &loaded.step_id,
                step_ordinal: loaded.step_ordinal,
                step_pool_present: loaded.pool_present,
                record_version: loaded.record_version,
                now: request.now,
                authority_snapshot_guard: loaded.authority_guard.clone(),
                has_next: loaded.has_next,
                next_recipients: &next_recipients,
            };
            stage_and_execute_decision_guards(
                connection,
                &crate::approval_open_policy::OwnerPolicy,
                &crate::approval_decision_policy::OwnerPolicy,
                &facts,
            )
            .await?;
            let decision = if request.override_decision {
                prepare_owner_decision_override_with_next_recipients(
                    connection,
                    PrepareOwnerDecision {
                        company_id: &request.company_id,
                        user_id: &request.user_id,
                        role: &request.role,
                        key: &request.key,
                        record_id: &request.record_id,
                        approve: request.approve,
                        note: &request.note,
                        expected_version: request.expected_version,
                        now: request.now,
                        kind: &request.kind,
                    },
                    DecisionOverride {
                        can_override: request.can_override,
                        evidence_json: &request.evidence_json,
                    },
                    &next_recipients,
                )
                .await?
            } else {
                prepare_owner_decision_with_evidence_and_next_recipients(
                    connection,
                    PrepareOwnerDecision {
                        company_id: &request.company_id,
                        user_id: &request.user_id,
                        role: &request.role,
                        key: &request.key,
                        record_id: &request.record_id,
                        approve: request.approve,
                        note: &request.note,
                        expected_version: request.expected_version,
                        now: request.now,
                        kind: &request.kind,
                    },
                    &request.evidence_json,
                    &next_recipients,
                )
                .await?
            };
            Ok(ExpenseWorkflowDecisionOutcome {
                final_decision: decision.final_decision,
                phase: decision.phase,
            })
        })
    }

    fn close_owner<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a ExpenseWorkflowCloseRequest,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            close_owner_approvals(
                connection,
                CloseOwnerApprovals {
                    company_id: &request.company_id,
                    key: &request.key,
                    record_id: &request.record_id,
                    user_id: &request.user_id,
                    reason: &request.reason,
                    expected_version: request.expected_version,
                    now: request.now,
                    kind: &request.kind,
                },
            )
            .await
            .map_err(PgTransactionError::from)
        })
    }
}

/// Finance settlement seam, composition-only (packet §3): the
/// application request structs carry company/holding/actor/command/
/// now, so no people-local mirror is needed. Each method forwards
/// 1:1 to the Finance-owned settlement fn on the caller's unit and
/// propagates `BusinessError` unchanged; a missing unit (a caller
/// without a transaction) fails closed. No finance SQL lives here.
#[derive(Clone, Copy, Debug, Default)]
struct FinanceExpenseSettlement;

impl ExpenseSettlementPort for FinanceExpenseSettlement {
    fn payable<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
        expense_id: &'a str,
    ) -> ExpenseCommandFuture<'a, Option<ExpensePayable>, BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(expense_settlement_port_unavailable());
            };
            Ok(expense_payable(connection, company_id, expense_id)
                .await?
                .map(|facts| ExpensePayable {
                    outstanding_minor: facts.outstanding_minor,
                    total_minor: facts.total_minor,
                }))
        })
    }

    fn post<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        request: &'a ExpensePostingRequest<'a>,
    ) -> ExpenseCommandFuture<'a, ExpensePostingSettlement, BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(expense_settlement_port_unavailable());
            };
            let total_minor = request
                .net_minor
                .checked_add(request.tax_minor)
                .ok_or_else(expense_settlement_port_unavailable)?;
            let (journal_id, invoice_id) = post_expense_payable(
                connection,
                &PostExpensePayableRequest {
                    company_id: request.company_id,
                    holding_id: request.holding_id,
                    actor_user_id: request.actor_user_id,
                    assignment_id: request.assignment_id,
                    expense_id: request.expense_id,
                    period_id: request.period_id,
                    entry_date: request.entry_date,
                    currency: request.currency,
                    net_minor: request.net_minor,
                    tax_minor: request.tax_minor,
                    total_minor,
                    category_account_id: request.category_account_id,
                    person_id: request.person_id,
                    claimant_name: request.claimant_name,
                    merchant: request.merchant,
                    prepared_by: request.prepared_by,
                    approved_by: request.approved_by,
                    command_id: request.command_id,
                    now: request.now,
                },
            )
            .await?;
            Ok(ExpensePostingSettlement {
                journal_id,
                invoice_id,
            })
        })
    }

    fn confirm_payment<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        request: &'a ExpensePaymentSettlementRequest<'a>,
    ) -> ExpenseCommandFuture<'a, ExpensePaymentSettlement, BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(expense_settlement_port_unavailable());
            };
            let (payment_id, outstanding_minor) = confirm_expense_payment(
                connection,
                &FinanceConfirmRequest {
                    company_id: request.company_id,
                    holding_id: request.holding_id,
                    actor_user_id: request.actor_id,
                    assignment_id: request.assignment_id,
                    expense_id: request.expense_id,
                    invoice_id: request.invoice_id,
                    payment_date: request.payment_date,
                    amount_minor: request.amount_minor,
                    reference: request.reference,
                    command_id: request.command_id,
                    now: request.now,
                },
            )
            .await?;
            Ok(ExpensePaymentSettlement {
                payment_id,
                outstanding_minor,
            })
        })
    }

    fn reverse<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        request: &'a ExpenseReversalRequest<'a>,
    ) -> ExpenseCommandFuture<'a, ExpenseReversalSettlement, BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(expense_settlement_port_unavailable());
            };
            let reversal_journal_id = reverse_expense_posting(
                connection,
                &FinanceReverseRequest {
                    company_id: request.company_id,
                    expense_id: request.expense_id,
                    invoice_id: request.invoice_id,
                    journal_id: request.journal_id,
                    period_id: request.period_id,
                    entry_date: request.entry_date,
                    total_minor: request.total_minor,
                    reason: request.reason,
                    command_id: request.command_id,
                    actor_id: request.actor_id,
                    now: request.now,
                },
            )
            .await?;
            Ok(ExpenseReversalSettlement {
                reversal_journal_id,
            })
        })
    }
}

/// Operations claimant notifier for payment confirm: forwards 1:1
/// to the Operations owner writer (deterministic per-command id,
/// TS `notification(...)` retained messages selected by the caller).
struct ExpenseClaimantNotifier;

impl ExpensePaymentNotifyPort for ExpenseClaimantNotifier {
    fn notify_payment<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        request: &'a ExpensePaymentNotice<'a>,
    ) -> ExpenseCommandFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(expense_payment_notify_port_unavailable());
            };
            notify_staff_record(
                connection,
                request.command_id,
                request.company_id,
                request.claimant_user_id,
                "expense",
                request.expense_id,
                request.version,
                request.message,
                request.now,
            )
            .await
        })
    }
}

#[derive(Clone, Copy)]
struct ExpenseSources;

impl HoldingWorkSourcePreparation for ExpenseSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

/// Authoritative per-Holding command port: resolves sealed Account
/// authority through the Holding work authorizer and runs the owner
/// command core on that authorizer connection. The inner Pg port's
/// resolver is fail-closed and never consulted on this path.
struct AuthorizedExpenseCommands {
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    holding: HoldingId,
    company: CompanyId,
    inner: Arc<
        PgExpenseCommandPort<
            PgExpenseApprovalBridge<WorkflowExpenseApprovalPort>,
            PgExpenseEvidenceBridge<PgExpenseEvidenceRemovePort, PgExpenseEvidencePromotePort>,
            FinanceExpenseSettlement,
            ExpenseClaimantNotifier,
        >,
    >,
}

impl AuthorizedExpenseCommands {
    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: WorkPermissionRequirement::SelectedAssignment,
            module: None,
            destination: "people/expenses".into(),
            api: true,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing_context());
        }
        let (branch, department) = scope_slugs(headers)?;
        let captured = CapturedHoldingMutation::capture(headers, branch, department);
        let selection = captured.resolve()?;
        if selection.company_id != self.company {
            return Err(missing_context());
        }
        Ok((inbound.into_proof(), selection))
    }

    fn resolve_context<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
    ) -> OwnerFuture<'a, Value> {
        let parsed = self.context(headers);
        let authorizer = self.authorizer.clone();
        let holding = self.holding.clone();
        let company = self.company.clone();
        Box::pin(async move {
            let (proof, selection) = parsed?;
            authorizer
                .execute_with_sources_deferred(
                    host,
                    proof,
                    move || Ok(selection),
                    Self::access(),
                    ExpenseSources,
                    move |_connection, current| {
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let assignment = selected.assignment();
                        let result = if current.holding_id() != &holding
                            || workspace.company_id != company
                        {
                            Err(missing_context())
                        } else if now_ms().is_err() {
                            Err(unavailable())
                        } else if current.expires_at() <= now_ms().unwrap_or(i64::MAX) {
                            Err(changed())
                        } else {
                            Ok(serde_json::json!({
                                "companyId": workspace.company_id.as_str(),
                                "role": assignment.role.clone(),
                                "permissions": current.command_iam_metadata().permissions,
                            }))
                        };
                        Box::pin(async move { result.map_err(PgTransactionError::Business) })
                    },
                )
                .await
                .map_err(business)
        })
    }
}

impl ExpenseCommandPort for AuthorizedExpenseCommands {
    fn execute<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        actor: &'a ExpenseActor,
        path: &'a ExpensePath,
        body: &'a Value,
        key: &'a str,
    ) -> OwnerFuture<'a, Value> {
        let parsed = self.context(headers);
        let authorizer = self.authorizer.clone();
        let holding = self.holding.clone();
        let company = self.company.clone();
        let inner = self.inner.clone();
        let header_actor = actor.clone();
        let path = path.clone();
        let body = body.clone();
        let key = key.to_owned();
        Box::pin(async move {
            let (proof, selection) = parsed?;
            authorizer
                .execute_with_sources_deferred(
                    host,
                    proof,
                    move || Ok(selection),
                    Self::access(),
                    ExpenseSources,
                    move |connection, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let inner = inner.clone();
                        let header_actor = header_actor.clone();
                        let path = path.clone();
                        let body = body.clone();
                        let key = key.clone();
                        Box::pin(async move {
                            let workforce =
                                command_actor(current, &holding, &company, &header_actor)
                                    .map_err(PgTransactionError::Business)?;
                            inner
                                .execute_on(connection, &workforce, &path, &body, &key)
                                .await
                                .map_err(PgTransactionError::Business)
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }
}

struct ExpenseContextState {
    targets: Vec<(String, String, Arc<AuthorizedExpenseCommands>)>,
}

fn expense_root_slug(path: &str, method: &Method) -> Option<String> {
    if *method != Method::GET {
        return None;
    }
    let rest = path.strip_prefix("/api/v1/holdings/")?;
    let (slug, tail) = rest.split_once('/')?;
    if slug.is_empty() || tail != "expenses" {
        return None;
    }
    Some(slug.to_owned())
}

fn inject_expense_context(bytes: &[u8], context: Value) -> Option<Vec<u8>> {
    let mut value: Value = serde_json::from_slice(bytes).ok()?;
    let object = value.as_object_mut()?;
    if !object.contains_key("data") || object.contains_key("context") {
        return None;
    }
    object.insert("context".to_owned(), context);
    serde_json::to_vec(&value).ok()
}

async fn expense_root_context(
    State(state): State<Arc<ExpenseContextState>>,
    request: Request,
    next: Next,
) -> Response {
    let Some(slug) = expense_root_slug(request.uri().path(), request.method()) else {
        return next.run(request).await;
    };
    let mut hosts = request.headers().get_all(header::HOST).iter();
    let (Some(host), None) = (hosts.next(), hosts.next()) else {
        return next.run(request).await;
    };
    let Ok(host) = host.to_str() else {
        return next.run(request).await;
    };
    let host = host.to_owned();
    let Some(commands) = state
        .targets
        .iter()
        .find(|(target_host, target_slug, _)| target_host == &host && target_slug == &slug)
        .map(|(_, _, commands)| commands.clone())
    else {
        return next.run(request).await;
    };
    let headers = request.headers().clone();
    let Ok(context) = commands.resolve_context(&host, &headers).await else {
        return next.run(request).await;
    };
    let response = next.run(request).await;
    if !response.status().is_success() {
        return response;
    }
    let status = response.status();
    let response_headers = response.headers().clone();
    let rebuild = |body: Body| {
        let mut rebuilt = Response::new(body);
        *rebuilt.status_mut() = status;
        *rebuilt.headers_mut() = response_headers.clone();
        rebuilt
    };
    let Ok(bytes) = to_bytes(response.into_body(), 8 * 1024 * 1024).await else {
        return rebuild(Body::empty());
    };
    match inject_expense_context(&bytes, context) {
        Some(injected) => rebuild(Body::from(injected)),
        None => rebuild(Body::from(bytes)),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ExpenseMountTarget {
    host: String,
    holding_slug: String,
    holding_id: HoldingId,
    company: Option<String>,
}

fn build_targets(
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Vec<ExpenseMountTarget>, &'static str> {
    if pools.len() != config.holdings.len() + 1 {
        return Err("PRIVATE_API_EXPENSES_R3_POOL_MISMATCH");
    }
    let mut seen = BTreeSet::new();
    let mut targets = Vec::with_capacity(config.holdings.len());
    for holding in &config.holdings {
        let host = holding.host.clone();
        let holding_slug = holding.registration.slug.clone();
        if host.is_empty()
            || holding_slug.is_empty()
            || holding_slug.len() > 128
            || !holding_slug.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
            })
            || !seen.insert((host.clone(), holding_slug.clone()))
        {
            return Err("PRIVATE_API_EXPENSES_R3_TARGET_INVALID");
        }
        let company = config.holding_company(&holding.registration.holding_id);
        targets.push(ExpenseMountTarget {
            host,
            holding_slug,
            holding_id: holding.registration.holding_id.clone(),
            company,
        });
    }
    if targets.is_empty() {
        return Err("PRIVATE_API_EXPENSES_R3_TARGET_INVALID");
    }
    Ok(targets)
}

/// Transport-only validation, repeated by the owner router on every
/// request (the leave `validate_targets` twin).
fn validate_targets(targets: &[ExpenseMountTarget]) -> Result<(), &'static str> {
    let mut seen = BTreeSet::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || format!("https://{}", target.host).len() <= 8
            || !seen.insert((target.host.clone(), target.holding_slug.clone()))
        {
            return Err("PRIVATE_API_EXPENSES_R3_TARGET_INVALID");
        }
    }
    if seen.is_empty() {
        return Err("PRIVATE_API_EXPENSES_R3_TARGET_INVALID");
    }
    Ok(())
}

/// Merge the native expenses router. `pools[0]` is the Control pool;
/// `pools[i + 1]` is the registered Holding pool for
/// `config.holdings[i]`. Holdings without a Company binding stay
/// unmounted (the leave mount precedent): without it the router
/// would fail closed and the standard test configuration could not
/// start.
pub fn mount(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Router, &'static str> {
    let targets = build_targets(config, pools)?;
    validate_targets(&targets)?;
    let mut entries: Vec<(ExpenseTarget, Arc<ExpensePorts>)> = Vec::new();
    let mut context_targets: Vec<(String, String, Arc<AuthorizedExpenseCommands>)> = Vec::new();
    for (index, target) in targets.iter().enumerate() {
        let Some(company) = &target.company else {
            continue;
        };
        let company_id =
            CompanyId::new(company).map_err(|_| "PRIVATE_API_EXPENSES_R3_COMPANY_INVALID")?;
        let pool = pools[index + 1].clone();
        let authorizer = Arc::new(
            HoldingWorkAuthorizer::new(
                pools[0].clone(),
                pool.clone(),
                target.holding_id.clone(),
                (*config.account_policy()).clone(),
                Arc::new(SystemAccountClock),
                config.configured_holdings(),
            )
            .map_err(|_| "PRIVATE_API_EXPENSES_R3_AUTHORIZER_INVALID")?,
        );
        let inner = Arc::new(PgExpenseCommandPort::new(
            pool.clone(),
            // Fail-closed: never consulted on the authorizer path
            // (`execute_on` carries the sealed actor).
            Arc::new(|_, _| Err(unavailable())),
            || PgExpenseApprovalBridge::new(WorkflowExpenseApprovalPort),
            || PgExpenseEvidenceBridge::new_with_ports(
                PgExpenseEvidenceRemovePort,
                PgExpenseEvidencePromotePort,
            ),
            || FinanceExpenseSettlement,
            || ExpenseClaimantNotifier,
        ));
        let commands = Arc::new(AuthorizedExpenseCommands {
            authorizer,
            policy: config.account_policy(),
            holding: target.holding_id.clone(),
            company: company_id,
            inner,
        });
        context_targets.push((
            target.host.clone(),
            target.holding_slug.clone(),
            commands.clone(),
        ));
        let cross = Arc::new(ExpenseCrossPorts {
            approval: Arc::new(PgExpenseApproval::new(pool.clone())),
            payers: Arc::new(PgExpensePayers::new(pool.clone())),
            purchase: Arc::new(PgExpensePurchase::new(pool.clone())),
            department: Arc::new(PgExpenseDepartment::new(pool.clone())),
            staff: Arc::new(PgExpenseStaff::new(pool.clone())),
            route: Arc::new(PgExpensePreviewRoute::new(pool.clone())),
            provider: Arc::new(PgExpenseProvider),
            heartbeat: Arc::new(PgExpenseHeartbeat::new(pools[0].clone())),
            ai_allowed: Arc::new(PgExpenseAiAllowed::new(pool.clone())),
            attachments: Arc::new(PgExpenseAttachmentsFlags),
        });
        let owner = Arc::new(PgExpenseOwnerRead::new(pool.clone()));
        let ports = ExpensePorts {
            preview: Arc::new(NativeExpensePreview {
                owner: owner.clone(),
                people: Arc::new(PgExpensePeople::new(pool.clone())),
                staff: Arc::new(PgExpenseStaff::new(pool.clone())),
                route: Arc::new(PgExpensePreviewRoute::new(pool.clone())),
                cross: cross.clone(),
            }),
            owner,
            options: Arc::new(PgExpenseOptions::new(pool.clone())),
            commands,
            ai: Arc::new(PgExpenseAiStatus::new(pool, cross.clone())),
            cross,
        };
        entries.push((
            ExpenseTarget {
                host: target.host.clone(),
                holding_slug: target.holding_slug.clone(),
                origin: format!("https://{}", target.host),
            },
            Arc::new(ports),
        ));
    }
    if entries.is_empty() {
        return Ok(router);
    }
    let expenses = router_with_ports(entries).map_err(|_| "PRIVATE_API_EXPENSES_R3_INVALID")?;
    let expenses = expenses.layer(middleware::from_fn_with_state(
        Arc::new(ExpenseContextState {
            targets: context_targets,
        }),
        expense_root_context,
    ));
    Ok(router.merge(expenses))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(host: &str, slug: &str, company: &str) -> ExpenseMountTarget {
        ExpenseMountTarget {
            host: host.to_owned(),
            holding_slug: slug.to_owned(),
            holding_id: HoldingId::new("h001").unwrap(),
            company: (!company.is_empty()).then(|| company.to_owned()),
        }
    }

    #[test]
    fn targets_are_exact_and_distinct() {
        assert!(validate_targets(&[target("acme.jesadakorn.com", "acme", "acme-co")]).is_ok());
        for invalid in [
            vec![],
            vec![target("acme.jesadakorn.com", "acme", "acme-co"); 2],
            vec![target("", "acme", "acme-co")],
            vec![target("acme.jesadakorn.com", "", "acme-co")],
        ] {
            assert_eq!(
                validate_targets(&invalid),
                Err("PRIVATE_API_EXPENSES_R3_TARGET_INVALID")
            );
        }
    }

    #[test]
    fn work_context_hash_is_64_hex_and_selection_bound() {
        let hash = work_context_for("u-1", "h001", "acme-co", "a-1", None, None, 7, 3, 2);
        assert_eq!(hash.len(), 64);
        assert!(hash.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_eq!(
            hash,
            work_context_for("u-1", "h001", "acme-co", "a-1", None, None, 7, 3, 2)
        );
        for changed in [
            work_context_for("u-2", "h001", "acme-co", "a-1", None, None, 7, 3, 2),
            work_context_for("u-1", "h001", "acme-co", "a-1", Some("b-1"), None, 7, 3, 2),
            work_context_for("u-1", "h001", "acme-co", "a-1", None, None, 7, 4, 2),
            work_context_for("u-1", "h001", "acme-co", "a-1", None, None, 7, 3, 3),
        ] {
            assert_ne!(hash, changed);
        }
    }

    #[test]
    fn root_slug_only_matches_get_collection() {
        assert_eq!(
            expense_root_slug("/api/v1/holdings/acme/expenses", &Method::GET).as_deref(),
            Some("acme")
        );
        for (path, method) in [
            ("/api/v1/holdings/acme/expenses", Method::POST),
            ("/api/v1/holdings/acme/expenses/e-1", Method::GET),
            ("/api/v1/holdings/acme/expenses/", Method::GET),
            ("/api/v1/holdings//expenses", Method::GET),
            ("/api/v1/holdings/acme", Method::GET),
            ("/api/v1/holdings/acme/expenses/preview", Method::GET),
        ] {
            assert_eq!(expense_root_slug(path, &method), None, "{path} {method}");
        }
    }

    #[test]
    fn inject_context_adds_sibling_without_touching_data() {
        let context = serde_json::json!({
            "companyId": "acme-co",
            "role": "finance_preparer",
            "permissions": ["finance.read", "finance.write", "expense.prepare"],
        });
        let bytes = br#"{"data":{"expenses":[],"options":{"people":[]}}}"#;
        let injected = inject_expense_context(bytes, context.clone()).expect("injected");
        let value: Value = serde_json::from_slice(&injected).expect("json");
        assert_eq!(value["context"], context);
        assert_eq!(value["data"]["options"]["people"], serde_json::json!([]));
        for rejected in [
            br#"{"error":{"code":"X"}}"#.as_slice(),
            br#"{"data":{},"context":{}}"#.as_slice(),
            br#"not-json"#.as_slice(),
            br#"[]"#.as_slice(),
        ] {
            assert_eq!(inject_expense_context(rejected, context.clone()), None);
        }
    }

    #[test]
    fn decision_step_pick_pool_and_next_are_row_bound() {
        let step = |ordinal: i64, state: &str, pool: Option<&str>| DecisionStepRow {
            id: format!("step-{ordinal}"),
            ordinal,
            approver_user_id: format!("approver-{ordinal}"),
            authority: "named".to_owned(),
            required_role: None,
            stage: None,
            state: state.to_owned(),
            approver_pool_json: pool.map(str::to_owned),
            route_snapshot_json: None,
        };
        let steps = vec![
            step(0, "approved", None),
            step(1, "pending", Some("[\"alice\",\"bob\"]")),
        ];
        let current = current_step(&steps, 1).expect("current step");
        assert_eq!(current.id, "step-1");
        assert!(current_step(&steps, 9).is_none());
        assert!(pooled(&current.approver_pool_json));
        assert!(pooled(&Some("[]".to_owned())));
        assert!(!pooled(&Some(String::new())));
        assert!(!pooled(&None));
        assert_eq!(
            pool_ids(current.approver_pool_json.as_deref()),
            ["alice".to_owned(), "bob".to_owned()]
        );
        assert_eq!(pool_ids(Some("not-json")), Vec::<String>::new());
        assert_eq!(pool_ids(None), Vec::<String>::new());
        assert!(has_next(&steps, 0));
        assert!(!has_next(&steps, 1));
    }

    #[test]
    fn open_guard_facts_bind_every_request_field() {
        let request = ExpenseWorkflowOpenRequest {
            key: "open:k".to_owned(),
            company_id: "acme-co".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: None,
            record_id: "e-1".to_owned(),
            kind: "expense".to_owned(),
            phase: "request".to_owned(),
            requester_user_id: "u-1".to_owned(),
            assignee_user_id: None,
            record_version: 7,
            steps: Vec::new(),
            now: 100,
            blocked_reason: None,
        };
        let steps = vec![StaffApprovalStep {
            user_id: "a-1".to_owned(),
            authority: "named".to_owned(),
            candidate_user_ids: vec!["a-1".to_owned()],
            required_role: None,
            stage: None,
            snapshot_json: None,
        }];
        let facts = open_guard_facts(&request, &steps);
        assert_eq!(facts.key, "open:k");
        assert_eq!(facts.company_id, "acme-co");
        assert_eq!(facts.branch_id, Some("branch-1"));
        assert_eq!(facts.department_id, None);
        assert_eq!(facts.kind, "expense");
        assert_eq!(facts.record_id, "e-1");
        assert_eq!(facts.phase, "request");
        assert_eq!(facts.record_version, 7);
        assert_eq!(facts.now, 100);
        assert!(facts.checks.is_empty());
        assert_eq!(facts.steps.len(), 1);
        assert_eq!(facts.steps[0].user_id, "a-1");
    }

    #[test]
    fn open_precedence_and_step_conversion_are_bound() {
        let step = |user_id: &str| ExpenseApprovalOpenStep {
            user_id: user_id.to_owned(),
            authority: "named".to_owned(),
            candidate_user_ids: vec![user_id.to_owned(), "pool-1".to_owned()],
            required_role: Some("finance.approve".to_owned()),
            stage: Some("review".to_owned()),
            snapshot_json: Some("{}".to_owned()),
        };
        let mut request = ExpenseWorkflowOpenRequest {
            key: "open:k".to_owned(),
            company_id: "acme-co".to_owned(),
            branch_id: None,
            department_id: None,
            record_id: "e-1".to_owned(),
            kind: "expense".to_owned(),
            phase: "request".to_owned(),
            requester_user_id: "u-1".to_owned(),
            assignee_user_id: None,
            record_version: 7,
            steps: vec![step("a-1"), step("a-2")],
            now: 100,
            blocked_reason: None,
        };
        let steps = open_steps(&request);
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].user_id, "a-1");
        assert_eq!(steps[1].user_id, "a-2");
        assert_eq!(steps[1].authority, "named");
        assert_eq!(
            steps[1].candidate_user_ids,
            ["a-2".to_owned(), "pool-1".to_owned()]
        );
        assert_eq!(steps[1].required_role.as_deref(), Some("finance.approve"));
        assert_eq!(steps[1].stage.as_deref(), Some("review"));
        assert_eq!(steps[1].snapshot_json.as_deref(), Some("{}"));
        assert!(open_steps(&ExpenseWorkflowOpenRequest {
            steps: Vec::new(),
            ..request.clone()
        })
        .is_empty());
        assert!(!open_blocked(&request));
        request.blocked_reason = Some(String::new());
        assert!(!open_blocked(&request));
        request.blocked_reason = Some("route".to_owned());
        assert!(open_blocked(&request));
        assert!(open_replay("approval-open:k", "open:k"));
        assert!(!open_replay("approval-other", "open:k"));
        assert!(!open_replay("open:k", "open:k"));
        assert!(!open_replay("approval-open:k-x", "open:k"));
    }
}
