//! Composition bridges for the native R3 expenses command port: the
//! delegating Workflow approval bridge ([`PgExpenseApprovalBridge`]
//! over the narrow [`ExpenseWorkflowApprovalPort`] mirror) and the
//! Files evidence bridge ([`PgExpenseEvidenceBridge`]: people-local
//! facts/binding reads over the Files-owned attachment rows, removal
//! delegated to the narrow [`ExpenseEvidenceRemovePort`] mirror).
//! Mirrors the leave backend shapes exactly
//! (`native_r3_leave_requests::backend`): `prepare_decision` is a
//! read-only people-local preview stamping the Workflow *instance*
//! version, `apply_decision` replays it against the single Workflow
//! write, and the unbound mirrors fail loud per method while the
//! owner-local `view`/`payers`/evidence reads stay real.
//!
//! Pooled-step decision evidence (the retained
//! `expense_pool_evidence_json` arm) is sequenced after an evidence
//! receipts read port: a pooled non-override decision currently
//! fails closed with `EXPENSE_APPROVAL_PORT_UNAVAILABLE` instead of
//! recording plain-shaped evidence (OC596 packet risk (a)). Evidence
//! *removal* stays fail-closed behind the mirror port until the
//! Files-owned `remove_expense_evidence` fn lands (the packet
//! sketches it without an exact detach/supersede contract).

use crate::adapters::expense_approval::approval_view_value;
use crate::adapters::expense_flow_facts::{
    ExpenseDecisionEvidenceActor, override_decision_evidence_json, plain_decision_evidence_json,
};
use crate::adapters::expense_work::{
    ExpenseApprovalPort as WorkApprovalPort, ExpenseWorkActor, ExpenseWorkSourceRow,
    PgExpenseApproval,
};
use crate::application::expense as app;
use crate::domain::expense::{
    expense_approval_port_unavailable, expense_evidence_port_unavailable,
};
use crate::domain::workforce::WorkforceCommandActor;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use sqlx::{PgConnection, Row};

type TxError = PgTransactionError<BusinessError>;

fn map_tx(error: TxError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => expense_approval_port_unavailable(),
    }
}

fn work_actor(actor: &WorkforceCommandActor) -> ExpenseWorkActor {
    ExpenseWorkActor {
        user_id: actor.user_id.clone(),
        company_id: actor.company_id.as_str().to_owned(),
        branch_id: actor.branch_id.as_ref().map(|value| value.as_str().to_owned()),
        department_id: actor
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        assignment_id: actor.assignment_id.clone(),
        role: actor.role.clone(),
        permissions: actor.permissions.clone(),
    }
}

/// Decision-evidence actor from the sealed actor fields only (the
/// retained `activeAuthority` evidence subset; `WorkforceCommandActor`
/// carries no authority object, so entries stay empty — the leave
/// backend precedent, OC92 §8).
fn decision_evidence_actor(actor: &WorkforceCommandActor) -> ExpenseDecisionEvidenceActor {
    ExpenseDecisionEvidenceActor {
        user_id: actor.user_id.clone(),
        company_id: actor.company_id.as_str().to_owned(),
        assignment_id: actor.assignment_id.clone(),
        role: actor.role.clone(),
        branch_id: actor.branch_id.as_ref().map(|id| id.as_str().to_owned()),
        department_id: actor
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        authority_entries: vec![],
    }
}

// ---------------------------------------------------------------------------
// Workflow approval mirror port (composition binds 1:1 to the landed
// Workflow owner ports; people-payroll has no Workflow dependency).
// ---------------------------------------------------------------------------

/// One approval-open step: mirror of the Workflow `StaffApprovalStep`
/// subset with `snapshot_json` stringified at this boundary.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseApprovalOpenStep {
    pub user_id: String,
    pub authority: String,
    pub candidate_user_ids: Vec<String>,
    pub required_role: Option<String>,
    pub stage: Option<String>,
    pub snapshot_json: Option<String>,
}

/// Workflow approval-open request for one expense submission
/// (field-for-field the workflow `OpenOwnerApproval` subset with
/// `kind` fixed `"expense"` by the bridge and `phase` fixed
/// `"request"`; `assignee` is always `None`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseWorkflowOpenRequest {
    pub key: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub record_id: String,
    pub kind: String,
    pub phase: String,
    pub requester_user_id: String,
    pub assignee_user_id: Option<String>,
    pub record_version: i64,
    pub steps: Vec<ExpenseApprovalOpenStep>,
    pub now: i64,
    pub blocked_reason: Option<String>,
}

/// Workflow prepare-decision request (the single Workflow write
/// behind `apply_decision`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseWorkflowPrepareRequest {
    pub key: String,
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub record_id: String,
    pub kind: String,
    pub approve: bool,
    pub note: String,
    /// INSTANCE version the Workflow decide compares against —
    /// never the expense row version.
    pub expected_version: i64,
    pub override_decision: bool,
    /// Only consumed on the override arm.
    pub can_override: bool,
    /// Plain activeAuthority or override evidence payload.
    pub evidence_json: String,
    pub now: i64,
}

/// Workflow decision outcome mirrored back to the application.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseWorkflowDecisionOutcome {
    pub final_decision: bool,
    pub phase: String,
}

/// Workflow close request.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseWorkflowCloseRequest {
    pub key: String,
    pub company_id: String,
    pub record_id: String,
    pub kind: String,
    pub user_id: String,
    pub reason: String,
    pub expected_version: i64,
    pub now: i64,
}

/// Workflow-owned approval port. Errors propagate unchanged.
pub trait ExpenseWorkflowApprovalPort: Send + Sync {
    fn open_owner<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a ExpenseWorkflowOpenRequest,
    ) -> PgWorkFuture<'a, String, BusinessError>;
    fn prepare_owner<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a ExpenseWorkflowPrepareRequest,
    ) -> PgWorkFuture<'a, ExpenseWorkflowDecisionOutcome, BusinessError>;
    fn close_owner<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a ExpenseWorkflowCloseRequest,
    ) -> PgWorkFuture<'a, (), BusinessError>;
}

/// Fail-loud unbound Workflow port: every write unavailable, so an
/// unbound composition can never fabricate an approval instance or
/// decision. `view`/`payers` stay real people-local reads.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoExpenseWorkflowApprovalPort;

impl ExpenseWorkflowApprovalPort for NoExpenseWorkflowApprovalPort {
    fn open_owner<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _request: &'a ExpenseWorkflowOpenRequest,
    ) -> PgWorkFuture<'a, String, BusinessError> {
        Box::pin(async move { Err(expense_approval_port_unavailable().into()) })
    }

    fn prepare_owner<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _request: &'a ExpenseWorkflowPrepareRequest,
    ) -> PgWorkFuture<'a, ExpenseWorkflowDecisionOutcome, BusinessError> {
        Box::pin(async move { Err(expense_approval_port_unavailable().into()) })
    }

    fn close_owner<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _request: &'a ExpenseWorkflowCloseRequest,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(expense_approval_port_unavailable().into()) })
    }
}

// ---------------------------------------------------------------------------
// Decision preview (people-local, read-only).
// ---------------------------------------------------------------------------

const SQL_CURRENT_INSTANCE: &str = "SELECT id,state,current_step,version FROM approval_instances WHERE record_type='expense' AND record_id=$1 AND company_id=$2 ORDER BY insertion_order DESC LIMIT 1";
const SQL_STEPS: &str = "SELECT ordinal,approver_user_id,authority,required_role,stage,state,approver_pool_json FROM approval_steps WHERE instance_id=$1 ORDER BY ordinal LIMIT 100";

/// Read-only decision preview behind `prepare_decision`: instance
/// version (the version the Workflow decide compares against),
/// final-ness, next pending stage, override eligibility and the
/// current-step pool flag. Errors carry the Workflow inner codes so
/// the composing apply surfaces the retained refusal verbatim.
pub(crate) struct ExpenseDecisionPreview {
    pub instance_id: String,
    pub instance_version: i64,
    pub final_decision: bool,
    pub next_stage: Option<String>,
    pub can_override: bool,
    pub current_approver_user_id: String,
    pub pooled: bool,
}

fn step_label(stage: &Option<String>, authority: &str) -> String {
    stage.clone().unwrap_or_else(|| authority.to_owned())
}

pub(crate) async fn expense_decision_preview(
    connection: &mut PgConnection,
    actor: &WorkforceCommandActor,
    record_id: &str,
    approve: bool,
    override_decision: bool,
) -> Result<ExpenseDecisionPreview, TxError> {
    let company_id = actor.company_id.as_str();
    let instance_row = sqlx::query(SQL_CURRENT_INSTANCE)
        .bind(record_id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(instance_row) = instance_row else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "APPROVAL_INSTANCE_NOT_FOUND",
            "The approval is not available.",
        )
        .into());
    };
    let instance_id: String = instance_row.try_get("id")?;
    let state: String = instance_row.try_get("state")?;
    let current_step: i64 = instance_row.try_get("current_step")?;
    let instance_version: i64 = instance_row.try_get("version")?;
    if state != "pending" {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "APPROVAL_NOT_PENDING",
            "Only a pending approval can be decided.",
        )
        .into());
    }
    let step_rows = sqlx::query(SQL_STEPS)
        .bind(&instance_id)
        .fetch_all(&mut *connection)
        .await?;
    struct Step {
        ordinal: i64,
        approver_user_id: String,
        authority: String,
        stage: Option<String>,
        state: String,
        pooled: bool,
    }
    let mut steps: Vec<Step> = Vec::with_capacity(step_rows.len());
    for row in &step_rows {
        let pool_json: Option<String> = row.try_get("approver_pool_json")?;
        let pooled = pool_json
            .as_deref()
            .and_then(|text| serde_json::from_str::<Vec<String>>(text).ok())
            .is_some_and(|ids| !ids.is_empty());
        steps.push(Step {
            ordinal: row.try_get("ordinal")?,
            approver_user_id: row.try_get("approver_user_id")?,
            authority: row.try_get("authority")?,
            stage: row.try_get("stage")?,
            state: row.try_get("state")?,
            pooled,
        });
    }
    let Some(current) = steps.iter().find(|step| step.ordinal == current_step) else {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "APPROVAL_STEP_MISSING",
            "The current approval step is missing.",
        )
        .into());
    };
    let view = approval_view_value(
        connection,
        &actor.user_id,
        &actor.assignment_id,
        &actor.role,
        company_id,
        &actor.permissions,
        record_id,
    )
    .await?;
    let flag = |name: &str| view.get(name).and_then(|value| value.as_bool()).unwrap_or(false);
    let (can_decide, can_override) = (flag("canDecide"), flag("canOverride"));
    if !(if override_decision { can_override } else { can_decide }) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "CURRENT_APPROVER_REQUIRED",
            "Only the named approver of the current step can decide.",
        )
        .into());
    }
    let next = steps
        .iter()
        .find(|step| step.ordinal > current_step && step.state == "pending");
    Ok(ExpenseDecisionPreview {
        instance_id,
        instance_version,
        final_decision: !approve || next.is_none(),
        next_stage: next.map(|step| step_label(&step.stage, &step.authority)),
        can_override,
        current_approver_user_id: current.approver_user_id.clone(),
        pooled: current.pooled,
    })
}

/// Cached read-only `prepare_decision` preview, matched against the
/// `apply_decision` params before the single Workflow write runs.
#[derive(Clone, Debug)]
struct PreparedDecision {
    key: String,
    record_id: String,
    approve: bool,
    note: String,
    expected_version: i64,
    instance_id: String,
    instance_version: i64,
    final_decision: bool,
    next_stage: Option<String>,
    can_override: bool,
    current_approver_user_id: String,
    pooled: bool,
}

impl PreparedDecision {
    fn matches(
        &self,
        key: &str,
        record_id: &str,
        approve: bool,
        note: &str,
        expected_version: i64,
    ) -> bool {
        self.key == key
            && self.record_id == record_id
            && self.approve == approve
            && self.note == note
            && self.expected_version == expected_version
    }

    fn from_preview(
        key: &str,
        record_id: &str,
        approve: bool,
        note: &str,
        expected_version: i64,
        preview: &ExpenseDecisionPreview,
    ) -> Self {
        Self {
            key: key.to_owned(),
            record_id: record_id.to_owned(),
            approve,
            note: note.to_owned(),
            expected_version,
            instance_id: preview.instance_id.clone(),
            instance_version: preview.instance_version,
            final_decision: preview.final_decision,
            next_stage: preview.next_stage.clone(),
            can_override: preview.can_override,
            current_approver_user_id: preview.current_approver_user_id.clone(),
            pooled: preview.pooled,
        }
    }
}

// ---------------------------------------------------------------------------
// Delegating approval bridge.
// ---------------------------------------------------------------------------

/// Delegating approval adapter over the narrow
/// [`ExpenseWorkflowApprovalPort`]. `open`/`close` forward 1:1,
/// `prepare_decision` is the read-only people-local preview above,
/// `apply_decision` replays it against the single Workflow write in
/// the same caller-owned transaction, `view` projects the full
/// retained approval view JSON, and `payers` is the people-local
/// Treasury read. Constructed fresh per command by the composition
/// factory closures, so it may cache the preview.
pub struct PgExpenseApprovalBridge<W: ExpenseWorkflowApprovalPort> {
    workflow: W,
    prepared: Option<PreparedDecision>,
}

impl<W: ExpenseWorkflowApprovalPort> PgExpenseApprovalBridge<W> {
    pub fn new(workflow: W) -> Self {
        Self {
            workflow,
            prepared: None,
        }
    }
}

/// The application passes the claimant *person* id as requester
/// (`submit_expense`); the Workflow open needs the requester *user*
/// id, resolved here over the caller connection (OC596 risk (b)).
async fn requester_user_id(
    connection: &mut PgConnection,
    company_id: &str,
    person_id: &str,
) -> Result<String, BusinessError> {
    sqlx::query_scalar::<_, Option<String>>(
        "SELECT user_id FROM hr_people WHERE id=$1 AND company_id=$2 AND merged_into_id IS NULL",
    )
    .bind(person_id)
    .bind(company_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| expense_approval_port_unavailable())?
    .flatten()
    .filter(|user_id| !user_id.is_empty())
    .ok_or_else(expense_approval_port_unavailable)
}

#[allow(clippy::too_many_arguments)]
fn workflow_open_request(
    key: &str,
    record_id: &str,
    requester_user_id: String,
    route: &app::ExpenseRoute,
    version: i64,
    actor: &WorkforceCommandActor,
    now: i64,
) -> Result<ExpenseWorkflowOpenRequest, BusinessError> {
    let mut steps = Vec::with_capacity(route.steps.len());
    for step in &route.steps {
        let snapshot_json = match step.snapshot.as_ref() {
            Some(snapshot) => Some(
                serde_json::to_string(snapshot)
                    .map_err(|_| expense_approval_port_unavailable())?,
            ),
            None => None,
        };
        steps.push(ExpenseApprovalOpenStep {
            user_id: step.user_id.clone(),
            authority: step.authority.clone(),
            candidate_user_ids: step.candidate_user_ids.clone(),
            required_role: step.required_role.clone(),
            stage: step.stage.clone(),
            snapshot_json,
        });
    }
    Ok(ExpenseWorkflowOpenRequest {
        key: key.to_owned(),
        company_id: actor.company_id.as_str().to_owned(),
        branch_id: route.branch_id.clone(),
        department_id: route.department_id.clone(),
        record_id: record_id.to_owned(),
        kind: "expense".to_owned(),
        phase: "request".to_owned(),
        requester_user_id,
        assignee_user_id: None,
        record_version: version,
        steps,
        now,
        blocked_reason: route.blocked_reason.clone(),
    })
}

/// Payer source row for the people-local Treasury read (only the
/// fields `expense_payers` consumes are loaded).
async fn read_payer_source(
    connection: &mut PgConnection,
    company_id: &str,
    record_id: &str,
) -> Result<ExpenseWorkSourceRow, BusinessError> {
    let unavailable = expense_approval_port_unavailable();
    let row = sqlx::query(
        "SELECT id,company_id,branch_id,department_id,claimant_user_id,created_by,\
         prepared_by,accounting_json::text accounting_json FROM finance_expenses \
         WHERE id=$1 AND company_id=$2",
    )
    .bind(record_id)
    .bind(company_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable.clone())?
    .ok_or(unavailable)?;
    Ok(ExpenseWorkSourceRow {
        id: row.try_get("id").map_err(|_| expense_approval_port_unavailable())?,
        company_id: row
            .try_get("company_id")
            .map_err(|_| expense_approval_port_unavailable())?,
        legal_name: String::new(),
        merchant: None,
        currency: None,
        amount_minor: None,
        tax_minor: 0,
        outstanding_minor: None,
        status: "approved".to_owned(),
        workflow_version: 2,
        workflow_stage: None,
        created_by: row
            .try_get("created_by")
            .map_err(|_| expense_approval_port_unavailable())?,
        prepared_by: row
            .try_get("prepared_by")
            .map_err(|_| expense_approval_port_unavailable())?,
        claimant_user_id: row
            .try_get("claimant_user_id")
            .map_err(|_| expense_approval_port_unavailable())?,
        approved_by: None,
        cancelled_at: None,
        updated_at: 0,
        branch_id: row
            .try_get("branch_id")
            .map_err(|_| expense_approval_port_unavailable())?,
        department_id: row
            .try_get("department_id")
            .map_err(|_| expense_approval_port_unavailable())?,
        expense_date: None,
        receipt_reference: None,
        business_purpose: String::new(),
        category_account_id: None,
        request_kind: "expense".to_owned(),
        accounting_json: row
            .try_get("accounting_json")
            .map_err(|_| expense_approval_port_unavailable())?,
    })
}

impl<W: ExpenseWorkflowApprovalPort> app::ExpenseApprovalPort for PgExpenseApprovalBridge<W> {
    fn open<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        key: &'a str,
        _record_type: &'a str,
        record_id: &'a str,
        requester: &'a str,
        route: &'a app::ExpenseRoute,
        version: i64,
        actor: &'a WorkforceCommandActor,
        now: TimestampMillis,
    ) -> app::ExpenseCommandFuture<'a, app::ExpenseApprovalInstance, BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(expense_approval_port_unavailable());
            };
            let requester_user_id = requester_user_id(
                connection,
                actor.company_id.as_str(),
                requester,
            )
            .await?;
            let request = workflow_open_request(
                key,
                record_id,
                requester_user_id,
                route,
                version,
                actor,
                now.get(),
            )?;
            let instance_id = self
                .workflow
                .open_owner(connection, &request)
                .await
                .map_err(map_tx)?;
            Ok(app::ExpenseApprovalInstance { instance_id })
        })
    }

    fn prepare_decision<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        key: &'a str,
        _record_type: &'a str,
        record_id: &'a str,
        approve: bool,
        note: &'a str,
        expected_version: i64,
        override_decision: bool,
        actor: &'a WorkforceCommandActor,
        _now: TimestampMillis,
    ) -> app::ExpenseCommandFuture<'a, app::ExpenseApprovalDecision, BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(expense_approval_port_unavailable());
            };
            let preview = expense_decision_preview(
                connection,
                actor,
                record_id,
                approve,
                override_decision,
            )
            .await
            .map_err(map_tx)?;
            let decision = app::ExpenseApprovalDecision {
                instance_id: preview.instance_id.clone(),
                final_decision: preview.final_decision,
                next_stage: preview.next_stage.clone(),
            };
            self.prepared = Some(PreparedDecision::from_preview(
                key,
                record_id,
                approve,
                note,
                expected_version,
                &preview,
            ));
            Ok(decision)
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_decision<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        key: &'a str,
        record_type: &'a str,
        record_id: &'a str,
        approve: bool,
        note: &'a str,
        expected_version: i64,
        override_decision: bool,
        actor: &'a WorkforceCommandActor,
        now: TimestampMillis,
    ) -> app::ExpenseCommandFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(expense_approval_port_unavailable());
            };
            let cached = self.prepared.clone().filter(|prepared| {
                prepared.matches(key, record_id, approve, note, expected_version)
            });
            let prepared = match cached {
                Some(prepared) => prepared,
                // Apply must be correct stand-alone: re-run the
                // read-only preview fresh in this transaction.
                None => {
                    let preview = expense_decision_preview(
                        connection,
                        actor,
                        record_id,
                        approve,
                        override_decision,
                    )
                    .await
                    .map_err(map_tx)?;
                    PreparedDecision::from_preview(
                        key,
                        record_id,
                        approve,
                        note,
                        expected_version,
                        &preview,
                    )
                }
            };
            if prepared.pooled && !override_decision {
                // Pooled decision evidence needs assignments/receipts
                // Values from an evidence receipts port (OC596 §0b.3
                // sequencing); fail closed rather than record
                // plain-shaped evidence for a pooled step.
                return Err(expense_approval_port_unavailable());
            }
            let evidence_actor = decision_evidence_actor(actor);
            let evidence_json = if override_decision {
                override_decision_evidence_json(
                    &evidence_actor,
                    approve,
                    &prepared.current_approver_user_id,
                )
            } else {
                plain_decision_evidence_json(&evidence_actor)
            };
            let request = ExpenseWorkflowPrepareRequest {
                key: key.to_owned(),
                company_id: actor.company_id.as_str().to_owned(),
                user_id: actor.user_id.clone(),
                assignment_id: actor.assignment_id.clone(),
                role: actor.role.clone(),
                record_id: record_id.to_owned(),
                kind: record_type.to_owned(),
                approve,
                note: note.to_owned(),
                // INSTANCE version, never the expense row version.
                expected_version: prepared.instance_version,
                override_decision,
                can_override: prepared.can_override,
                evidence_json,
                now: now.get(),
            };
            let outcome = self
                .workflow
                .prepare_owner(connection, &request)
                .await
                .map_err(map_tx)?;
            if outcome.final_decision != prepared.final_decision {
                return Err(expense_approval_port_unavailable());
            }
            Ok(())
        })
    }

    fn close<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        key: &'a str,
        record_type: &'a str,
        record_id: &'a str,
        reason: &'a str,
        expected_version: i64,
        actor: &'a WorkforceCommandActor,
        now: TimestampMillis,
    ) -> app::ExpenseCommandFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(expense_approval_port_unavailable());
            };
            let request = ExpenseWorkflowCloseRequest {
                key: key.to_owned(),
                company_id: actor.company_id.as_str().to_owned(),
                record_id: record_id.to_owned(),
                kind: record_type.to_owned(),
                user_id: actor.user_id.clone(),
                reason: reason.to_owned(),
                expected_version,
                now: now.get(),
            };
            self.workflow
                .close_owner(connection, &request)
                .await
                .map_err(map_tx)
        })
    }

    fn view<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        _record_type: &'a str,
        record_id: &'a str,
        actor: &'a WorkforceCommandActor,
        _now: TimestampMillis,
    ) -> app::ExpenseCommandFuture<'a, Option<app::ExpenseApprovalView>, BusinessError> {
        Box::pin(async move {
            // No connection means no owner facts at all: the
            // application falls back to owner facts only (`None`),
            // exactly the unbound-port contract.
            let Some(connection) = unit else {
                return Ok(None);
            };
            let value = approval_view_value(
                connection,
                &actor.user_id,
                &actor.assignment_id,
                &actor.role,
                actor.company_id.as_str(),
                &actor.permissions,
                record_id,
            )
            .await
            .map_err(map_tx)?;
            if value.get("instance").is_none_or(|instance| instance.is_null()) {
                return Ok(None);
            }
            let flag = |name: &str| value.get(name).and_then(|v| v.as_bool()).unwrap_or(false);
            let (can_decide, can_override) = (flag("canDecide"), flag("canOverride"));
            let has_current = value
                .get("currentApprover")
                .is_some_and(|current| !current.is_null());
            Ok(Some(app::ExpenseApprovalView {
                can_view: has_current || can_decide || can_override,
                can_decide,
                can_override,
                blocked_reason: value
                    .get("blockedReason")
                    .and_then(|reason| reason.as_str())
                    .map(str::to_owned),
            }))
        })
    }

    fn payers<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
        record_id: &'a str,
        actor: &'a WorkforceCommandActor,
        now: TimestampMillis,
    ) -> app::ExpenseCommandFuture<'a, Vec<String>, BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(expense_approval_port_unavailable());
            };
            let row = read_payer_source(connection, company_id, record_id).await?;
            let mut narrow = PgExpenseApproval;
            narrow
                .payers(Some(connection), &work_actor(actor), &row, now)
                .await
                .map_err(map_tx)
        })
    }
}

// ---------------------------------------------------------------------------
// Files evidence bridge (people-local reads; removal delegated).
// ---------------------------------------------------------------------------

/// Files-owned expense evidence removal request (owned mirror of the
/// application `ExpenseEvidenceRemoval`; composition converts 1:1
/// into the Files-owned removal input once that fn lands).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseEvidenceRemoveRequest {
    pub company_id: String,
    pub target_type: String,
    pub target_id: String,
    pub attachment_id: String,
    pub command_id: String,
    pub actor_id: String,
    pub reason: String,
    pub now: i64,
}

/// Files-owned expense evidence removal port. Errors propagate
/// unchanged. The default fails loud.
pub trait ExpenseEvidenceRemovePort: Send + Sync {
    fn remove_owner<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a ExpenseEvidenceRemoveRequest,
    ) -> PgWorkFuture<'a, (), BusinessError>;
}

/// Fail-loud unbound Files removal port: every removal unavailable,
/// so an unbound composition can never detach evidence. Composition
/// binds [`PgExpenseEvidenceRemovePort`] for mounted holdings; this
/// type stays the fail-loud default for unbound mounts.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoExpenseEvidenceRemovePort;

impl ExpenseEvidenceRemovePort for NoExpenseEvidenceRemovePort {
    fn remove_owner<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _request: &'a ExpenseEvidenceRemoveRequest,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(expense_evidence_port_unavailable().into()) })
    }
}

/// Real Files removal port (retained TS `prepareRemoval` effects in
/// order): withdraw the draft link, insert the `link.withdrawn`
/// audit event, then revoke the attachment source. The command
/// core has already lock-checked visibility, editability and the
/// draft link state on this transaction; this port re-reads the
/// link to obtain its id/set, then applies exactly those three
/// writes and no others. Any missing link or short write fails
/// closed so an unbound or drifted composition can never detach
/// evidence silently. The event id is deterministic per
/// (command, attachment): the ledger replay in the command core
/// makes a retry after rollback re-execute the same unit, and a
/// committed retry never reaches this port.
#[derive(Clone, Copy, Debug, Default)]
pub struct PgExpenseEvidenceRemovePort;

fn withdraw_event_id(command_id: &str, attachment_id: &str) -> String {
    format!("attachment-event-{command_id}-{attachment_id}")
}

impl ExpenseEvidenceRemovePort for PgExpenseEvidenceRemovePort {
    fn remove_owner<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a ExpenseEvidenceRemoveRequest,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let unavailable = expense_evidence_port_unavailable();
            let row = sqlx::query(SQL_BINDING)
                .bind(&request.company_id)
                .bind(&request.target_type)
                .bind(&request.target_id)
                .bind(&request.attachment_id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| unavailable.clone())?;
            let Some(row) = row else {
                return Err(unavailable.into());
            };
            let link_id: String = row.try_get("link_id").map_err(|_| unavailable.clone())?;
            let set_id: String = row.try_get("set_id").map_err(|_| unavailable.clone())?;
            let withdrawn = sqlx::query(
                "UPDATE attachment_links SET state='withdrawn',withdrawn_at=$1, \
                 withdrawn_by=$2,withdrawal_reason=$3 WHERE id=$4 AND state='draft'",
            )
            .bind(request.now)
            .bind(&request.actor_id)
            .bind(&request.reason)
            .bind(&link_id)
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable.clone())?;
            if withdrawn.rows_affected() != 1 {
                return Err(unavailable.into());
            }
            let details = serde_json::json!({ "reason": request.reason }).to_string();
            sqlx::query(
                "INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id, \
                 actor_id,action,details_json,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,'link.withdrawn',$7,$8)",
            )
            .bind(withdraw_event_id(&request.command_id, &request.attachment_id))
            .bind(&request.company_id)
            .bind(&request.attachment_id)
            .bind(&link_id)
            .bind(&set_id)
            .bind(&request.actor_id)
            .bind(details)
            .bind(request.now)
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable.clone())?;
            let revoked = sqlx::query("UPDATE attachments SET revoked_at=$1 WHERE id=$2")
                .bind(request.now)
                .bind(&request.attachment_id)
                .execute(&mut *connection)
                .await
                .map_err(|_| unavailable.clone())?;
            if revoked.rows_affected() != 1 {
                return Err(unavailable.into());
            }
            Ok(())
        })
    }
}

const CLAIM_TARGET: &str = "expense_claim";
const PAYMENT_TARGET: &str = "expense_payment";

/// Link counts split by state (packet §2): `bound` links are filed,
/// `draft` links are pending. Claim sets target the expense under
/// `expense_claim`; payment sets target each payment draft of the
/// expense under `expense_payment`.
const SQL_CLAIM_COUNTS: &str = "SELECT count(*) FILTER (WHERE l.state='bound') filed,count(*) FILTER (WHERE l.state='draft') pending FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE s.company_id=$1 AND s.target_type='expense_claim' AND s.target_id=$2";
const SQL_PAYMENT_COUNTS: &str = "SELECT count(*) FILTER (WHERE l.state='bound') filed,count(*) FILTER (WHERE l.state='draft') pending FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE s.company_id=$1 AND s.target_type='expense_payment' AND s.target_id IN (SELECT d.id FROM expense_payment_drafts d WHERE d.company_id=$1 AND d.expense_id=$2)";
const SQL_BINDING: &str = "SELECT l.id link_id,l.set_id,l.state FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE s.company_id=$1 AND s.target_type=$2 AND s.target_id=$3 AND l.attachment_id=$4 ORDER BY l.created_at,l.id LIMIT 1";

fn owner_target(owner: app::ExpenseEvidenceOwner<'_>) -> (&'static str, &'_ str) {
    match owner {
        app::ExpenseEvidenceOwner::Claim(id) => (CLAIM_TARGET, id),
        app::ExpenseEvidenceOwner::Payment(draft_id) => (PAYMENT_TARGET, draft_id),
    }
}

/// Evidence bridge: `facts`/`binding` are people-local reads over
/// the Files-owned attachment rows on the caller's transaction (the
/// leave evidence *read* shape); `remove` delegates to the narrow
/// [`ExpenseEvidenceRemovePort`] and fails closed while unbound.
/// Visibility/authority re-checks stay application-side (row locks
/// already taken); this is a read projection, never a Files write.
#[derive(Clone, Copy, Debug)]
pub struct PgExpenseEvidenceBridge<B = NoExpenseEvidenceRemovePort> {
    remove_port: B,
}

impl<B> PgExpenseEvidenceBridge<B> {
    pub fn new_with_remove(remove_port: B) -> Self {
        Self { remove_port }
    }
}

impl PgExpenseEvidenceBridge<NoExpenseEvidenceRemovePort> {
    pub fn new() -> Self {
        Self {
            remove_port: NoExpenseEvidenceRemovePort,
        }
    }
}

impl Default for PgExpenseEvidenceBridge<NoExpenseEvidenceRemovePort> {
    fn default() -> Self {
        Self::new()
    }
}

async fn link_counts(
    connection: &mut PgConnection,
    sql: &'static str,
    company_id: &str,
    target_id: &str,
) -> Result<(i64, i64), BusinessError> {
    let unavailable = expense_evidence_port_unavailable();
    let row = sqlx::query(sql)
        .bind(company_id)
        .bind(target_id)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable.clone())?;
    Ok((
        row.try_get("filed").map_err(|_| unavailable.clone())?,
        row.try_get("pending").map_err(|_| unavailable)?,
    ))
}

impl<B: ExpenseEvidenceRemovePort> app::ExpenseEvidencePort for PgExpenseEvidenceBridge<B> {
    fn facts<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
        expense_id: &'a str,
    ) -> app::ExpenseCommandFuture<'a, app::ExpenseEvidenceFacts, BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(expense_evidence_port_unavailable());
            };
            let (claim_files, claim_pending) =
                link_counts(connection, SQL_CLAIM_COUNTS, company_id, expense_id).await?;
            let (payment_slips, payment_pending) =
                link_counts(connection, SQL_PAYMENT_COUNTS, company_id, expense_id).await?;
            Ok(app::ExpenseEvidenceFacts {
                claim_files,
                claim_pending,
                payment_slips,
                payment_pending,
            })
        })
    }

    fn binding<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
        owner: app::ExpenseEvidenceOwner<'a>,
        attachment_id: &'a str,
    ) -> app::ExpenseCommandFuture<'a, Option<app::ExpenseFileBinding>, BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(expense_evidence_port_unavailable());
            };
            let unavailable = expense_evidence_port_unavailable();
            let (target_type, target_id) = owner_target(owner);
            let row = sqlx::query(SQL_BINDING)
                .bind(company_id)
                .bind(target_type)
                .bind(target_id)
                .bind(attachment_id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| unavailable.clone())?;
            let Some(row) = row else { return Ok(None) };
            Ok(Some(app::ExpenseFileBinding {
                link_id: row.try_get("link_id").map_err(|_| unavailable.clone())?,
                set_id: row.try_get("set_id").map_err(|_| unavailable.clone())?,
                state: row.try_get("state").map_err(|_| unavailable)?,
            }))
        })
    }

    fn remove<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        request: &'a app::ExpenseEvidenceRemoval<'a>,
    ) -> app::ExpenseCommandFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(expense_evidence_port_unavailable());
            };
            let (target_type, target_id) = owner_target(request.owner);
            let mirror = ExpenseEvidenceRemoveRequest {
                company_id: request.company_id.to_owned(),
                target_type: target_type.to_owned(),
                target_id: target_id.to_owned(),
                attachment_id: request.attachment_id.to_owned(),
                command_id: request.command_id.to_owned(),
                actor_id: request.actor_id.to_owned(),
                reason: request.reason.to_owned(),
                now: request.now,
            };
            self.remove_port
                .remove_owner(connection, &mirror)
                .await
                .map_err(map_tx)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_targets_match_files_policy_spellings() {
        assert_eq!(
            owner_target(app::ExpenseEvidenceOwner::Claim("e-1")),
            ("expense_claim", "e-1")
        );
        assert_eq!(
            owner_target(app::ExpenseEvidenceOwner::Payment("d-1")),
            ("expense_payment", "d-1")
        );
    }

    #[test]
    fn withdraw_event_id_is_deterministic_per_command() {
        assert_eq!(
            withdraw_event_id("cmd-1", "att-1"),
            "attachment-event-cmd-1-att-1"
        );
        assert_ne!(
            withdraw_event_id("cmd-1", "att-1"),
            withdraw_event_id("cmd-2", "att-1")
        );
    }

    #[test]
    fn pooled_step_label_falls_back_to_authority() {
        assert_eq!(step_label(&None, "department"), "department");
        assert_eq!(
            step_label(&Some("hr_approval".to_owned()), "hr_admin"),
            "hr_approval"
        );
    }
}
