//! Composition-ready Pg [`LeaveRequestsBackend`] for the six
//! `leave-requests` templates behind `leave_r3`.
//!
//! Lead registration (exact, composition `leave_r3::mount`):
//!
//! ```ignore
//! crate::leave_r3::register_leave_backend(slug.as_str(), move || {
//!     backend.clone() as Arc<dyn LeaveRequestsBackend>
//! });
//! // where `backend` wraps, per Holding:
//! pg_leave_requests_backend_authorized_with_workflow_and_evidence_bind(
//!     pools.clone(), WorkflowLeaveApprovalPort, LeaveEvidenceFilesBind,
//! )
//! ```
//!
//! `pools` maps Company id -> Holding pool (the same map the summary
//! reader uses); `resolver` turns the header-derived [`LeaveActor`] into
//! the sealed `WorkforceCommandActor` (holding, role, permissions,
//! work-context hash, expiry) — the owner never mints that authority.
//! Composition's authoritative registration instead wraps
//! [`pg_leave_requests_backend_authorized`]: it resolves the sealed actor
//! from the Account authorizer inside the request and runs
//! [`PgLeaveRequestsBackend::detail_on`]/`command_on` on that authorizer
//! connection, so the fail-closed resolver there is never consulted.
//! Staff (`staff_people` predicate) and the full retained
//! `peopleRequestRoute` (department route steps/scope plus the
//! independent-HR tail, [`PgLeaveRoutePort`]) are real owner Pg ports
//! below, as is the Files evidence *read* port
//! ([`PgLeaveEvidencePort`]: manifest / available / pending counts
//! over the Files-owned attachment rows on the caller's transaction,
//! the `leave-evidence-sources` precedent). Workflow approval writes
//! delegate through the narrow mirror port
//! [`LeaveWorkflowApprovalPort`] ([`PgLeaveApprovalAdapter`]):
//! `prepare_decision` is a read-only preview over the owner-local
//! full view, `open`/`apply_decision`/`close` forward 1:1 to the
//! landed Workflow owner ports once composition binds them via
//! [`pg_leave_requests_backend_authorized_with_workflow`]; the
//! convenience constructors bind the fail-closed
//! [`NoLeaveWorkflowApprovalPort`], preserving today's behaviour.
//! The Files evidence *bind* follows the same shape: [`PgLeaveEvidencePort`]
//! reauthorizes the sealed actor as the current approver on the
//! caller's transaction, then delegates freezing to the narrow
//! mirror port [`LeaveEvidenceBindPort`] once composition binds the
//! Files-owned leave binder via
//! [`pg_leave_requests_backend_authorized_with_workflow_and_evidence_bind`];
//! the convenience constructors bind the fail-closed
//! [`NoLeaveEvidenceBindPort`]. Purchase gating mirrors the retained
//! `withWorkforcePurchasedCommand` pre-checks owner-locally on the
//! caller transaction (capability purpose per command, prior-receipt
//! `history` purpose, current People authority, target source); the
//! detail read mirrors retained `getLeave` (the `history` gate plus
//! the `purchase` controls field when enforcement is not disabled).

use super::application::{LeaveActor, LeaveCommand, LeaveFuture, LeaveRequestsBackend};
use super::domain::{LeaveCommandKind, invalid, valid_id};
use super::preview;
use crate::adapters::expense_approval::{SQL_ELIGIBLE_ROLE_USERS, SQL_HR_SEAT};
use crate::adapters::expense_flow_facts::{
    ExpenseDecisionEvidenceActor, override_decision_evidence_json, plain_decision_evidence_json,
};
use crate::adapters::expense_ports::PgExpenseDepartmentPort;
use crate::adapters::expense_route::ExpenseDepartmentPort;
use crate::adapters::leave::PgLeaveCommand;
use crate::adapters::leave_approval::{
    LeaveDecisionPreview, PgLeaveApprovalFull, leave_decision_preview,
};
use crate::adapters::leave_attachment_read::{
    LeaveAttachmentApprovalPort as _, LeaveAttachmentOperation, PgLeaveAttachmentApproval,
    authorize_leave_attachment_access_pg,
};
use crate::adapters::leave_work::{
    LeaveApprovalPort as LeaveWorkApprovalPort, LeaveWorkActor, LeaveWorkSourceRow,
};
use crate::adapters::native_r3_leave_summary::{
    LeaveSummaryQuery, PgLeaveSummaryRead, leave_summary,
};
use crate::adapters::native_read_sql::{
    RD_COMMAND_RECEIPT_PRIOR, RD_WORKFORCE_SOURCE_LEAVE, read_statement,
};
use crate::application::leave::{
    CreateLeave, DecideCancellation, DecideLeave, LeaveApprovalInstance,
    LeaveApprovalPort as ApplicationApprovalPort, LeaveApprovalView, LeaveDecisionFact,
    LeaveEvidencePort, LeaveReservationAccount, LeaveRoute, LeaveRoutePort, LeaveRouteStep,
    LeaveStaffFacts, LeaveStaffPort,
    SaveLeave, TransitionLeave, create_leave, decide_leave, decide_leave_cancellation, get_leave,
    save_or_submit_leave, transition_leave,
};
use crate::domain::leave::{
    LEAVE_APPROVE_OPERATION, LEAVE_CANCELLATION_APPROVE_OPERATION, LEAVE_CANCELLATION_OPERATION,
    LEAVE_CANCELLATION_REJECT_OPERATION, LEAVE_CREATE_OPERATION, LEAVE_EVIDENCE_PURPOSES,
    LEAVE_REJECT_OPERATION, LEAVE_SAVE_OPERATION, LEAVE_SUBMIT_OPERATION, LeaveEvidenceBindRequest,
    LeaveEvidenceFile, LeaveEvidenceManifest, LeaveEvidenceRequirement, LeaveWriteResult,
    leave_approval_port_unavailable, leave_attachment_access_error,
    leave_evidence_policy_port_unavailable, leave_route_port_unavailable,
    leave_staff_port_unavailable, purpose_allowed,
};
use crate::domain::workforce::WorkforceCommandActor;
use erpx_commercial_server::public::capability_decision::PgCapabilityDecisionReader;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PackageEnforcementMode, current_package_catalogue,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, CommandKey, CompanyId, FailureKind, TimestampMillis,
};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");

/// Sealed-authority resolver supplied by composition.
pub type LeaveActorResolver =
    Arc<dyn Fn(&LeaveActor, i64) -> Result<WorkforceCommandActor, BusinessError> + Send + Sync>;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_LEAVE_BACKEND_UNAVAILABLE",
        "The native leave backend is unavailable.",
    )
}

fn missing_context() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "LEAVE_CONTEXT_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn now_ms() -> Result<i64, BusinessError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .map_err(|_| unavailable())
}

fn map_tx(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(missing_context());
    }
    first
        .map(|v| v.to_str().map_err(|_| missing_context()))
        .transpose()
}

fn required_header(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    unique_header(headers, name)?
        .filter(|v| valid_id(v))
        .map(str::to_owned)
        .ok_or_else(missing_context)
}

/// Owner Pg staff port: retained `activeStaff` (exactly one current
/// engagement for the user in the Company, else `STAFF_LINK_REQUIRED`).
#[derive(Clone, Copy, Debug, Default)]
pub struct PgLeaveStaffPort;

impl PgLeaveStaffPort {
    pub fn new() -> Self {
        Self
    }
}

impl LeaveStaffPort for PgLeaveStaffPort {
    fn active_staff<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
        user_id: &'a str,
    ) -> crate::application::leave::LeaveCommandFuture<'a, Option<LeaveStaffFacts>, BusinessError>
    {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(leave_staff_port_unavailable());
            };
            let people = crate::adapters::staff_facts::staff_people(connection, company_id)
                .await
                .map_err(|_| leave_staff_port_unavailable())?;
            let rows: Vec<_> = people.iter().filter(|p| p.user_id == user_id).collect();
            match rows.as_slice() {
                [] => Ok(None),
                [one] => {
                    let row = sqlx::query(
                        "SELECT start_date::text start_date,end_date::text end_date,worker_type FROM hr_engagements WHERE id=$1 AND company_id=$2",
                    )
                    .bind(&one.engagement_id)
                    .bind(company_id)
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(|_| leave_staff_port_unavailable())?
                    .ok_or_else(leave_staff_port_unavailable)?;
                    Ok(Some(LeaveStaffFacts {
                        person_id: one.person_id.clone(),
                        engagement_id: one.engagement_id.clone(),
                        engagement_version: one.engagement_version,
                        branch_id: one.branch_id.clone(),
                        department_id: one.department_id.clone(),
                        legal_name: one.legal_name.clone(),
                        worker_type: row
                            .try_get("worker_type")
                            .map_err(|_| leave_staff_port_unavailable())?,
                        start_date: row
                            .try_get("start_date")
                            .map_err(|_| leave_staff_port_unavailable())?,
                        end_date: row
                            .try_get("end_date")
                            .map_err(|_| leave_staff_port_unavailable())?,
                    }))
                }
                _ => Err(BusinessError::new(
                    FailureKind::Conflict,
                    "STAFF_LINK_REQUIRED",
                    "Multiple active engagements need correction before this action.",
                )),
            }
        })
    }
}

/// Owner Pg route port: the full retained `peopleRequestRoute` —
/// the landed department route (`PgExpenseDepartmentPort`) mapped
/// 1:1 into [`LeaveRouteStep`]s with its scope, plus the independent
/// HR tail (appointed `hr` seat person, else the first eligible
/// `hr_admin` outside the requester/step set at `now`). Mirrors the
/// blocked-reason half in `leave_approval.rs`
/// `people_request_route_blocked`, whose steps half this port now
/// also carries; a blocked department route or a missing HR reviewer
/// blocks unchanged (`Appoint an independent HR reviewer for this
/// request.`).
#[derive(Clone, Copy, Debug, Default)]
pub struct PgLeaveRoutePort;

impl PgLeaveRoutePort {
    pub fn new() -> Self {
        Self
    }
}

impl LeaveRoutePort for PgLeaveRoutePort {
    fn route<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
        user_id: &'a str,
        now: TimestampMillis,
    ) -> crate::application::leave::LeaveCommandFuture<'a, LeaveRoute, BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(leave_route_port_unavailable());
            };
            let unavailable = leave_route_port_unavailable();
            let mut department = PgExpenseDepartmentPort;
            let route = department
                .department_route(connection, company_id, user_id, &[])
                .await
                .map_err(|e| match e {
                    PgTransactionError::Business(b) => b,
                    PgTransactionError::Persistence(_) => unavailable.clone(),
                })?;
            if let Some(blocked_reason) = route.blocked_reason {
                return Ok(LeaveRoute {
                    steps: vec![],
                    branch_id: route.scope.branch_id,
                    department_id: route.scope.department_id,
                    blocked_reason: Some(blocked_reason),
                });
            }
            let mut steps: Vec<LeaveRouteStep> = route
                .steps
                .iter()
                .map(|step| LeaveRouteStep {
                    user_id: step.user_id.clone(),
                    authority: step.authority.clone(),
                    candidate_user_ids: step.candidate_user_ids.clone(),
                    required_role: step.required_role.clone(),
                    stage: step.stage.clone(),
                    snapshot: step.snapshot.clone(),
                })
                .collect();
            let mut forbidden: HashSet<String> =
                steps.iter().map(|step| step.user_id.clone()).collect();
            forbidden.insert(user_id.to_owned());
            let seat = sqlx::query(SQL_HR_SEAT)
                .bind(company_id)
                .bind("hr")
                .bind(company_id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| unavailable.clone())?;
            let appointed_person: Option<String> = match seat {
                Some(row) => row
                    .try_get::<Option<String>, _>("person_id")
                    .map_err(|_| unavailable.clone())?,
                None => None,
            };
            let people = crate::adapters::staff_facts::staff_people(connection, company_id)
                .await
                .map_err(|_| unavailable.clone())?;
            let appointed_user = appointed_person
                .as_ref()
                .and_then(|person_id| people.iter().find(|person| &person.person_id == person_id))
                .map(|person| person.user_id.clone())
                .filter(|candidate| !forbidden.contains(candidate));
            let (reviewer, reviewer_appointed_person) = match appointed_user {
                Some(user) => (Some(user), appointed_person.clone()),
                None => {
                    let rows = sqlx::query(SQL_ELIGIBLE_ROLE_USERS)
                        .bind(company_id)
                        .bind("hr_admin")
                        .bind(now.get())
                        .bind(now.get())
                        .bind("hr_admin")
                        .bind(route.scope.branch_id.as_deref())
                        .bind(route.scope.department_id.as_deref())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable.clone())?;
                    let mut found = None;
                    for row in rows {
                        let candidate: String =
                            row.try_get("user_id").map_err(|_| unavailable.clone())?;
                        if !forbidden.contains(&candidate) {
                            found = Some(candidate);
                            break;
                        }
                    }
                    (found, None)
                }
            };
            let Some(reviewer) = reviewer else {
                return Ok(LeaveRoute {
                    steps: vec![],
                    branch_id: route.scope.branch_id,
                    department_id: route.scope.department_id,
                    blocked_reason: Some(
                        "Appoint an independent HR reviewer for this request.".to_owned(),
                    ),
                });
            };
            steps.push(LeaveRouteStep {
                user_id: reviewer,
                authority: "hr_admin".to_owned(),
                candidate_user_ids: vec![],
                required_role: None,
                stage: Some("hr_approval".to_owned()),
                snapshot: Some(json!({
                    "appointmentKind": "hr",
                    "appointedPersonId": reviewer_appointed_person,
                })),
            });
            Ok(LeaveRoute {
                steps,
                branch_id: route.scope.branch_id,
                department_id: route.scope.department_id,
                blocked_reason: None,
            })
        })
    }
}

/// One approval-open step: field-for-field mirror of the Workflow
/// `StaffApprovalStep` subset with `snapshot_json` stringified at
/// this boundary (`None` stays `None`, exactly as TS `openApproval`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LeaveApprovalOpenStep {
    pub user_id: String,
    pub authority: String,
    pub candidate_user_ids: Vec<String>,
    pub required_role: Option<String>,
    pub stage: Option<String>,
    pub snapshot_json: Option<String>,
}

/// Workflow approval-open request for one leave/cancellation
/// submission (field-for-field the workflow `OpenOwnerApproval`
/// subset with `kind` explicit, since leave has two kinds, and
/// `phase` fixed `"request"` by the submit path; `assignee` is
/// always `None`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LeaveWorkflowOpenRequest {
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
    pub steps: Vec<LeaveApprovalOpenStep>,
    pub now: i64,
    pub blocked_reason: Option<String>,
}

/// Workflow prepare-decision request (the single Workflow write
/// behind `apply_decision`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LeaveWorkflowPrepareRequest {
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
    /// never the people record version (OC92 §7.3).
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
pub struct LeaveWorkflowDecisionOutcome {
    pub final_decision: bool,
    pub phase: String,
}

/// Workflow close request (record version passes through verbatim;
/// the Workflow close stores it as `reviewed_version` only).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LeaveWorkflowCloseRequest {
    pub key: String,
    pub company_id: String,
    pub record_id: String,
    pub kind: String,
    pub user_id: String,
    pub reason: String,
    pub expected_version: i64,
    pub now: i64,
}

/// Workflow-owned approval port. People Payroll deliberately has no
/// Workflow dependency (the `expense_flow_facts`/`overtime_flow_facts`
/// precedent); composition binds this narrow port 1:1 to the landed
/// Workflow owner ports. Errors propagate unchanged.
pub trait LeaveWorkflowApprovalPort: Send + Sync {
    fn open_owner<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a LeaveWorkflowOpenRequest,
    ) -> PgWorkFuture<'a, String, BusinessError>;
    fn prepare_owner<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a LeaveWorkflowPrepareRequest,
    ) -> PgWorkFuture<'a, LeaveWorkflowDecisionOutcome, BusinessError>;
    fn close_owner<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a LeaveWorkflowCloseRequest,
    ) -> PgWorkFuture<'a, (), BusinessError>;
}

/// Fail-loud unbound Workflow port: every write unavailable, so a
/// composition that has not bound the real Workflow ports can never
/// fabricate an approval instance or decision.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoLeaveWorkflowApprovalPort;

impl LeaveWorkflowApprovalPort for NoLeaveWorkflowApprovalPort {
    fn open_owner<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _request: &'a LeaveWorkflowOpenRequest,
    ) -> PgWorkFuture<'a, String, BusinessError> {
        Box::pin(async move { Err(leave_approval_port_unavailable().into()) })
    }

    fn prepare_owner<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _request: &'a LeaveWorkflowPrepareRequest,
    ) -> PgWorkFuture<'a, LeaveWorkflowDecisionOutcome, BusinessError> {
        Box::pin(async move { Err(leave_approval_port_unavailable().into()) })
    }

    fn close_owner<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _request: &'a LeaveWorkflowCloseRequest,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(leave_approval_port_unavailable().into()) })
    }
}

/// Cached read-only `prepare_decision` preview, matched against the
/// `apply_decision` params before the single Workflow write runs.
#[derive(Clone, Debug)]
struct PreparedDecision {
    key: String,
    kind: String,
    record_id: String,
    approve: bool,
    note: String,
    expected_version: i64,
    instance_version: i64,
    final_decision: bool,
    can_override: bool,
    current_approver_user_id: String,
}

struct DecisionKey<'a> {
    key: &'a str,
    kind: &'a str,
    record_id: &'a str,
    approve: bool,
    note: &'a str,
    expected_version: i64,
}

impl PreparedDecision {
    fn matches(&self, wanted: DecisionKey<'_>) -> bool {
        let DecisionKey {
            key,
            kind,
            record_id,
            approve,
            note,
            expected_version,
        } = wanted;
        self.key == key
            && self.kind == kind
            && self.record_id == record_id
            && self.approve == approve
            && self.note == note
            && self.expected_version == expected_version
    }

    fn from_preview(
        wanted: DecisionKey<'_>,
        preview: &LeaveDecisionPreview,
    ) -> Self {
        let DecisionKey {
            key,
            kind,
            record_id,
            approve,
            note,
            expected_version,
        } = wanted;
        Self {
            key: key.to_owned(),
            kind: kind.to_owned(),
            record_id: record_id.to_owned(),
            approve,
            note: note.to_owned(),
            expected_version,
            instance_version: preview.instance_version,
            final_decision: preview.final_decision,
            can_override: preview.can_override,
            current_approver_user_id: preview.current_approver_user_id.clone(),
        }
    }
}

/// Delegating approval adapter over the narrow
/// [`LeaveWorkflowApprovalPort`]. `view` and `recorded_decision` are
/// the owner-local facts verbatim (`PgLeaveApprovalFull` view,
/// `PgLeaveAttachmentApproval` recorded-decision read); `open` and
/// `close` forward 1:1, `prepare_decision` is a read-only preview
/// (owner-local full view, exact `final_decision` from the saved
/// steps) whose result `apply_decision` replays against the
/// Workflow write in the same caller-owned transaction. Constructed
/// fresh per command by the backend factory closures, so it may
/// cache the preview. Narrowing unchanged: `can_view` is inferred
/// from non-empty facts, and the `leave_row` visibility predicate
/// remains the application layer's.
pub struct PgLeaveApprovalAdapter<W: LeaveWorkflowApprovalPort> {
    workflow: W,
    prepared: Option<PreparedDecision>,
}

impl<W: LeaveWorkflowApprovalPort> PgLeaveApprovalAdapter<W> {
    pub fn new(workflow: W) -> Self {
        Self {
            workflow,
            prepared: None,
        }
    }
}

fn work_actor(actor: &WorkforceCommandActor) -> LeaveWorkActor {
    LeaveWorkActor {
        user_id: actor.user_id.clone(),
        company_id: actor.company_id.as_str().to_owned(),
        branch_id: actor.branch_id.as_ref().map(|v| v.as_str().to_owned()),
        department_id: actor.department_id.as_ref().map(|v| v.as_str().to_owned()),
        assignment_id: actor.assignment_id.clone(),
        role: actor.role.clone(),
        permissions: actor.permissions.clone(),
    }
}

/// Company-bound leave source row for the owner-local approval view
/// and decision preview (the former inline `view` read, verbatim).
async fn read_leave_source(
    connection: &mut PgConnection,
    company_id: &str,
    record_id: &str,
) -> Result<Option<LeaveWorkSourceRow>, BusinessError> {
    let unavailable = leave_approval_port_unavailable();
    let row = sqlx::query(
        "SELECT id,number,state,start_date::text start_date,days,handover_note,created_by,updated_at,cancellation_state FROM leave_requests WHERE id=$1 AND company_id=$2",
    )
    .bind(record_id)
    .bind(company_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable.clone())?;
    let Some(row) = row else { return Ok(None) };
    Ok(Some(LeaveWorkSourceRow {
        id: row.try_get("id").map_err(|_| unavailable.clone())?,
        number: row.try_get("number").map_err(|_| unavailable.clone())?,
        state: row.try_get("state").map_err(|_| unavailable.clone())?,
        start_date: row.try_get("start_date").map_err(|_| unavailable.clone())?,
        days: row
            .try_get::<i32, _>("days")
            .map(i64::from)
            .or_else(|_| row.try_get::<i64, _>("days"))
            .map_err(|_| unavailable.clone())?,
        handover_note: row
            .try_get("handover_note")
            .map_err(|_| unavailable.clone())?,
        created_by: row.try_get("created_by").map_err(|_| unavailable.clone())?,
        updated_at: row.try_get("updated_at").map_err(|_| unavailable.clone())?,
        cancellation_state: row
            .try_get("cancellation_state")
            .map_err(|_| unavailable.clone())?,
    }))
}

struct WorkflowOpen<'a> {
    key: &'a str,
    record_type: &'a str,
    record_id: &'a str,
    requester: &'a str,
    route: &'a LeaveRoute,
    version: i64,
    actor: &'a WorkforceCommandActor,
    now: i64,
}

/// `open` request mapping: actor company, route scope, `phase`
/// fixed `"request"` (all three TS leave opens), assignee always
/// `None`, snapshots stringified only here. `blocked_reason`
/// forwards so the Workflow port's retained first-statement refusal
/// (`409 APPROVAL_ROUTE_BLOCKED`) stands for any other caller; the
/// application already refuses a blocked route before calling.
fn workflow_open_request(input: WorkflowOpen<'_>) -> Result<LeaveWorkflowOpenRequest, BusinessError> {
    let WorkflowOpen {
        key,
        record_type,
        record_id,
        requester,
        route,
        version,
        actor,
        now,
    } = input;
    let mut steps = Vec::with_capacity(route.steps.len());
    for step in &route.steps {
        let snapshot_json = match step.snapshot.as_ref() {
            Some(snapshot) => Some(
                serde_json::to_string(snapshot).map_err(|_| leave_approval_port_unavailable())?,
            ),
            None => None,
        };
        steps.push(LeaveApprovalOpenStep {
            user_id: step.user_id.clone(),
            authority: step.authority.clone(),
            candidate_user_ids: step.candidate_user_ids.clone(),
            required_role: step.required_role.clone(),
            stage: step.stage.clone(),
            snapshot_json,
        });
    }
    Ok(LeaveWorkflowOpenRequest {
        key: key.to_owned(),
        company_id: actor.company_id.as_str().to_owned(),
        branch_id: route.branch_id.clone(),
        department_id: route.department_id.clone(),
        record_id: record_id.to_owned(),
        kind: record_type.to_owned(),
        phase: "request".to_owned(),
        requester_user_id: requester.to_owned(),
        assignee_user_id: None,
        record_version: version,
        steps,
        now,
        blocked_reason: route.blocked_reason.clone(),
    })
}

struct WorkflowClose<'a> {
    key: &'a str,
    record_type: &'a str,
    record_id: &'a str,
    reason: &'a str,
    expected_version: i64,
    actor: &'a WorkforceCommandActor,
    now: i64,
}

fn workflow_close_request(input: WorkflowClose<'_>) -> LeaveWorkflowCloseRequest {
    let WorkflowClose {
        key,
        record_type,
        record_id,
        reason,
        expected_version,
        actor,
        now,
    } = input;
    LeaveWorkflowCloseRequest {
        key: key.to_owned(),
        company_id: actor.company_id.as_str().to_owned(),
        record_id: record_id.to_owned(),
        kind: record_type.to_owned(),
        user_id: actor.user_id.clone(),
        reason: reason.to_owned(),
        expected_version,
        now,
    }
}

/// Decision-evidence actor from the sealed actor fields only (the
/// retained `activeAuthority` evidence subset: `WorkforceCommandActor`
/// carries no authority object, so entries stay empty — OC92 §8).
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

impl<W: LeaveWorkflowApprovalPort> ApplicationApprovalPort for PgLeaveApprovalAdapter<W> {
    fn open<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        key: &'a str,
        record_type: &'a str,
        record_id: &'a str,
        requester: &'a str,
        route: &'a LeaveRoute,
        version: i64,
        actor: &'a WorkforceCommandActor,
        now: TimestampMillis,
    ) -> crate::application::leave::LeaveCommandFuture<
        'a,
        crate::application::leave::LeaveApprovalInstance,
        BusinessError,
    > {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(leave_approval_port_unavailable());
            };
            let request = workflow_open_request(WorkflowOpen {
                key,
                record_type,
                record_id,
                requester,
                route,
                version,
                actor,
                now: now.get(),
            })?;
            let instance_id = self
                .workflow
                .open_owner(connection, &request)
                .await
                .map_err(map_tx)?;
            Ok(LeaveApprovalInstance { instance_id })
        })
    }

    fn prepare_decision<'a>(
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
        _now: TimestampMillis,
    ) -> crate::application::leave::LeaveCommandFuture<
        'a,
        crate::application::leave::LeaveDecisionFact,
        BusinessError,
    > {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(leave_approval_port_unavailable());
            };
            let source = read_leave_source(connection, actor.company_id.as_str(), record_id)
                .await?
                .ok_or_else(crate::domain::leave::not_found)?;
            let preview = leave_decision_preview(
                connection,
                &work_actor(actor),
                record_type,
                &source,
                approve,
                override_decision,
                note,
            )
            .await
            .map_err(map_tx)?;
            self.prepared = Some(PreparedDecision::from_preview(
                DecisionKey {
                    key,
                    kind: record_type,
                    record_id,
                    approve,
                    note,
                    expected_version,
                },
                &preview,
            ));
            Ok(LeaveDecisionFact {
                instance_id: preview.instance_id,
                final_decision: preview.final_decision,
            })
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
    ) -> crate::application::leave::LeaveCommandFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(leave_approval_port_unavailable());
            };
            let cached = self.prepared.clone().filter(|prepared| {
                prepared.matches(DecisionKey {
                    key,
                    kind: record_type,
                    record_id,
                    approve,
                    note,
                    expected_version,
                })
            });
            let prepared = match cached {
                Some(prepared) => prepared,
                // Apply must be correct stand-alone: re-run the
                // read-only preview fresh in this transaction.
                None => {
                    let source =
                        read_leave_source(connection, actor.company_id.as_str(), record_id)
                            .await?
                            .ok_or_else(crate::domain::leave::not_found)?;
                    let preview = leave_decision_preview(
                        connection,
                        &work_actor(actor),
                        record_type,
                        &source,
                        approve,
                        override_decision,
                        note,
                    )
                    .await
                    .map_err(map_tx)?;
                    PreparedDecision::from_preview(
                        DecisionKey {
                            key,
                            kind: record_type,
                            record_id,
                            approve,
                            note,
                            expected_version,
                        },
                        &preview,
                    )
                }
            };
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
            let request = LeaveWorkflowPrepareRequest {
                key: key.to_owned(),
                company_id: actor.company_id.as_str().to_owned(),
                user_id: actor.user_id.clone(),
                assignment_id: actor.assignment_id.clone(),
                role: actor.role.clone(),
                record_id: record_id.to_owned(),
                kind: record_type.to_owned(),
                approve,
                note: note.to_owned(),
                // INSTANCE version, never the record version (§7.3).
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
                return Err(leave_approval_port_unavailable());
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
    ) -> crate::application::leave::LeaveCommandFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(leave_approval_port_unavailable());
            };
            let request = workflow_close_request(WorkflowClose {
                key,
                record_type,
                record_id,
                reason,
                expected_version,
                actor,
                now: now.get(),
            });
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
    ) -> crate::application::leave::LeaveCommandFuture<'a, Option<LeaveApprovalView>, BusinessError>
    {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(crate::domain::leave::leave_approval_port_unavailable());
            };
            let Some(source) =
                read_leave_source(connection, actor.company_id.as_str(), record_id).await?
            else {
                return Ok(None);
            };
            let facts = PgLeaveApprovalFull
                .leave_view(Some(connection), &work_actor(actor), &source)
                .await
                .map_err(|e| match e {
                    PgTransactionError::Business(b) => b,
                    PgTransactionError::Persistence(_) => {
                        crate::domain::leave::leave_approval_port_unavailable()
                    }
                })?;
            let has = |name: &str| facts.permitted_actions.iter().any(|a| a == name);
            Ok(Some(LeaveApprovalView {
                can_view: !facts.permitted_actions.is_empty()
                    || facts.current_approver_name.is_some(),
                can_decide: has("approve")
                    || has("reject")
                    || has("approve_cancellation")
                    || has("reject_cancellation"),
                can_override: has("override_approve") || has("override_reject"),
                blocked_reason: facts.blocked_reason.clone(),
            }))
        })
    }

    fn recorded_decision<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
        request_id: &'a str,
        user_id: &'a str,
    ) -> crate::application::leave::LeaveCommandFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            PgLeaveAttachmentApproval
                .recorded_decision(unit, company_id, request_id, user_id)
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => {
                        crate::domain::leave::leave_approval_port_unavailable()
                    }
                })
        })
    }
}

/// Files-owned evidence freezing behind the leave bind: the
/// retained TS `prepareAttachmentBinding` input for the leave
/// contract (`targetType: "leave_request"`, `bindingType:
/// "leave_approval"`, contexts `medical_certificate` /
/// `leave_supporting_photo` x `record`/`action` x
/// `leave-evidence:<purpose>`, `bindingId` the approval instance),
/// flattened field-for-field from the sealed actor and the domain
/// [`LeaveEvidenceBindRequest`] (the `LeaveWorkflow*Request`
/// mirror precedent). Composition converts this 1:1 into the
/// Files-owned leave binder; the binding contract contexts stay
/// that binder's to validate per set.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LeaveEvidenceBinding {
    pub holding_id: String,
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
    pub target_id: String,
    pub expected_version: i64,
    pub command_id: String,
    pub binding_id: String,
    pub attachment_set_ids: Vec<String>,
    pub now: i64,
}

/// Files-owned leave evidence bind port. People Payroll deliberately
/// has no Files dependency (the `LeaveWorkflowApprovalPort`
/// precedent); composition binds this narrow port 1:1 to the
/// Files-owned leave binder, which validates the binding contract,
/// re-authorizes the target for `bind` per set, and freezes links
/// `draft -> bound`, sets `draft -> bound` and the `set.bound`
/// manifest events on the caller's transaction. Errors propagate
/// unchanged.
pub trait LeaveEvidenceBindPort: Send + Sync {
    fn bind_owner<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a LeaveEvidenceBinding,
    ) -> PgWorkFuture<'a, (), BusinessError>;
}

/// Fail-loud unbound Files bind port: every freeze unavailable, so
/// a composition that has not bound the Files leave binder can
/// never fabricate bound evidence. This is the only remaining
/// fail-closed bind path.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoLeaveEvidenceBindPort;

impl LeaveEvidenceBindPort for NoLeaveEvidenceBindPort {
    fn bind_owner<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _request: &'a LeaveEvidenceBinding,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(leave_evidence_policy_port_unavailable().into()) })
    }
}

/// Owner-local Files evidence *read* port on the caller's transaction:
/// manifest / available / pending-count over the Files-owned
/// `attachment_sets`/`attachment_links`/`attachments` rows, executing
/// the registered Files read plans (`RD_FILES_LEAVE_CANONICAL_MANIFEST`,
/// `RD_FILES_LEAVE_LEGACY_MANIFEST`, `RD_FILES_LEAVE_AVAILABLE_CANONICAL`,
/// `RD_FILES_LEAVE_AVAILABLE_LEGACY`, `RD_FILES_LEAVE_PENDING` in
/// `modules/files/server/src/domain/files_wave1b.rs`) verbatim except
/// the manifest/pending/legacy reads also bind the actor Company
/// (proven through the `leave_requests` join, never a bare request id).
/// Legacy (unlinked) attachments are included only when canonical
/// attachments are disabled, exactly like the retained TS port:
/// `canonical_attachments` is the `ERPX_ATTACHMENTS_V2 === "true"`
/// verdict ([`PgLeaveEvidencePort::new`] reads the process env, the
/// files `attachment_features` precedent; composition may inject the
/// bool explicitly). `bind` reauthorizes the sealed actor for the
/// `bind` operation per distinct draft-set purpose (owner facade
/// `authorize_leave_attachment_access_pg`: current approver only,
/// retained `CURRENT_APPROVER_REQUIRED`), then delegates freezing
/// to the bound [`LeaveEvidenceBindPort`]; unbound, it stays
/// fail-closed unavailable and never freezes a draft set.
#[derive(Clone, Copy, Debug)]
pub struct PgLeaveEvidencePort<B = NoLeaveEvidenceBindPort> {
    canonical_attachments: bool,
    bind_port: B,
}

impl Default for PgLeaveEvidencePort<NoLeaveEvidenceBindPort> {
    fn default() -> Self {
        Self::new()
    }
}

impl<B> PgLeaveEvidencePort<B> {
    pub fn canonical_attachments(&self) -> bool {
        self.canonical_attachments
    }

    /// Env-bound constructor with the Files bind port bound:
    /// canonical attachments iff `ERPX_ATTACHMENTS_V2` is exactly
    /// `"true"` (retained `attachmentsV2Enabled`).
    pub fn new_with_bind(bind_port: B) -> Self {
        Self {
            canonical_attachments: std::env::var("ERPX_ATTACHMENTS_V2").as_deref() == Ok("true"),
            bind_port,
        }
    }

    /// Composition-injected bound constructor (the workflow
    /// `pg_leave_requests_backend_authorized_with_workflow`
    /// precedent's evidence twin).
    pub fn with_bind(canonical_attachments: bool, bind_port: B) -> Self {
        Self {
            canonical_attachments,
            bind_port,
        }
    }
}

impl PgLeaveEvidencePort<NoLeaveEvidenceBindPort> {
    /// Env-bound constructor: canonical attachments iff
    /// `ERPX_ATTACHMENTS_V2` is exactly `"true"` (retained
    /// `attachmentsV2Enabled`).
    pub fn new() -> Self {
        Self {
            canonical_attachments: std::env::var("ERPX_ATTACHMENTS_V2").as_deref() == Ok("true"),
            bind_port: NoLeaveEvidenceBindPort,
        }
    }

    /// Composition-injected constructor (the `PgExpenseApprovalFull`
    /// `with_attachments_v2` precedent).
    pub fn with_canonical_attachments(canonical_attachments: bool) -> Self {
        Self {
            canonical_attachments,
            bind_port: NoLeaveEvidenceBindPort,
        }
    }
}

fn evidence_file_bytes(row: &sqlx::postgres::PgRow) -> Result<i64, BusinessError> {
    row.try_get::<i64, _>("bytes")
        .or_else(|_| row.try_get::<i32, _>("bytes").map(i64::from))
        .map_err(|_| leave_evidence_policy_port_unavailable())
}

fn evidence_file(
    row: &sqlx::postgres::PgRow,
    link_id: String,
    source_id: String,
    purpose_key: String,
) -> Result<LeaveEvidenceFile, BusinessError> {
    let checksum_sha256: String = row
        .try_get("checksum_sha256")
        .map_err(|_| leave_evidence_policy_port_unavailable())?;
    let media_type: String = row
        .try_get::<Option<String>, _>("detected_media_type")
        .map_err(|_| leave_evidence_policy_port_unavailable())?
        .unwrap_or_else(|| row.try_get::<String, _>("media_type").unwrap_or_default());
    Ok(LeaveEvidenceFile {
        link_id,
        source_id,
        purpose_key,
        checksum_sha256,
        media_type,
        bytes: evidence_file_bytes(row)?,
    })
}

/// Retained legacy purpose mapping: a registered purpose stands,
/// anything else reads as `leave_supporting_photo`.
fn legacy_purpose(purpose: &str) -> String {
    if purpose_allowed(purpose) {
        purpose.to_owned()
    } else {
        LEAVE_EVIDENCE_PURPOSES[1].to_owned()
    }
}

/// Distinct available sources/sets over canonical rows, plus legacy
/// source ids when canonical attachments are disabled (retained
/// `availableLeaveEvidence`: one physical source never counts twice,
/// however many links/revisions it has).
fn available_requirement(
    canonical: &[(String, String)],
    legacy_source_ids: &[String],
    canonical_enabled: bool,
) -> LeaveEvidenceRequirement {
    let mut sources: Vec<&str> = Vec::new();
    let mut set_ids: Vec<String> = Vec::new();
    for (set_id, source_id) in canonical {
        if !sources.contains(&source_id.as_str()) {
            sources.push(source_id.as_str());
        }
        if !set_ids.contains(set_id) {
            set_ids.push(set_id.clone());
        }
    }
    if !canonical_enabled {
        for source_id in legacy_source_ids {
            if !sources.contains(&source_id.as_str()) {
                sources.push(source_id.as_str());
            }
        }
    }
    LeaveEvidenceRequirement {
        count: sources.len() as i64,
        set_ids,
    }
}

/// Distinct draft set ids in first-seen order.
fn draft_set_ids(rows: &[(String, String)]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for (set_id, state) in rows {
        if state == "draft" && !ids.contains(set_id) {
            ids.push(set_id.clone());
        }
    }
    ids
}

/// Distinct set purposes in first-seen order (`None` rows are sets
/// the scoped read did not prove for this request; the Files binder
/// owns their exact target refusal).
fn distinct_purposes(rows: &[Option<String>]) -> Vec<String> {
    let mut purposes: Vec<String> = Vec::new();
    for purpose in rows.iter().flatten() {
        if !purposes.contains(purpose) {
            purposes.push(purpose.clone());
        }
    }
    purposes
}

/// Files bind mirror mapping: sealed actor facts plus the domain
/// bind facts, with the retained deduped 1-20 set selection
/// (`ATTACHMENT_SETS_REQUIRED`, TS `prepareAttachmentBinding`).
fn files_bind_request(
    request: &LeaveEvidenceBindRequest,
) -> Result<LeaveEvidenceBinding, BusinessError> {
    let mut set_ids: Vec<String> = Vec::new();
    for set_id in request.draft_set_ids {
        if !set_ids.contains(set_id) {
            set_ids.push(set_id.clone());
        }
    }
    if set_ids.is_empty() || set_ids.len() > 20 {
        return Err(invalid(
            "ATTACHMENT_SETS_REQUIRED",
            "Choose one to twenty file sets.",
        ));
    }
    let actor = request.actor;
    Ok(LeaveEvidenceBinding {
        holding_id: actor.holding_id.as_str().to_owned(),
        company_id: request.company_id.to_owned(),
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role: actor.role.clone(),
        branch_id: actor.branch_id.as_ref().map(|id| id.as_str().to_owned()),
        department_id: actor
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        permissions: actor.permissions.clone(),
        target_id: request.request_id.to_owned(),
        expected_version: request.expected_version,
        command_id: request.command_id.to_owned(),
        binding_id: request.approval_instance_id.to_owned(),
        attachment_set_ids: set_ids,
        now: request.now.get(),
    })
}

const SQL_EVIDENCE_CANONICAL_MANIFEST: &str = "SELECT set_row.id set_id,set_row.state set_state,set_row.purpose_key,link.id link_id, \
     source.id source_id,source.checksum_sha256,source.detected_media_type,source.media_type,source.bytes \
     FROM attachment_sets set_row \
     JOIN leave_requests request ON request.id=set_row.target_id AND request.company_id=set_row.company_id \
     JOIN attachment_links link ON link.set_id=set_row.id \
     JOIN attachments source ON source.id=link.attachment_id AND source.company_id=set_row.company_id \
     WHERE set_row.target_type='leave_request' AND set_row.target_id=$1 AND request.company_id=$2 \
     AND set_row.state IN ('draft','bound') AND link.state IN ('draft','bound') AND source.source_state='available' \
     ORDER BY set_row.created_at,link.created_at,link.id";

const SQL_EVIDENCE_LEGACY_MANIFEST: &str = "SELECT source.id,source.checksum_sha256,source.detected_media_type,source.media_type,source.bytes,source.purpose \
     FROM attachments source \
     JOIN leave_requests request ON request.id=source.owner_id AND request.company_id=source.company_id \
     WHERE source.owner_type='leave_request' AND source.owner_id=$1 AND request.company_id=$2 \
     AND source.revoked_at IS NULL AND source.source_state='available' \
     AND NOT EXISTS(SELECT 1 FROM attachment_links link WHERE link.attachment_id=source.id) \
     ORDER BY source.created_at,source.id";

const SQL_EVIDENCE_PENDING: &str = "SELECT count(*)::int count FROM attachment_sets set_row \
     JOIN leave_requests request ON request.id=set_row.target_id AND request.company_id=set_row.company_id \
     JOIN attachment_links link ON link.set_id=set_row.id \
     LEFT JOIN attachments source ON source.id=link.attachment_id AND source.company_id=set_row.company_id \
     LEFT JOIN upload_intents intent ON intent.id=link.upload_intent_id AND intent.company_id=set_row.company_id \
     WHERE set_row.target_type='leave_request' AND set_row.target_id=$1 AND request.company_id=$2 \
     AND set_row.state='draft' AND link.state='draft' \
     AND ((link.attachment_id IS NULL AND intent.id IS NOT NULL) OR (source.id IS NOT NULL AND source.source_state<>'available'))";

const SQL_EVIDENCE_AVAILABLE_CANONICAL: &str = "SELECT DISTINCT set_row.id,source.id source_id \
     FROM attachment_sets set_row \
     JOIN leave_requests request ON request.id=set_row.target_id AND request.company_id=set_row.company_id \
     JOIN attachment_links link ON link.set_id=set_row.id AND link.state IN ('draft','bound') \
     JOIN attachments source ON source.id=link.attachment_id AND source.company_id=set_row.company_id AND source.source_state='available' \
     WHERE set_row.target_type='leave_request' AND set_row.target_id=$1 AND set_row.purpose_key=$2 \
     AND set_row.state IN ('draft','bound') ORDER BY set_row.id,source.id";

const SQL_EVIDENCE_AVAILABLE_LEGACY: &str = "SELECT source.id FROM attachments source \
     JOIN leave_requests request ON request.id=source.owner_id AND request.company_id=source.company_id \
     WHERE source.owner_type='leave_request' AND source.owner_id=$1 AND source.revoked_at IS NULL \
     AND source.purpose=$2 AND source.source_state='available' \
     AND NOT EXISTS(SELECT 1 FROM attachment_links link WHERE link.attachment_id=source.id)";

/// One draft set's registered purpose, scoped to the actor Company
/// and this leave request (the bind reauthorization reads purposes
/// only from sets proven to belong to the target).
const SQL_EVIDENCE_BIND_PURPOSE: &str = "SELECT purpose_key FROM attachment_sets \
     WHERE id=$1 AND company_id=$2 AND target_type='leave_request' AND target_id=$3";

impl<B: LeaveEvidenceBindPort> LeaveEvidencePort for PgLeaveEvidencePort<B> {
    fn manifest<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
        request_id: &'a str,
    ) -> crate::application::leave::LeaveCommandFuture<'a, LeaveEvidenceManifest, BusinessError>
    {
        let canonical_attachments = self.canonical_attachments;
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(leave_evidence_policy_port_unavailable());
            };
            let unavailable = leave_evidence_policy_port_unavailable();
            let rows = sqlx::query(SQL_EVIDENCE_CANONICAL_MANIFEST)
                .bind(request_id)
                .bind(company_id)
                .fetch_all(&mut *connection)
                .await
                .map_err(|_| unavailable.clone())?;
            let mut canonical = Vec::with_capacity(rows.len());
            let mut set_states: Vec<(String, String)> = Vec::with_capacity(rows.len());
            for row in &rows {
                let set_id: String = row.try_get("set_id").map_err(|_| unavailable.clone())?;
                let set_state: String =
                    row.try_get("set_state").map_err(|_| unavailable.clone())?;
                set_states.push((set_id, set_state));
                canonical.push(evidence_file(
                    row,
                    row.try_get("link_id").map_err(|_| unavailable.clone())?,
                    row.try_get("source_id").map_err(|_| unavailable.clone())?,
                    row.try_get("purpose_key")
                        .map_err(|_| unavailable.clone())?,
                )?);
            }
            let drafts = draft_set_ids(&set_states);
            let mut legacy = Vec::new();
            if !canonical_attachments {
                let rows = sqlx::query(SQL_EVIDENCE_LEGACY_MANIFEST)
                    .bind(request_id)
                    .bind(company_id)
                    .fetch_all(&mut *connection)
                    .await
                    .map_err(|_| unavailable.clone())?;
                for row in &rows {
                    let source_id: String = row.try_get("id").map_err(|_| unavailable.clone())?;
                    let purpose: String =
                        row.try_get("purpose").map_err(|_| unavailable.clone())?;
                    legacy.push(evidence_file(
                        row,
                        source_id.clone(),
                        source_id,
                        legacy_purpose(&purpose),
                    )?);
                }
            }
            let pending: i32 = sqlx::query_scalar(SQL_EVIDENCE_PENDING)
                .bind(request_id)
                .bind(company_id)
                .fetch_one(&mut *connection)
                .await
                .map_err(|_| unavailable)?;
            Ok(LeaveEvidenceManifest {
                canonical,
                legacy,
                legacy_included: !canonical_attachments,
                draft_set_ids: drafts,
                pending: i64::from(pending),
            })
        })
    }

    fn available<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        request_id: &'a str,
        purpose_key: &'a str,
    ) -> crate::application::leave::LeaveCommandFuture<'a, LeaveEvidenceRequirement, BusinessError>
    {
        let canonical_attachments = self.canonical_attachments;
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(leave_evidence_policy_port_unavailable());
            };
            let unavailable = leave_evidence_policy_port_unavailable();
            let rows: Vec<(String, String)> = sqlx::query_as(SQL_EVIDENCE_AVAILABLE_CANONICAL)
                .bind(request_id)
                .bind(purpose_key)
                .fetch_all(&mut *connection)
                .await
                .map_err(|_| unavailable.clone())?;
            let legacy_source_ids = if canonical_attachments {
                Vec::new()
            } else {
                sqlx::query_scalar::<_, String>(SQL_EVIDENCE_AVAILABLE_LEGACY)
                    .bind(request_id)
                    .bind(purpose_key)
                    .fetch_all(&mut *connection)
                    .await
                    .map_err(|_| unavailable)?
            };
            Ok(available_requirement(
                &rows,
                &legacy_source_ids,
                canonical_attachments,
            ))
        })
    }

    fn bind<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        request: &'a LeaveEvidenceBindRequest<'a>,
    ) -> crate::application::leave::LeaveCommandFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(leave_evidence_policy_port_unavailable());
            };
            let unavailable = leave_evidence_policy_port_unavailable();
            // Retained selection validation first (TS prepare entry),
            // then the current-approver reauthorization, then the
            // Files freeze delegation. The request Company is the
            // sealed actor Company by construction; a mismatch is a
            // foreign target, never a bind.
            let binding = files_bind_request(request)?;
            if request.company_id != request.actor.company_id.as_str() {
                return Err(leave_attachment_access_error());
            }
            let mut rows: Vec<Option<String>> =
                Vec::with_capacity(binding.attachment_set_ids.len());
            for set_id in &binding.attachment_set_ids {
                rows.push(
                    sqlx::query_scalar(SQL_EVIDENCE_BIND_PURPOSE)
                        .bind(set_id)
                        .bind(request.company_id)
                        .bind(request.request_id)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable.clone())?,
                );
            }
            for purpose in distinct_purposes(&rows) {
                authorize_leave_attachment_access_pg(
                    connection,
                    request.actor,
                    request.request_id,
                    &purpose,
                    LeaveAttachmentOperation::Bind,
                    request.now,
                )
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => unavailable.clone(),
                })?;
            }
            self.bind_port
                .bind_owner(connection, &binding)
                .await
                .map_err(map_tx)
        })
    }
}

/// Pg backend for the `leave_r3` templates. Generic over the four
/// application ports so composition can inject its Workflow/Files
/// implementations; staff/route default to the real Pg ports above.
pub struct PgLeaveRequestsBackend<S, R, A, E>
where
    S: LeaveStaffPort + 'static,
    R: LeaveRoutePort + 'static,
    A: ApplicationApprovalPort + 'static,
    E: LeaveEvidencePort + 'static,
{
    pools: BTreeMap<String, DatabasePool>,
    resolve_actor: LeaveActorResolver,
    staff: Arc<dyn Fn() -> S + Send + Sync>,
    route: Arc<dyn Fn() -> R + Send + Sync>,
    approval: Arc<dyn Fn() -> A + Send + Sync>,
    evidence: Arc<dyn Fn() -> E + Send + Sync>,
}

pub struct LeaveCommandOn<'a> {
    pub kind: LeaveCommandKind,
    pub id: Option<&'a str>,
    pub body: &'a Value,
    pub key: Option<&'a str>,
    pub timestamp: TimestampMillis,
}

impl<S, R, A, E> PgLeaveRequestsBackend<S, R, A, E>
where
    S: LeaveStaffPort + 'static,
    R: LeaveRoutePort + 'static,
    A: ApplicationApprovalPort + 'static,
    E: LeaveEvidencePort + 'static,
{
    pub fn new(
        pools: BTreeMap<String, DatabasePool>,
        resolve_actor: LeaveActorResolver,
        staff: impl Fn() -> S + Send + Sync + 'static,
        route: impl Fn() -> R + Send + Sync + 'static,
        approval: impl Fn() -> A + Send + Sync + 'static,
        evidence: impl Fn() -> E + Send + Sync + 'static,
    ) -> Self {
        Self {
            pools,
            resolve_actor,
            staff: Arc::new(staff),
            route: Arc::new(route),
            approval: Arc::new(approval),
            evidence: Arc::new(evidence),
        }
    }

    fn pool_for(&self, company: &str) -> Result<DatabasePool, BusinessError> {
        self.pools.get(company).cloned().ok_or_else(missing_context)
    }

    /// Detail read on a caller-owned connection with a sealed actor already
    /// resolved by composition (the authorizer path). The caller owns the
    /// serializable transaction, exactly as the retained application layer
    /// expects; this performs no pool or authority work of its own.
    pub async fn detail_on(
        &self,
        connection: &mut PgConnection,
        workforce: &WorkforceCommandActor,
        id: &str,
        timestamp: TimestampMillis,
    ) -> Result<Value, BusinessError> {
        detail_with(&self.approval, connection, workforce, id, timestamp).await
    }

    /// Command/preview on a caller-owned connection with a sealed actor
    /// already resolved by composition (the authorizer path).
    pub async fn command_on(
        &self,
        connection: &mut PgConnection,
        workforce: &WorkforceCommandActor,
        input: LeaveCommandOn<'_>,
    ) -> Result<Value, BusinessError> {
        command_with(
            CommandPorts {
                staff: &self.staff,
                route: &self.route,
                approval: &self.approval,
                evidence: &self.evidence,
            },
            connection,
            workforce,
            &input,
        )
        .await
    }
}

/// Exact constructor for `crate::leave_r3::register_leave_backend`:
/// real staff/route Pg ports, the delegating approval adapter over
/// the fail-closed narrow Workflow port, and the real Files evidence
/// *read* port; Workflow approval writes stay unavailable and the
/// Files evidence *bind* stays fail-closed (unbound
/// [`NoLeaveEvidenceBindPort`]) until composition binds the real
/// Workflow and Files ports.
pub fn pg_leave_requests_backend(
    pools: BTreeMap<String, DatabasePool>,
    resolve_actor: LeaveActorResolver,
) -> Arc<dyn LeaveRequestsBackend> {
    Arc::new(PgLeaveRequestsBackend::new(
        pools,
        resolve_actor,
        PgLeaveStaffPort::new,
        PgLeaveRoutePort::new,
        || PgLeaveApprovalAdapter::new(NoLeaveWorkflowApprovalPort),
        PgLeaveEvidencePort::new,
    ))
}

/// Concrete backend with real staff/route Pg ports, the delegating
/// approval adapter over the fail-closed narrow Workflow port, and
/// the Files evidence read port (bind fail-closed, unbound).
pub type PgLeaveRequestsBackendDefault = PgLeaveRequestsBackend<
    PgLeaveStaffPort,
    PgLeaveRoutePort,
    PgLeaveApprovalAdapter<NoLeaveWorkflowApprovalPort>,
    PgLeaveEvidencePort,
>;

/// Constructor for composition authorizer wrappers. The resolver always
/// fails closed, so the trait `detail`/`command` paths can never mint
/// authority from headers; composition resolves the sealed actor itself
/// and calls `detail_on`/`command_on` on its authorizer connection.
pub fn pg_leave_requests_backend_authorized(
    pools: BTreeMap<String, DatabasePool>,
) -> Arc<PgLeaveRequestsBackendDefault> {
    Arc::new(PgLeaveRequestsBackend::new(
        pools,
        Arc::new(|_, _| Err(unavailable())),
        PgLeaveStaffPort::new,
        PgLeaveRoutePort::new,
        || PgLeaveApprovalAdapter::new(NoLeaveWorkflowApprovalPort),
        PgLeaveEvidencePort::new,
    ))
}

/// Concrete backend whose approval adapter delegates to the bound
/// narrow Workflow port `W` (composition's binding, OC92 §6).
pub type PgLeaveRequestsBackendWorkflow<W> = PgLeaveRequestsBackend<
    PgLeaveStaffPort,
    PgLeaveRoutePort,
    PgLeaveApprovalAdapter<W>,
    PgLeaveEvidencePort,
>;

/// Authorized constructor with the real Workflow port bound: the
/// resolver always fails closed (composition resolves the sealed
/// actor itself and calls `detail_on`/`command_on` on its authorizer
/// connection, the same caller-owned transaction the Workflow ports
/// run on). `W: Clone` because the approval factory clones the
/// binding fresh per command (composition's binding is a unit struct).
pub fn pg_leave_requests_backend_authorized_with_workflow<W>(
    pools: BTreeMap<String, DatabasePool>,
    workflow: W,
) -> Arc<PgLeaveRequestsBackendWorkflow<W>>
where
    W: LeaveWorkflowApprovalPort + Clone + 'static,
{
    Arc::new(PgLeaveRequestsBackend::new(
        pools,
        Arc::new(|_, _| Err(unavailable())),
        PgLeaveStaffPort::new,
        PgLeaveRoutePort::new,
        move || PgLeaveApprovalAdapter::new(workflow.clone()),
        PgLeaveEvidencePort::new,
    ))
}

/// Concrete backend whose evidence port delegates freezing to the
/// bound narrow Files bind port `B` (composition's binding).
pub type PgLeaveRequestsBackendEvidenceBind<B> = PgLeaveRequestsBackend<
    PgLeaveStaffPort,
    PgLeaveRoutePort,
    PgLeaveApprovalAdapter<NoLeaveWorkflowApprovalPort>,
    PgLeaveEvidencePort<B>,
>;

/// Authorized constructor with the real Files bind port bound: the
/// resolver always fails closed (composition resolves the sealed
/// actor itself and calls `detail_on`/`command_on` on its authorizer
/// connection, the same caller-owned transaction the bind runs on).
/// `B: Clone` because the evidence factory clones the binding fresh
/// per command (composition's binding is a unit struct).
pub fn pg_leave_requests_backend_authorized_with_evidence_bind<B>(
    pools: BTreeMap<String, DatabasePool>,
    bind_port: B,
) -> Arc<PgLeaveRequestsBackendEvidenceBind<B>>
where
    B: LeaveEvidenceBindPort + Clone + 'static,
{
    Arc::new(PgLeaveRequestsBackend::new(
        pools,
        Arc::new(|_, _| Err(unavailable())),
        PgLeaveStaffPort::new,
        PgLeaveRoutePort::new,
        || PgLeaveApprovalAdapter::new(NoLeaveWorkflowApprovalPort),
        move || PgLeaveEvidencePort::new_with_bind(bind_port.clone()),
    ))
}

/// Concrete backend whose approval adapter delegates to the bound
/// narrow Workflow port `W` and whose evidence port delegates
/// freezing to the bound narrow Files bind port `B`.
pub type PgLeaveRequestsBackendWorkflowEvidenceBind<W, B> = PgLeaveRequestsBackend<
    PgLeaveStaffPort,
    PgLeaveRoutePort,
    PgLeaveApprovalAdapter<W>,
    PgLeaveEvidencePort<B>,
>;

/// Authorized constructor with both real ports bound (the
/// composition registration target): the resolver always fails
/// closed (composition resolves the sealed actor itself and calls
/// `detail_on`/`command_on` on its authorizer connection, the same
/// caller-owned transaction both ports run on). `W: Clone` and
/// `B: Clone` because the factories clone the bindings fresh per
/// command (composition's bindings are unit structs).
pub fn pg_leave_requests_backend_authorized_with_workflow_and_evidence_bind<W, B>(
    pools: BTreeMap<String, DatabasePool>,
    workflow: W,
    bind_port: B,
) -> Arc<PgLeaveRequestsBackendWorkflowEvidenceBind<W, B>>
where
    W: LeaveWorkflowApprovalPort + Clone + 'static,
    B: LeaveEvidenceBindPort + Clone + 'static,
{
    Arc::new(PgLeaveRequestsBackend::new(
        pools,
        Arc::new(|_, _| Err(unavailable())),
        PgLeaveStaffPort::new,
        PgLeaveRoutePort::new,
        move || PgLeaveApprovalAdapter::new(workflow.clone()),
        move || PgLeaveEvidencePort::new_with_bind(bind_port.clone()),
    ))
}

/// Retained `withWorkforcePurchasedCommand` operation/purpose pair
/// per command kind (create/edit `new-work`; approve, transition and
/// cancellation review `settle-existing`), with the exact receipt
/// operation strings the application layer stores. Body fields are
/// peeked only; schema validation stays in the application layer.
fn purchase_operation(kind: LeaveCommandKind, body: &Value) -> (&'static str, CapabilityPurpose) {
    match kind {
        LeaveCommandKind::Create => (LEAVE_CREATE_OPERATION, CapabilityPurpose::NewWork),
        LeaveCommandKind::Edit => {
            if body.get("saveOnly") == Some(&Value::Bool(true)) {
                (LEAVE_SAVE_OPERATION, CapabilityPurpose::NewWork)
            } else {
                (LEAVE_SUBMIT_OPERATION, CapabilityPurpose::NewWork)
            }
        }
        LeaveCommandKind::Approve => (LEAVE_APPROVE_OPERATION, CapabilityPurpose::SettleExisting),
        LeaveCommandKind::Transition => {
            if body.get("action").and_then(Value::as_str) == Some("reject") {
                (LEAVE_REJECT_OPERATION, CapabilityPurpose::SettleExisting)
            } else {
                (
                    LEAVE_CANCELLATION_OPERATION,
                    CapabilityPurpose::SettleExisting,
                )
            }
        }
        LeaveCommandKind::CancellationReview => {
            if body.get("decision").and_then(Value::as_str) == Some("approve") {
                (
                    LEAVE_CANCELLATION_APPROVE_OPERATION,
                    CapabilityPurpose::SettleExisting,
                )
            } else {
                (
                    LEAVE_CANCELLATION_REJECT_OPERATION,
                    CapabilityPurpose::SettleExisting,
                )
            }
        }
        // Preview returns before the write gate; never consulted.
        LeaveCommandKind::Preview => (LEAVE_CREATE_OPERATION, CapabilityPurpose::History),
    }
}

/// Retained `commandReceiptPrior`: whether this exact
/// key/operation/actor/Company already holds a receipt (a replay then
/// requires only the `history` purpose, as retained).
async fn receipt_prior(
    connection: &mut PgConnection,
    workforce: &WorkforceCommandActor,
    key: &str,
    operation: &str,
) -> Result<bool, BusinessError> {
    let statement = read_statement(RD_COMMAND_RECEIPT_PRIOR).ok_or_else(unavailable)?;
    if statement.bind_count != 4 {
        return Err(unavailable());
    }
    let row: Option<i32> =
        sqlx::query_scalar(sqlx::AssertSqlSafe(preview::numbered(statement.sql)))
            .bind(key)
            .bind(operation)
            .bind(workforce.user_id.as_str())
            .bind(workforce.company_id.as_str())
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
    Ok(row.is_some())
}

/// Retained workforce leave source image existence for the target
/// (`people_payroll_rd_workforce_source_leave`, id + Company only).
async fn leave_source_exists(
    connection: &mut PgConnection,
    workforce: &WorkforceCommandActor,
    id: &str,
) -> Result<bool, BusinessError> {
    let statement = read_statement(RD_WORKFORCE_SOURCE_LEAVE).ok_or_else(unavailable)?;
    if statement.bind_count != 2 {
        return Err(unavailable());
    }
    let image: Option<String> =
        sqlx::query_scalar(sqlx::AssertSqlSafe(preview::numbered(statement.sql)))
            .bind(id)
            .bind(workforce.company_id.as_str())
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
    Ok(image.is_some())
}

struct PurchaseCheck<'a> {
    kind: LeaveCommandKind,
    id: Option<&'a str>,
    body: &'a Value,
    key: &'a str,
    timestamp: TimestampMillis,
}

/// Retained `withWorkforcePurchasedCommand` pre-checks on the caller
/// transaction: disabled mode opens untouched; otherwise the
/// capability purpose (or `history` for a prior receipt), then current
/// People authority, then the target source
/// (`WORKFORCE_SOURCE_NOT_FOUND`).
async fn require_leave_purchase(
    connection: &mut PgConnection,
    workforce: &WorkforceCommandActor,
    input: PurchaseCheck<'_>,
) -> Result<(), BusinessError> {
    let PurchaseCheck {
        kind,
        id,
        body,
        key,
        timestamp,
    } = input;
    let mode = preview::people_enforcement_mode()?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(());
    }
    let (operation, purpose) = purchase_operation(kind, body);
    let purpose = if receipt_prior(connection, workforce, key, operation).await? {
        CapabilityPurpose::History
    } else {
        purpose
    };
    preview::require_purchased_capability(
        connection,
        workforce,
        purpose,
        timestamp.get(),
        &unavailable(),
    )
    .await?;
    if let Some(id) = id && !leave_source_exists(connection, workforce, id).await? {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "WORKFORCE_SOURCE_NOT_FOUND",
            "The original Workforce source was not found in this Company.",
        ));
    }
    Ok(())
}

/// Retained `workforcePurchaseControls` value for the detail read.
fn purchase_value(new_work: bool, settle_existing: bool, history: bool, revision: &str) -> Value {
    json!({
        "newWork": new_work,
        "settleExisting": settle_existing,
        "history": history,
        "revision": revision,
    })
}

/// Retained `workforcePurchaseControls`: `None` when enforcement is
/// disabled (the detail payload then carries no `purchase` field);
/// otherwise the grouped `people.workforce` access fact.
async fn purchase_controls(
    connection: &mut PgConnection,
    workforce: &WorkforceCommandActor,
    timestamp: TimestampMillis,
) -> Result<Option<Value>, BusinessError> {
    let mode = preview::people_enforcement_mode()?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(None);
    }
    let company = CompanyId::new(workforce.company_id.as_str()).map_err(|_| unavailable())?;
    let catalogue = current_package_catalogue()?;
    let mut decisions = PgCapabilityDecisionReader::new(company, &mut *connection, &catalogue);
    let access = decisions
        .access("people.workforce", mode, timestamp)
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => unavailable(),
        })?;
    Ok(Some(purchase_value(
        access.new_work,
        access.settle_existing,
        access.history,
        &access.revision,
    )))
}

async fn detail_with<A>(
    approval: &Arc<dyn Fn() -> A + Send + Sync>,
    connection: &mut PgConnection,
    workforce: &WorkforceCommandActor,
    id: &str,
    timestamp: TimestampMillis,
) -> Result<Value, BusinessError>
where
    A: ApplicationApprovalPort + 'static,
{
    preview::require_purchased_capability(
        connection,
        workforce,
        CapabilityPurpose::History,
        timestamp.get(),
        &unavailable(),
    )
    .await?;
    let mut guard = approval();
    let mut repository = PgLeaveCommand::new(connection, workforce);
    let view = get_leave(workforce, id, &mut repository, &mut guard, timestamp)
        .await
        .map_err(map_tx)?;
    let mut value = detail_json(&view)?;
    if let Some(purchase) = purchase_controls(connection, workforce, timestamp).await? {
        value
            .as_object_mut()
            .ok_or_else(unavailable)?
            .insert("purchase".to_owned(), purchase);
    }
    Ok(value)
}

struct CommandPorts<'a, S, R, A, E> {
    staff: &'a Arc<dyn Fn() -> S + Send + Sync>,
    route: &'a Arc<dyn Fn() -> R + Send + Sync>,
    approval: &'a Arc<dyn Fn() -> A + Send + Sync>,
    evidence: &'a Arc<dyn Fn() -> E + Send + Sync>,
}

fn reservation_accounts_from_preview(value: &Value) -> Vec<LeaveReservationAccount> {
    if value
        .get("leaveType")
        .and_then(|kind| kind.get("tracked"))
        .and_then(Value::as_bool)
        != Some(true)
    {
        return Vec::new();
    }
    let Some(accounts) = value.get("accounts").and_then(Value::as_array) else {
        return Vec::new();
    };
    accounts
        .iter()
        .filter_map(|account| {
            let year = i32::try_from(account.get("year")?.as_i64()?).ok()?;
            let units = account.get("units")?.as_f64()?;
            (units.is_finite() && units > 0.0).then_some(LeaveReservationAccount { year, units })
        })
        .collect()
}

async fn reservation_accounts(
    connection: &mut PgConnection,
    workforce: &WorkforceCommandActor,
    body: &Value,
    exclude_id: Option<&str>,
) -> Vec<LeaveReservationAccount> {
    if body.get("leaveTypeId").and_then(Value::as_str).is_none()
        || body.get("endDate").and_then(Value::as_str).is_none()
    {
        return Vec::new();
    }
    let mut preview_body = body.clone();
    if let Some(id) = exclude_id
        && let Some(object) = preview_body.as_object_mut()
    {
        object.insert("id".to_owned(), json!(id));
    }
    match preview::preview_leave(connection, workforce, &preview_body).await {
        Ok(value) => reservation_accounts_from_preview(&value),
        Err(_) => Vec::new(),
    }
}

fn create_submits(body: &Value) -> bool {
    match body.get("submit") {
        Some(Value::Bool(value)) => *value,
        _ => body.get("saveOnly") == Some(&Value::Bool(false)),
    }
}

async fn command_with<S, R, A, E>(
    ports: CommandPorts<'_, S, R, A, E>,
    connection: &mut PgConnection,
    workforce: &WorkforceCommandActor,
    input: &LeaveCommandOn<'_>,
) -> Result<Value, BusinessError>
where
    S: LeaveStaffPort + 'static,
    R: LeaveRoutePort + 'static,
    A: ApplicationApprovalPort + 'static,
    E: LeaveEvidencePort + 'static,
{
    let kind = input.kind;
    let id = input.id;
    let body = input.body;
    let key = input.key;
    let timestamp = input.timestamp;
    if kind == LeaveCommandKind::Preview {
        return preview::preview_leave(connection, workforce, body).await;
    }
    let code = kind.key_code().unwrap_or("COMMAND_KEY_REQUIRED");
    let raw_key = key.ok_or_else(|| invalid(code, "Idempotency-Key is required."))?;
    let command_key = CommandKey::new(raw_key)
        .map_err(|_| invalid("VALIDATION_FAILED", "Invalid idempotency key."))?;
    let required_id = match kind {
        LeaveCommandKind::Create | LeaveCommandKind::Preview => None,
        _ => Some(id.ok_or_else(|| invalid("VALIDATION_FAILED", "Leave id is required."))?),
    };
    require_leave_purchase(
        connection,
        workforce,
        PurchaseCheck {
            kind,
            id: required_id,
            body,
            key: raw_key,
            timestamp,
        },
    )
    .await?;
    let mut staff_g = (ports.staff)();
    let mut route_g = (ports.route)();
    let mut approval_g = (ports.approval)();
    let mut evidence_g = (ports.evidence)();
    let reservation_accounts = match kind {
        LeaveCommandKind::Create if create_submits(body) => {
            reservation_accounts(connection, workforce, body, None).await
        }
        LeaveCommandKind::Edit if body.get("saveOnly") != Some(&Value::Bool(true)) => {
            reservation_accounts(connection, workforce, body, required_id).await
        }
        _ => Vec::new(),
    };
    let mut repository = PgLeaveCommand::new(connection, workforce);
    let result = match kind {
        LeaveCommandKind::Create => {
            create_leave(CreateLeave {
                actor: workforce,
                raw: body,
                key: &command_key,
                repository: &mut repository,
                staff: &mut staff_g,
                route: &mut route_g,
                approval: &mut approval_g,
                evidence: &mut evidence_g,
                reservation_accounts: &reservation_accounts,
                now: timestamp,
            })
            .await
        }
        LeaveCommandKind::Edit => {
            save_or_submit_leave(SaveLeave {
                actor: workforce,
                id: required_id.unwrap(),
                raw: body,
                key: &command_key,
                repository: &mut repository,
                staff: &mut staff_g,
                route: &mut route_g,
                approval: &mut approval_g,
                evidence: &mut evidence_g,
                reservation_accounts: &reservation_accounts,
                now: timestamp,
            })
            .await
        }
        LeaveCommandKind::Transition => {
            transition_leave(TransitionLeave {
                actor: workforce,
                id: required_id.unwrap(),
                raw: body,
                key: &command_key,
                repository: &mut repository,
                route: &mut route_g,
                approval: &mut approval_g,
                evidence: &mut evidence_g,
                now: timestamp,
            })
            .await
        }
        LeaveCommandKind::CancellationReview => {
            let approve = body.get("decision").and_then(Value::as_str) == Some("approve");
            decide_leave_cancellation(DecideCancellation {
                actor: workforce,
                id: required_id.unwrap(),
                raw: body,
                key: &command_key,
                approve,
                repository: &mut repository,
                approval: &mut approval_g,
                now: timestamp,
            })
            .await
        }
        LeaveCommandKind::Approve => {
            decide_leave(DecideLeave {
                actor: workforce,
                id: required_id.unwrap(),
                raw: body,
                key: &command_key,
                approve: true,
                repository: &mut repository,
                approval: &mut approval_g,
                evidence: &mut evidence_g,
                now: timestamp,
            })
            .await
        }
        LeaveCommandKind::Preview => unreachable!("preview handled above"),
    };
    result.map(write_result_json).map_err(map_tx)
}

fn write_result_json(result: LeaveWriteResult) -> Value {
    let mut value = json!({"id": result.id, "state": result.state, "version": result.version});
    if let Some(cancellation) = result.cancellation_state {
        value["cancellationState"] = json!(cancellation);
    }
    value
}

fn detail_json(view: &crate::application::leave::LeaveRequestView) -> Result<Value, BusinessError> {
    let mut value = serde_json::to_value(&view.request).map_err(|_| unavailable())?;
    let obj = value.as_object_mut().ok_or_else(unavailable)?;
    obj.insert(
        "approval".to_owned(),
        json!({
            "canView": view.approval.can_view,
            "canDecide": view.approval.can_decide,
            "canOverride": view.approval.can_override,
            "blockedReason": view.approval.blocked_reason,
        }),
    );
    obj.insert("permittedActions".to_owned(), json!(view.permitted_actions));
    Ok(value)
}

impl<S, R, A, E> LeaveRequestsBackend for PgLeaveRequestsBackend<S, R, A, E>
where
    S: LeaveStaffPort + 'static,
    R: LeaveRoutePort + 'static,
    A: ApplicationApprovalPort + 'static,
    E: LeaveEvidencePort + 'static,
{
    fn actor<'a>(
        &'a self,
        _host: &'a str,
        _holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> LeaveFuture<'a, LeaveActor> {
        Box::pin(async move {
            let company = required_header(headers, CONTEXT_COMPANY)?;
            let user = required_header(headers, CONTEXT_USER)?;
            let assignment = required_header(headers, CONTEXT_ASSIGNMENT)?;
            let branch = unique_header(headers, WORKSPACE_BRANCH)?.map(str::to_owned);
            let department = unique_header(headers, WORKSPACE_DEPARTMENT)?.map(str::to_owned);
            if !self.pools.contains_key(&company) {
                return Err(missing_context());
            }
            Ok(LeaveActor {
                company,
                user,
                engagement: assignment,
                branch,
                department,
                evidence_reader: false,
            })
        })
    }

    fn detail<'a>(
        &'a self,
        _host: &'a str,
        _headers: &'a HeaderMap,
        actor: &'a LeaveActor,
        id: &'a str,
    ) -> LeaveFuture<'a, Option<Value>> {
        let pool = self.pool_for(&actor.company);
        let resolver = self.resolve_actor.clone();
        let approval = self.approval.clone();
        let actor = actor.clone();
        let id = id.to_owned();
        Box::pin(async move {
            let pool = pool?;
            let now = now_ms()?;
            let workforce = resolver(&actor, now)?;
            let timestamp = TimestampMillis::new(now);
            let unit = PgUnitOfWork::new(pool);
            let result = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let approval = approval.clone();
                    let workforce = workforce.clone();
                    let id = id.clone();
                    Box::pin(async move {
                        detail_with(&approval, connection, &workforce, &id, timestamp)
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(map_tx)?;
            Ok(Some(result))
        })
    }

    /// Unpaged `listOwnLeave` = summary history (same reader composition used).
    fn history<'a>(&'a self, actor: &'a LeaveActor) -> LeaveFuture<'a, Vec<Value>> {
        let pool = self.pool_for(&actor.company);
        let actor = actor.clone();
        Box::pin(async move {
            let pool = pool?;
            let query = LeaveSummaryQuery::try_new(&actor.company, &actor.user, now_ms()?)?;
            let reader = PgLeaveSummaryRead::new(pool);
            let summary = leave_summary(&reader, &query).await?;
            serde_json::to_value(summary.history)
                .map_err(|_| unavailable())?
                .as_array()
                .cloned()
                .ok_or_else(unavailable)
        })
    }

    fn command<'a>(
        &'a self,
        _host: &'a str,
        _headers: &'a HeaderMap,
        actor: &'a LeaveActor,
        command: LeaveCommand<'a>,
    ) -> LeaveFuture<'a, Value> {
        let LeaveCommand {
            kind,
            id,
            body,
            key,
        } = command;
        let pool = self.pool_for(&actor.company);
        let resolver = self.resolve_actor.clone();
        let staff = self.staff.clone();
        let route = self.route.clone();
        let approval = self.approval.clone();
        let evidence = self.evidence.clone();
        let actor = actor.clone();
        let body = body.clone();
        let id = id.map(str::to_owned);
        let key = key.map(str::to_owned);
        Box::pin(async move {
            let pool = pool?;
            let now = now_ms()?;
            let workforce = resolver(&actor, now)?;
            let timestamp = TimestampMillis::new(now);
            let unit = PgUnitOfWork::new(pool);
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let staff = staff.clone();
                let route = route.clone();
                let approval = approval.clone();
                let evidence = evidence.clone();
                let workforce = workforce.clone();
                let body = body.clone();
                let id = id.clone();
                let key = key.clone();
                Box::pin(async move {
                    command_with(
                        CommandPorts {
                            staff: &staff,
                            route: &route,
                            approval: &approval,
                            evidence: &evidence,
                        },
                        connection,
                        &workforce,
                        &LeaveCommandOn {
                            kind,
                            id: id.as_deref(),
                            body: &body,
                            key: key.as_deref(),
                            timestamp,
                        },
                    )
                    .await
                    .map_err(PgTransactionError::Business)
                })
            })
            .await
            .map_err(map_tx)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::leave::NoLeaveEvidencePort;
    use erpx_platform_runtime_server::public::http_support::{HeaderValue, header};

    fn resolver(_actor: &LeaveActor, _now: i64) -> Result<WorkforceCommandActor, BusinessError> {
        Err(missing_context())
    }

    #[test]
    fn unknown_company_fails_closed_before_pool_use() {
        let backend = PgLeaveRequestsBackend::new(
            BTreeMap::new(),
            Arc::new(resolver),
            PgLeaveStaffPort::new,
            PgLeaveRoutePort::new,
            || PgLeaveApprovalAdapter::new(NoLeaveWorkflowApprovalPort),
            || NoLeaveEvidencePort,
        );
        let actor = LeaveActor {
            company: "nope".into(),
            user: "u-1".into(),
            engagement: "e-1".into(),
            branch: None,
            department: None,
            evidence_reader: false,
        };
        let rt = tokio::runtime::Runtime::new().unwrap();
        let err = rt.block_on(backend.history(&actor)).unwrap_err();
        assert_eq!(err.code, "LEAVE_CONTEXT_REQUIRED");
        let err = rt
            .block_on(backend.command(
                "acme.test",
                &HeaderMap::new(),
                &actor,
                LeaveCommand {
                    kind: LeaveCommandKind::Create,
                    id: None,
                    body: &json!({}),
                    key: Some("k1"),
                },
            ))
            .unwrap_err();
        assert_eq!(err.code, "LEAVE_CONTEXT_REQUIRED");
    }

    #[test]
    fn actor_headers_require_registered_company() {
        let backend = PgLeaveRequestsBackend::new(
            BTreeMap::new(),
            Arc::new(resolver),
            PgLeaveStaffPort::new,
            PgLeaveRoutePort::new,
            || PgLeaveApprovalAdapter::new(NoLeaveWorkflowApprovalPort),
            || NoLeaveEvidencePort,
        );
        let mut headers = HeaderMap::new();
        headers.insert(CONTEXT_COMPANY, HeaderValue::from_static("acme-co"));
        headers.insert(CONTEXT_USER, HeaderValue::from_static("u-1"));
        headers.insert(CONTEXT_ASSIGNMENT, HeaderValue::from_static("e-1"));
        assert_eq!(headers.get(header::HOST).is_none(), true);
        let rt = tokio::runtime::Runtime::new().unwrap();
        let err = rt
            .block_on(backend.actor("acme.test", "acme", &headers))
            .unwrap_err();
        assert_eq!(err.code, "LEAVE_CONTEXT_REQUIRED");
    }

    #[test]
    fn write_result_uses_camel_cancellation_state() {
        let value = write_result_json(LeaveWriteResult {
            id: "l-1".into(),
            state: "cancelled".into(),
            cancellation_state: Some("approved".into()),
            version: 2,
        });
        assert_eq!(value["cancellationState"], "approved");
        assert!(value.get("cancellation_state").is_none());
    }

    #[test]
    fn purchase_operation_maps_retained_operations_and_purposes() {
        assert_eq!(
            purchase_operation(LeaveCommandKind::Create, &json!({})),
            ("leave.create", CapabilityPurpose::NewWork)
        );
        assert_eq!(
            purchase_operation(LeaveCommandKind::Edit, &json!({"saveOnly": true})),
            ("leave.save", CapabilityPurpose::NewWork)
        );
        assert_eq!(
            purchase_operation(LeaveCommandKind::Edit, &json!({"saveOnly": false})),
            ("leave.submit", CapabilityPurpose::NewWork)
        );
        assert_eq!(
            purchase_operation(LeaveCommandKind::Edit, &json!({})),
            ("leave.submit", CapabilityPurpose::NewWork)
        );
        assert_eq!(
            purchase_operation(LeaveCommandKind::Approve, &json!({})),
            ("leave.approve", CapabilityPurpose::SettleExisting)
        );
        assert_eq!(
            purchase_operation(LeaveCommandKind::Transition, &json!({"action": "reject"})),
            ("leave.reject", CapabilityPurpose::SettleExisting)
        );
        assert_eq!(
            purchase_operation(LeaveCommandKind::Transition, &json!({"action": "cancel"})),
            ("leave.cancellation", CapabilityPurpose::SettleExisting)
        );
        assert_eq!(
            purchase_operation(
                LeaveCommandKind::CancellationReview,
                &json!({"decision": "approve"})
            ),
            (
                "leave.cancellation.approve",
                CapabilityPurpose::SettleExisting
            )
        );
        assert_eq!(
            purchase_operation(
                LeaveCommandKind::CancellationReview,
                &json!({"decision": "reject"})
            ),
            (
                "leave.cancellation.reject",
                CapabilityPurpose::SettleExisting
            )
        );
    }

    #[test]
    fn purchase_value_uses_retained_control_keys() {
        let value = purchase_value(true, false, true, "rev-1");
        assert_eq!(
            value,
            json!({
                "newWork": true,
                "settleExisting": false,
                "history": true,
                "revision": "rev-1",
            })
        );
    }

    #[test]
    fn available_requirement_dedupes_sources_and_sets() {
        let canonical = vec![
            ("set-1".to_owned(), "src-1".to_owned()),
            ("set-1".to_owned(), "src-2".to_owned()),
            ("set-2".to_owned(), "src-1".to_owned()),
        ];
        let requirement = available_requirement(&canonical, &[], true);
        assert_eq!(requirement.count, 2);
        assert_eq!(requirement.set_ids, vec!["set-1", "set-2"]);
        // Legacy sources count only when canonical attachments are off,
        // and never double-count a canonical source.
        let legacy = vec!["src-2".to_owned(), "src-3".to_owned()];
        let requirement = available_requirement(&canonical, &legacy, true);
        assert_eq!(requirement.count, 2);
        let requirement = available_requirement(&canonical, &legacy, false);
        assert_eq!(requirement.count, 3);
        assert_eq!(available_requirement(&[], &[], false).count, 0);
    }

    #[test]
    fn draft_set_ids_are_distinct_drafts_in_order() {
        let rows = vec![
            ("set-1".to_owned(), "draft".to_owned()),
            ("set-2".to_owned(), "bound".to_owned()),
            ("set-1".to_owned(), "draft".to_owned()),
            ("set-3".to_owned(), "draft".to_owned()),
        ];
        assert_eq!(draft_set_ids(&rows), vec!["set-1", "set-3"]);
        assert!(draft_set_ids(&[]).is_empty());
    }

    #[test]
    fn legacy_purpose_keeps_registered_and_defaults_others() {
        for purpose in LEAVE_EVIDENCE_PURPOSES {
            assert_eq!(legacy_purpose(purpose), purpose);
        }
        for purpose in ["evidence", "receipt", ""] {
            assert_eq!(legacy_purpose(purpose), "leave_supporting_photo");
        }
    }

    #[test]
    fn evidence_port_without_connection_fails_closed() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut port = PgLeaveEvidencePort::with_canonical_attachments(true);
        let error = rt
            .block_on(port.manifest(None, "company", "leave-1"))
            .unwrap_err();
        assert_eq!(error.code, "LEAVE_EVIDENCE_PORT_UNAVAILABLE");
        let mut port = PgLeaveEvidencePort::with_canonical_attachments(false);
        let error = rt
            .block_on(port.available(None, "leave-1", "medical_certificate"))
            .unwrap_err();
        assert_eq!(error.code, "LEAVE_EVIDENCE_PORT_UNAVAILABLE");
        // Bind without a connection is fail-closed even with a bound
        // Files port: never freeze draft sets without the transaction
        // the current-approver reauthorization reads on.
        let actor = approval_actor();
        let sets = vec!["set-1".to_owned()];
        let request = crate::domain::leave::LeaveEvidenceBindRequest {
            company_id: "company",
            request_id: "leave-1",
            approval_instance_id: "approval-1",
            expected_version: 2,
            command_id: "key-1",
            draft_set_ids: &sets,
            actor: &actor,
            now: TimestampMillis::new(1_800_000_000_000),
        };
        let mut port = PgLeaveEvidencePort::new();
        let error = rt.block_on(port.bind(None, &request)).unwrap_err();
        assert_eq!(error.code, "LEAVE_EVIDENCE_PORT_UNAVAILABLE");
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut port = PgLeaveEvidencePort::with_bind(true, RecordingBindPort(seen.clone()));
        let error = rt.block_on(port.bind(None, &request)).unwrap_err();
        assert_eq!(error.code, "LEAVE_EVIDENCE_PORT_UNAVAILABLE");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[derive(Clone)]
    struct RecordingBindPort(Arc<std::sync::Mutex<Vec<LeaveEvidenceBinding>>>);

    impl LeaveEvidenceBindPort for RecordingBindPort {
        fn bind_owner<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            request: &'a LeaveEvidenceBinding,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            self.0.lock().unwrap().push(request.clone());
            Box::pin(async move { Ok(()) })
        }
    }

    #[test]
    fn files_bind_request_maps_actor_and_dedupes_sets() {
        let actor = approval_actor();
        let sets = vec!["set-1".to_owned(), "set-2".to_owned(), "set-1".to_owned()];
        let request = crate::domain::leave::LeaveEvidenceBindRequest {
            company_id: "company",
            request_id: "leave-1",
            approval_instance_id: "approval-1",
            expected_version: 2,
            command_id: "key-1",
            draft_set_ids: &sets,
            actor: &actor,
            now: TimestampMillis::new(1_800_000_000_000),
        };
        let binding = files_bind_request(&request).unwrap();
        assert_eq!(binding.holding_id, "holding");
        assert_eq!(binding.company_id, "company");
        assert_eq!(binding.user_id, "owner");
        assert_eq!(binding.assignment_id, "assignment");
        assert_eq!(binding.role, "employee");
        assert_eq!(binding.target_id, "leave-1");
        assert_eq!(binding.expected_version, 2);
        assert_eq!(binding.command_id, "key-1");
        assert_eq!(binding.binding_id, "approval-1");
        assert_eq!(binding.attachment_set_ids, vec!["set-1", "set-2"]);
        assert_eq!(binding.now, 1_800_000_000_000);
        let empty = crate::domain::leave::LeaveEvidenceBindRequest {
            draft_set_ids: &[],
            ..request.clone()
        };
        assert_eq!(
            files_bind_request(&empty).unwrap_err().code,
            "ATTACHMENT_SETS_REQUIRED"
        );
        let many: Vec<String> = (0..21).map(|i| format!("set-{i}")).collect();
        let too_many = crate::domain::leave::LeaveEvidenceBindRequest {
            draft_set_ids: &many,
            ..request
        };
        assert_eq!(
            files_bind_request(&too_many).unwrap_err().code,
            "ATTACHMENT_SETS_REQUIRED"
        );
    }

    #[test]
    fn distinct_purposes_skip_unproven_and_dedupe() {
        let rows = vec![
            Some("medical_certificate".to_owned()),
            None,
            Some("leave_supporting_photo".to_owned()),
            Some("medical_certificate".to_owned()),
        ];
        assert_eq!(
            distinct_purposes(&rows),
            vec!["medical_certificate", "leave_supporting_photo"]
        );
        assert!(distinct_purposes(&[None, None]).is_empty());
    }

    fn approval_actor() -> WorkforceCommandActor {
        use erpx_platform_shared_server::public::{CompanyId, HoldingId};
        WorkforceCommandActor {
            user_id: "owner".into(),
            holding_id: HoldingId::new("holding").unwrap(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: None,
            department_id: None,
            assignment_id: "assignment".into(),
            role: "employee".into(),
            permissions: vec![],
            work_context: "a".repeat(64),
            expires_at: 1_800_000_100_000,
            beta: true,
        }
    }

    #[test]
    fn approval_writes_and_recorded_decision_fail_closed_without_connection() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let actor = approval_actor();
        let now = TimestampMillis::new(1_800_000_000_000);
        let mut adapter = PgLeaveApprovalAdapter::new(NoLeaveWorkflowApprovalPort);
        let route = LeaveRoute::default();
        let error = rt
            .block_on(adapter.open(
                None, "key-1", "leave", "leave-1", "owner", &route, 1, &actor, now,
            ))
            .unwrap_err();
        assert_eq!(error.code, "LEAVE_APPROVAL_PORT_UNAVAILABLE");
        let error = rt
            .block_on(adapter.prepare_decision(
                None, "key-1", "leave", "leave-1", true, "ok", 2, false, &actor, now,
            ))
            .unwrap_err();
        assert_eq!(error.code, "LEAVE_APPROVAL_PORT_UNAVAILABLE");
        let error = rt
            .block_on(adapter.apply_decision(
                None, "key-1", "leave", "leave-1", true, "ok", 2, false, &actor, now,
            ))
            .unwrap_err();
        assert_eq!(error.code, "LEAVE_APPROVAL_PORT_UNAVAILABLE");
        let error = rt
            .block_on(adapter.close(None, "key-1", "leave", "leave-1", "cancel", 2, &actor, now))
            .unwrap_err();
        assert_eq!(error.code, "LEAVE_APPROVAL_PORT_UNAVAILABLE");
        // Recorded decision is a real read: no connection fails closed
        // instead of answering a fabricated `false`.
        let mut adapter = PgLeaveApprovalAdapter::new(NoLeaveWorkflowApprovalPort);
        let error = rt
            .block_on(ApplicationApprovalPort::recorded_decision(
                &mut adapter,
                None,
                "company",
                "leave-1",
                "owner",
            ))
            .unwrap_err();
        assert_eq!(error.code, "LEAVE_APPROVAL_PORT_UNAVAILABLE");
    }

    #[test]
    fn workflow_open_request_maps_phase_kind_scope_and_snapshots() {
        let actor = approval_actor();
        let route = LeaveRoute {
            steps: vec![
                LeaveRouteStep {
                    user_id: "manager".into(),
                    authority: "department".into(),
                    candidate_user_ids: vec!["manager".into()],
                    required_role: None,
                    stage: Some("department_approval".into()),
                    snapshot: Some(json!({"departmentPolicyVersion": 3})),
                },
                LeaveRouteStep {
                    user_id: "hr".into(),
                    authority: "hr_admin".into(),
                    candidate_user_ids: vec![],
                    required_role: None,
                    stage: Some("hr_approval".into()),
                    snapshot: None,
                },
            ],
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            blocked_reason: None,
        };
        let request = workflow_open_request(WorkflowOpen {
            key: "key-1",
            record_type: "leave",
            record_id: "leave-1",
            requester: "owner",
            route: &route,
            version: 2,
            actor: &actor,
            now: 42,
        })
        .unwrap();
        assert_eq!(request.key, "key-1");
        assert_eq!(request.company_id, "company");
        assert_eq!(request.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(request.department_id.as_deref(), Some("dept-1"));
        assert_eq!(request.record_id, "leave-1");
        assert_eq!(request.kind, "leave");
        assert_eq!(request.phase, "request");
        assert_eq!(request.requester_user_id, "owner");
        assert_eq!(request.assignee_user_id, None);
        assert_eq!(request.record_version, 2);
        assert_eq!(request.now, 42);
        assert_eq!(request.blocked_reason, None);
        assert_eq!(request.steps.len(), 2);
        assert_eq!(
            request.steps[0].snapshot_json.as_deref(),
            Some("{\"departmentPolicyVersion\":3}")
        );
        assert_eq!(request.steps[1].snapshot_json, None);
        assert_eq!(request.steps[1].stage.as_deref(), Some("hr_approval"));
    }

    #[test]
    fn workflow_close_request_passes_actor_and_version_through() {
        let actor = approval_actor();
        let request = workflow_close_request(WorkflowClose {
            key: "key-1",
            record_type: "leave",
            record_id: "leave-1",
            reason: "cancel",
            expected_version: 7,
            actor: &actor,
            now: 99,
        });
        assert_eq!(request.key, "key-1");
        assert_eq!(request.company_id, "company");
        assert_eq!(request.record_id, "leave-1");
        assert_eq!(request.kind, "leave");
        assert_eq!(request.user_id, "owner");
        assert_eq!(request.reason, "cancel");
        assert_eq!(request.expected_version, 7);
        assert_eq!(request.now, 99);
    }

    #[test]
    fn prepared_decision_cache_mismatch_never_reaches_workflow_without_connection() {
        let cached = PreparedDecision {
            key: "key-1".into(),
            kind: "leave".into(),
            record_id: "leave-1".into(),
            approve: true,
            note: "ok".into(),
            expected_version: 2,
            instance_version: 3,
            final_decision: true,
            can_override: false,
            current_approver_user_id: "manager".into(),
        };
        let key = |kind: &'static str| DecisionKey {
            key: "key-1",
            kind,
            record_id: "leave-1",
            approve: true,
            note: "ok",
            expected_version: 2,
        };
        assert!(cached.matches(key("leave")));
        assert!(!cached.matches(DecisionKey {
            key: "key-2",
            kind: "leave",
            record_id: "leave-1",
            approve: true,
            note: "ok",
            expected_version: 2,
        }));
        assert!(!cached.matches(key("leave_cancellation")));
        assert!(!cached.matches(DecisionKey {
            key: "key-1",
            kind: "leave",
            record_id: "leave-2",
            approve: true,
            note: "ok",
            expected_version: 2,
        }));
        assert!(!cached.matches(DecisionKey {
            key: "key-1",
            kind: "leave",
            record_id: "leave-1",
            approve: false,
            note: "ok",
            expected_version: 2,
        }));
        assert!(!cached.matches(DecisionKey {
            key: "key-1",
            kind: "leave",
            record_id: "leave-1",
            approve: true,
            note: "no",
            expected_version: 2,
        }));
        assert!(!cached.matches(DecisionKey {
            key: "key-1",
            kind: "leave",
            record_id: "leave-1",
            approve: true,
            note: "ok",
            expected_version: 3,
        }));
        // Even a matched cache fails closed without a connection,
        // before the Workflow port is touched.
        let rt = tokio::runtime::Runtime::new().unwrap();
        let actor = approval_actor();
        let mut adapter = PgLeaveApprovalAdapter::new(NoLeaveWorkflowApprovalPort);
        adapter.prepared = Some(cached);
        let error = rt
            .block_on(adapter.apply_decision(
                None,
                "key-2",
                "leave",
                "leave-1",
                true,
                "ok",
                2,
                false,
                &actor,
                TimestampMillis::new(42),
            ))
            .unwrap_err();
        assert_eq!(error.code, "LEAVE_APPROVAL_PORT_UNAVAILABLE");
    }

    #[test]
    fn workflow_open_request_forwards_blocked_reason() {
        let actor = approval_actor();
        let route = LeaveRoute {
            steps: vec![],
            branch_id: Some("branch-1".into()),
            department_id: None,
            blocked_reason: Some("Appoint an independent HR reviewer for this request.".into()),
        };
        let request = workflow_open_request(WorkflowOpen {
            key: "key-1",
            record_type: "leave",
            record_id: "leave-1",
            requester: "owner",
            route: &route,
            version: 2,
            actor: &actor,
            now: 42,
        })
        .unwrap();
        assert_eq!(
            request.blocked_reason.as_deref(),
            Some("Appoint an independent HR reviewer for this request.")
        );
        assert!(request.steps.is_empty());
    }

    #[test]
    fn prepared_decision_from_preview_keeps_instance_version() {
        let preview = LeaveDecisionPreview {
            instance_id: "instance-1".into(),
            instance_version: 7,
            final_decision: true,
            can_override: true,
            current_approver_user_id: "manager".into(),
        };
        let prepared = PreparedDecision::from_preview(
            DecisionKey {
                key: "key-1",
                kind: "leave",
                record_id: "leave-1",
                approve: true,
                note: "ok",
                expected_version: 2,
            },
            &preview,
        );
        // The Workflow decide compares the INSTANCE version (7),
        // never the people record version passed as expected_version (2).
        assert_eq!(prepared.instance_version, 7);
        assert_eq!(prepared.expected_version, 2);
        assert!(prepared.final_decision);
        assert!(prepared.can_override);
        assert_eq!(prepared.current_approver_user_id, "manager");
    }

    #[test]
    fn decision_evidence_actor_uses_sealed_actor_only() {
        let mut actor = approval_actor();
        actor.branch_id = None;
        let evidence = decision_evidence_actor(&actor);
        assert_eq!(evidence.user_id, "owner");
        assert_eq!(evidence.company_id, "company");
        assert_eq!(evidence.assignment_id, "assignment");
        assert_eq!(evidence.role, "employee");
        assert_eq!(evidence.branch_id, None);
        assert_eq!(evidence.department_id, None);
        // Sealed actor carries no authority object: entries stay empty.
        assert!(evidence.authority_entries.is_empty());
        let plain = plain_decision_evidence_json(&evidence);
        assert!(plain.contains("\"companyId\":\"company\""), "{plain}");
        assert!(plain.contains("\"role\":\"employee\""), "{plain}");
    }

    #[derive(Clone, Debug)]
    enum RecordedWorkflowCall {
        Open(LeaveWorkflowOpenRequest),
        Prepare(LeaveWorkflowPrepareRequest),
        Close(LeaveWorkflowCloseRequest),
    }

    #[derive(Clone)]
    struct RecordingWorkflowPort {
        calls: Arc<std::sync::Mutex<Vec<RecordedWorkflowCall>>>,
        fail_code: Option<&'static str>,
    }

    impl RecordingWorkflowPort {
        fn new() -> Self {
            Self {
                calls: Arc::new(std::sync::Mutex::new(Vec::new())),
                fail_code: None,
            }
        }

        fn failing(code: &'static str) -> Self {
            Self {
                calls: Arc::new(std::sync::Mutex::new(Vec::new())),
                fail_code: Some(code),
            }
        }

        fn failure(&self) -> Option<PgTransactionError<BusinessError>> {
            self.fail_code.map(|code| {
                BusinessError::new(FailureKind::Conflict, code, "workflow port test conflict")
                    .into()
            })
        }
    }

    impl LeaveWorkflowApprovalPort for RecordingWorkflowPort {
        fn open_owner<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            request: &'a LeaveWorkflowOpenRequest,
        ) -> PgWorkFuture<'a, String, BusinessError> {
            self.calls
                .lock()
                .unwrap()
                .push(RecordedWorkflowCall::Open(request.clone()));
            let failure = self.failure();
            Box::pin(async move {
                if let Some(error) = failure {
                    Err(error)
                } else {
                    Ok("instance-1".to_owned())
                }
            })
        }

        fn prepare_owner<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            request: &'a LeaveWorkflowPrepareRequest,
        ) -> PgWorkFuture<'a, LeaveWorkflowDecisionOutcome, BusinessError> {
            self.calls
                .lock()
                .unwrap()
                .push(RecordedWorkflowCall::Prepare(request.clone()));
            let failure = self.failure();
            Box::pin(async move {
                if let Some(error) = failure {
                    Err(error)
                } else {
                    Ok(LeaveWorkflowDecisionOutcome {
                        final_decision: true,
                        phase: "approved".to_owned(),
                    })
                }
            })
        }

        fn close_owner<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            request: &'a LeaveWorkflowCloseRequest,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            self.calls
                .lock()
                .unwrap()
                .push(RecordedWorkflowCall::Close(request.clone()));
            let failure = self.failure();
            Box::pin(async move {
                if let Some(error) = failure {
                    Err(error)
                } else {
                    Ok(())
                }
            })
        }
    }

    /// Adapter forwarding proof against a bound (recording) Workflow
    /// port. The recording port never runs a query, so the live
    /// connection is only a handle; the test is skipped when no local
    /// test administrator URL is configured (the `ERPX_TEST_ADMIN_URL`
    /// harness used by the isolated Postgres suites).
    #[test]
    fn approval_adapter_forwards_open_close_and_no_port_fails_closed() {
        use sqlx::Connection as _;
        use std::str::FromStr as _;
        let Ok(url) = std::env::var("ERPX_TEST_ADMIN_URL") else {
            return;
        };
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let options = sqlx::postgres::PgConnectOptions::from_str(&url).unwrap();
            let mut connection = PgConnection::connect_with(&options).await.unwrap();
            let actor = approval_actor();
            let now = TimestampMillis::new(1_800_000_000_000);
            let route = LeaveRoute {
                steps: vec![LeaveRouteStep {
                    user_id: "manager".into(),
                    authority: "department".into(),
                    candidate_user_ids: vec!["manager".into()],
                    required_role: None,
                    stage: Some("department_approval".into()),
                    snapshot: None,
                }],
                branch_id: Some("branch-1".into()),
                department_id: Some("dept-1".into()),
                blocked_reason: None,
            };
            let port = RecordingWorkflowPort::new();
            let seen = port.calls.clone();
            let mut adapter = PgLeaveApprovalAdapter::new(port);
            let instance = adapter
                .open(
                    Some(&mut connection),
                    "key-1",
                    "leave",
                    "leave-1",
                    "owner",
                    &route,
                    2,
                    &actor,
                    now,
                )
                .await
                .unwrap();
            assert_eq!(instance.instance_id, "instance-1");
            adapter
                .close(
                    Some(&mut connection),
                    "key-1",
                    "leave",
                    "leave-1",
                    "cancel",
                    2,
                    &actor,
                    now,
                )
                .await
                .unwrap();
            let calls = seen.lock().unwrap().clone();
            assert_eq!(calls.len(), 2);
            match &calls[0] {
                RecordedWorkflowCall::Open(request) => {
                    assert_eq!(request.phase, "request");
                    assert_eq!(request.kind, "leave");
                    assert_eq!(request.record_version, 2);
                    assert_eq!(request.steps.len(), 1);
                    assert_eq!(request.steps[0].user_id, "manager");
                }
                other => panic!("expected open first, got {other:?}"),
            }
            match &calls[1] {
                RecordedWorkflowCall::Close(request) => {
                    assert_eq!(request.reason, "cancel");
                    assert_eq!(request.expected_version, 2);
                    assert_eq!(request.user_id, "owner");
                }
                other => panic!("expected close second, got {other:?}"),
            }

            // The bound port's decide verdict passes through verbatim
            // at the trait boundary (the adapter's apply path replays
            // this against its owner-local preview in the same
            // transaction; that preview needs a migrated schema and
            // is covered by the Postgres leave suites).
            let outcome = adapter
                .workflow
                .prepare_owner(
                    &mut connection,
                    &LeaveWorkflowPrepareRequest {
                        key: "key-1".into(),
                        company_id: "company".into(),
                        user_id: "owner".into(),
                        assignment_id: "assignment".into(),
                        role: "employee".into(),
                        record_id: "leave-1".into(),
                        kind: "leave".into(),
                        approve: true,
                        note: "ok".into(),
                        expected_version: 3,
                        override_decision: false,
                        can_override: false,
                        evidence_json: "{}".into(),
                        now: now.get(),
                    },
                )
                .await
                .unwrap();
            assert!(outcome.final_decision);
            assert_eq!(outcome.phase, "approved");
            let calls = seen.lock().unwrap().clone();
            assert!(matches!(
                calls.last(),
                Some(RecordedWorkflowCall::Prepare(request)) if request.expected_version == 3
            ));

            // Bound port verdicts and failures pass through verbatim.
            let mut failing = PgLeaveApprovalAdapter::new(RecordingWorkflowPort::failing(
                "WORKFLOW_TEST_CONFLICT",
            ));
            let error = failing
                .open(
                    Some(&mut connection),
                    "key-1",
                    "leave",
                    "leave-1",
                    "owner",
                    &route,
                    2,
                    &actor,
                    now,
                )
                .await
                .unwrap_err();
            assert_eq!(error.code, "WORKFLOW_TEST_CONFLICT");

            // The unbound port fabricates nothing on any write.
            let prepare = LeaveWorkflowPrepareRequest {
                key: "key-1".into(),
                company_id: "company".into(),
                user_id: "owner".into(),
                assignment_id: "assignment".into(),
                role: "employee".into(),
                record_id: "leave-1".into(),
                kind: "leave".into(),
                approve: true,
                note: "ok".into(),
                expected_version: 3,
                override_decision: false,
                can_override: false,
                evidence_json: "{}".into(),
                now: now.get(),
            };
            let no_port = NoLeaveWorkflowApprovalPort;
            let open_request = workflow_open_request(WorkflowOpen {
                key: "key-1",
                record_type: "leave",
                record_id: "leave-1",
                requester: "owner",
                route: &route,
                version: 2,
                actor: &actor,
                now: now.get(),
            })
            .unwrap();
            let close_request = workflow_close_request(WorkflowClose {
                key: "key-1",
                record_type: "leave",
                record_id: "leave-1",
                reason: "cancel",
                expected_version: 2,
                actor: &actor,
                now: now.get(),
            });
            for result in [
                no_port
                    .open_owner(&mut connection, &open_request)
                    .await
                    .map(|_| ())
                    .map_err(|e| match e {
                        PgTransactionError::Business(b) => b,
                        other => panic!("expected business failure, got {other:?}"),
                    }),
                no_port
                    .prepare_owner(&mut connection, &prepare)
                    .await
                    .map(|_| ())
                    .map_err(|e| match e {
                        PgTransactionError::Business(b) => b,
                        other => panic!("expected business failure, got {other:?}"),
                    }),
                no_port
                    .close_owner(&mut connection, &close_request)
                    .await
                    .map_err(|e| match e {
                        PgTransactionError::Business(b) => b,
                        other => panic!("expected business failure, got {other:?}"),
                    }),
            ] {
                assert_eq!(result.unwrap_err().code, "LEAVE_APPROVAL_PORT_UNAVAILABLE");
            }
            connection.close().await.unwrap();
        });
    }
}
