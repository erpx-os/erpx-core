//! Owner-local `ExpenseFlowFactsPort` reads for Workflow flow
//! resolution (`expense`): the inherent PG facts port composition
//! binds behind the workflow `PgExpenseFlowResolver`.
//!
//! Census of the workflow trait
//! (`modules/workflow/server/src/application/flow_resolution.rs`):
//!
//! ```text
//! expense_route(connection, actor, company, owner_user_id,
//!               excluded, payment, now) -> ExpenseRouteFact
//! expense_pool_candidates(connection, actor, record_id, ordinal,
//!                         now) -> Vec<String>
//! expense_spending_users(connection, actor, branch_id,
//!                        department_id, role, now) -> Vec<String>
//! ```
//!
//! where the workflow `ExpenseRouteFact` is `{ steps, blocked_reason }`
//! and each step is `{ user_id, authority, candidate_user_ids,
//! required_role, stage, snapshot_department_policy }`.
//!
//! People Payroll has no workflow dependency (see `Cargo.toml`), so
//! this crate cannot name `FlowResolutionActor` or the workflow fact
//! types. Following the Commerce precedent
//! (`PgCommerceOrderFlowFacts::order_facts` inherent, composition
//! maps 1:1 onto the workflow trait), this module carries:
//!
//! * [`ExpenseFlowFactsActor`] — field-for-field mirror of the
//!   workflow `FlowResolutionActor`. Composition projects its
//!   authorized context onto these fields 1:1 (same field names and
//!   types). Only `company_id` is consumed below: the retained TS
//!   ports behind the trait (`expenseRoute(company, owner, excluded,
//!   departmentOnly, kind)`, `expensePoolCandidates(instance, step,
//!   steps)`, `spendingUsers(scope, role)`) never read the actor —
//!   the company/scope comes from the explicit argument or from the
//!   document/instance row, exactly as here.
//! * [`ExpenseFlowRouteFact`] / [`ExpenseFlowRouteStepFact`] —
//!   field-for-field mirrors of the workflow facts above.
//!   Composition copies them 1:1 into
//!   `workflow::ExpenseRouteFact` / `ExpenseRouteStepFact`.
//!
//! TS derivation (workflow `application/flow-routing.ts`
//! `definitions("expense")`, whose Rust port is
//! `adapters/flow_resolution.rs`), executed verbatim via the landed
//! owner fns:
//!
//! * fresh route only when no approval steps are saved:
//!   `expenseRoute(company, owner, [prepared_by || created_by],
//!   false, request_kind == "payment" ? "payment" : "expense")` —
//!   here `payment: bool` maps to `SpendingKind::Payment` /
//!   `SpendingKind::Expense`, `department_only` stays `false`, and
//!   the landed [`expense_route`] runs with
//!   [`PgExpenseDepartmentPort`]. The people-local route fact's
//!   `scope` is dropped (the workflow fact carries none; TS
//!   `definitions` consumes only `steps`/`blockedReason`), and
//!   `snapshot_department_policy` derives as "the step snapshot
//!   object contains `departmentPolicyVersion`" — the TS
//!   `snapshot?.departmentPolicyVersion !== undefined` test, so a
//!   present `0`/`null` value counts, mirroring the workflow
//!   domain's own derivation for saved request steps.
//! * pool candidates only for a saved step carrying an approver
//!   pool, against a saved instance: the workflow adapter reads the
//!   latest expense instance + steps, then calls this port with
//!   `(record_id, ordinal)`. This inherent fn performs that same
//!   read (workflow `readDefinitionsInstance` /
//!   `readDefinitionsApprovalSteps` provenance, subset columns as in
//!   `expense_approval`) and delegates to the landed
//!   [`expense_pool_candidates`] with the PG department/identity
//!   ports. Absent instance, absent step, a step without a pool, or
//!   an absent claim inside the landed fn all read as the empty
//!   candidate list — exactly the TS `claim` null arm
//!   (`createExpensePoolCandidates` returns `[]`) and the workflow
//!   adapter's `has_instance`/`has_approver_pool` gates.
//! * strict spending pools: `spendingUsers(scope, role)` mapped to
//!   user ids (TS `.map(p => p.user_id!)`), with the scope company
//!   taken from `actor.company_id`. The workflow adapter only calls
//!   this for strict (`spendingPolicy`) snapshots; the document
//!   company it scopes by is the actor's company by construction
//!   (its document read is company-scoped to the actor).
//!
//! Absent-expense parity is split exactly as retained/the workflow
//! resolver has it: the *document* read (`finance_expenses` by
//! company+id) is the resolver's `FLOW_NOT_FOUND` arm and resolves
//! the batch item to `None` there; this facts port owns no record
//! read, so an absent expense surfaces here as an empty pool list
//! (no instance/claim), and an absent route owner surfaces as a
//! blocked route fact from the landed [`expense_route`] — never a
//! fabricated `None` success.
use crate::adapters::expense_ports::{PgExpenseDepartmentPort, PgExpenseIdentityPort};
use crate::adapters::expense_route::{
    ExpenseRouteFact as PeopleExpenseRouteFact, ExpenseRouteRequest, PoolInstanceFact,
    PoolStepFact, SpendingKind, expense_pool_candidates, expense_route,
};
use crate::adapters::spending_users::{SpendingScope, spending_users};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::Value;
use sqlx::{PgConnection, Row};

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// The actor facts the workflow `ExpenseFlowFactsPort` methods bind,
/// mirrored field-for-field from the workflow `FlowResolutionActor`
/// (see module docs). Composition projects its authorized context
/// onto every field 1:1; only `company_id` is consumed by these
/// reads, exactly as the retained TS ports ignore the actor.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseFlowFactsActor {
    pub user_id: String,
    pub company_id: String,
    pub assignment_id: String,
    pub role: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub has_inventory_read: bool,
    pub has_commerce_read: bool,
    pub has_leave_evidence_read: bool,
    pub has_authority_context: bool,
    pub session_id: Option<String>,
    pub authority_revision: Option<i64>,
    pub assignment_version: Option<i64>,
    pub role_revision: Option<i64>,
    pub identity_version: Option<i64>,
    pub emergency_until: Option<i64>,
    pub hr_appointment_version: Option<i64>,
}

/// One fresh-route step: field-for-field mirror of the workflow
/// `ExpenseRouteStepFact`. `snapshot_department_policy` is the
/// workflow derivation of the retained snapshot test (see module
/// docs), replacing the people-local step's full `snapshot` value.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ExpenseFlowRouteStepFact {
    pub user_id: String,
    pub authority: String,
    pub candidate_user_ids: Vec<String>,
    pub required_role: Option<String>,
    pub stage: Option<String>,
    pub snapshot_department_policy: bool,
}

/// The fresh expense route: field-for-field mirror of the workflow
/// `ExpenseRouteFact` (`steps` + `blocked_reason`; the people-local
/// route scope is dropped, as the workflow fact carries none).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ExpenseFlowRouteFact {
    pub steps: Vec<ExpenseFlowRouteStepFact>,
    pub blocked_reason: Option<String>,
}

/// Retained `snapshot?.departmentPolicyVersion !== undefined`:
/// the snapshot is an object carrying the key (any value counts).
fn snapshot_has_department_policy(snapshot: Option<&Value>) -> bool {
    snapshot
        .and_then(Value::as_object)
        .is_some_and(|object| object.contains_key("departmentPolicyVersion"))
}

/// The retained `request_kind == "payment" ? "payment" : "expense"`
/// kind selection of the fresh-route read.
fn spending_kind(payment: bool) -> SpendingKind {
    if payment {
        SpendingKind::Payment
    } else {
        SpendingKind::Expense
    }
}

/// Map the landed people-local route fact onto the workflow-mirror
/// fact: scope dropped, snapshot reduced to the department-policy
/// verdict, blocked reason copied verbatim.
fn flow_route_from_people(route: PeopleExpenseRouteFact) -> ExpenseFlowRouteFact {
    ExpenseFlowRouteFact {
        steps: route
            .steps
            .into_iter()
            .map(|step| ExpenseFlowRouteStepFact {
                user_id: step.user_id,
                authority: step.authority,
                candidate_user_ids: step.candidate_user_ids,
                required_role: step.required_role,
                stage: step.stage,
                snapshot_department_policy: snapshot_has_department_policy(step.snapshot.as_ref()),
            })
            .collect(),
        blocked_reason: route.blocked_reason,
    }
}

/// Workflow `readDefinitionsInstance` (latest expense instance),
/// subset columns the pool revalidation binds. Binds: company,
/// record_id.
const SQL_LATEST_EXPENSE_INSTANCE: &str = "SELECT id,company_id,branch_id,department_id FROM approval_instances WHERE company_id=$1 AND record_type='expense' AND record_id=$2 ORDER BY insertion_order DESC LIMIT 1";

/// Workflow `readDefinitionsApprovalSteps` (steps by instance,
/// ordinal order), subset columns `PoolStepFact` consumes.
/// Binds: instance_id.
const SQL_EXPENSE_INSTANCE_STEPS: &str = "SELECT ordinal,approver_user_id,state,stage,required_role,approver_pool_json,route_snapshot_json FROM approval_steps WHERE instance_id=$1 ORDER BY ordinal";

#[derive(Clone, Debug)]
struct InstanceRow {
    id: String,
    company_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
}

#[derive(Clone, Debug)]
struct StepRow {
    ordinal: i64,
    approver_user_id: String,
    state: String,
    stage: Option<String>,
    required_role: Option<String>,
    approver_pool_json: Option<String>,
    route_snapshot_json: Option<String>,
}

impl StepRow {
    fn has_pool(&self) -> bool {
        self.approver_pool_json
            .as_deref()
            .is_some_and(|value| !value.is_empty())
    }

    fn snapshot(&self) -> Value {
        serde_json::from_str(self.route_snapshot_json.as_deref().unwrap_or("{}"))
            .unwrap_or(Value::Null)
    }

    fn pool_fact(&self) -> PoolStepFact {
        PoolStepFact {
            ordinal: self.ordinal,
            approver_user_id: self.approver_user_id.clone(),
            state: self.state.clone(),
            stage: self.stage.clone(),
            required_role: self.required_role.clone(),
            candidate_user_ids: self
                .approver_pool_json
                .as_deref()
                .and_then(|raw| serde_json::from_str::<Vec<String>>(raw).ok())
                .unwrap_or_default(),
            snapshot: Some(self.snapshot()),
        }
    }
}

/// Workflow `ExpenseFlowFactsPort` binding (adapter shape): the
/// landed people-local route/pool/spending reads above, projected
/// by composition onto the workflow facts 1:1 in the trait impl it
/// writes. Stateless; every read runs on the caller's connection.
pub struct PgExpenseFlowFacts;

pub struct ExpenseFlowRouteRequest<'a> {
    pub actor: &'a ExpenseFlowFactsActor,
    pub company: &'a str,
    pub owner_user_id: &'a str,
    pub excluded: &'a [&'a str],
    pub payment: bool,
    pub now: TimestampMillis,
}

impl PgExpenseFlowFacts {
    /// Fresh spending route for one owner with no saved steps
    /// (the workflow adapter's `approvalSteps.is_empty()` arm):
    /// `payment` selects the `payment` spending kind, otherwise
    /// `expense`; `excluded` is the retained
    /// `[prepared_by || created_by]` of the caller. The landed
    /// modern `expense_route` runs verbatim with the PG department
    /// port; a blocked route returns its blocked fact unchanged.
    pub async fn expense_route(
        &self,
        connection: &mut PgConnection,
        request: ExpenseFlowRouteRequest<'_>,
    ) -> TxResult<ExpenseFlowRouteFact> {
        let ExpenseFlowRouteRequest {
            actor: _actor,
            company,
            owner_user_id,
            excluded,
            payment,
            now,
        } = request;
        let excluded: Vec<String> = excluded.iter().map(|id| (*id).to_owned()).collect();
        let mut department = PgExpenseDepartmentPort;
        let route = expense_route(
            connection,
            &mut department,
            ExpenseRouteRequest {
                company_id: company,
                user_id: owner_user_id,
                excluded: &excluded,
                department_only: false,
                kind: spending_kind(payment),
                now,
            },
        )
        .await?;
        Ok(flow_route_from_people(route))
    }

    /// Saved-pool revalidation for one step ordinal of one expense
    /// record (the workflow adapter's pool gate): reads the latest
    /// expense instance and its steps under the actor's company,
    /// then runs the landed `expense_pool_candidates` verbatim for
    /// the pooled step at `ordinal`. No instance, no such step, or
    /// a step without an approver pool reads as the empty list,
    /// exactly as retained.
    pub async fn expense_pool_candidates(
        &self,
        connection: &mut PgConnection,
        actor: &ExpenseFlowFactsActor,
        record_id: &str,
        ordinal: i64,
        now: TimestampMillis,
    ) -> TxResult<Vec<String>> {
        let instance_row = sqlx::query(SQL_LATEST_EXPENSE_INSTANCE)
            .bind(&actor.company_id)
            .bind(record_id)
            .fetch_optional(&mut *connection)
            .await?;
        let Some(instance_row) = instance_row else {
            return Ok(Vec::new());
        };
        let instance = InstanceRow {
            id: instance_row.try_get("id")?,
            company_id: instance_row
                .try_get::<Option<String>, _>("company_id")?
                .unwrap_or_else(|| actor.company_id.clone()),
            branch_id: instance_row.try_get("branch_id")?,
            department_id: instance_row.try_get("department_id")?,
        };
        let step_rows = sqlx::query(SQL_EXPENSE_INSTANCE_STEPS)
            .bind(&instance.id)
            .fetch_all(&mut *connection)
            .await?;
        let mut steps = Vec::with_capacity(step_rows.len());
        for row in step_rows {
            steps.push(StepRow {
                ordinal: row.try_get("ordinal")?,
                approver_user_id: row.try_get("approver_user_id")?,
                state: row.try_get("state")?,
                stage: row.try_get("stage")?,
                required_role: row.try_get("required_role")?,
                approver_pool_json: row.try_get("approver_pool_json")?,
                route_snapshot_json: row.try_get("route_snapshot_json")?,
            });
        }
        let Some(step) = steps.iter().find(|step| step.ordinal == ordinal) else {
            return Ok(Vec::new());
        };
        if !step.has_pool() {
            return Ok(Vec::new());
        }
        let instance_fact = PoolInstanceFact {
            record_id: record_id.to_owned(),
            company_id: instance.company_id,
            branch_id: instance.branch_id,
            department_id: instance.department_id,
        };
        let step_fact = step.pool_fact();
        let facts: Vec<PoolStepFact> = steps.iter().map(StepRow::pool_fact).collect();
        let mut department = PgExpenseDepartmentPort;
        let mut identities = PgExpenseIdentityPort;
        expense_pool_candidates(
            connection,
            &mut department,
            &mut identities,
            &instance_fact,
            &step_fact,
            &facts,
            now,
        )
        .await
    }

    /// Strict `spendingUsers(scope, role)` user ids for the actor's
    /// company at the given branch/department scope (the workflow
    /// adapter's strict-snapshot pools for finance approvers and
    /// treasurers).
    pub async fn expense_spending_users(
        &self,
        connection: &mut PgConnection,
        actor: &ExpenseFlowFactsActor,
        branch_id: Option<&str>,
        department_id: Option<&str>,
        role: &str,
        now: TimestampMillis,
    ) -> TxResult<Vec<String>> {
        let scope = SpendingScope {
            company_id: actor.company_id.clone(),
            branch_id: branch_id.map(str::to_owned),
            department_id: department_id.map(str::to_owned),
        };
        Ok(spending_users(connection, &scope, Some(role), now)
            .await?
            .into_iter()
            .map(|person| person.user_id)
            .collect())
    }
}

/// One approval step handed to the workflow open port
/// (field-for-field the workflow `StaffApprovalStep` subset).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseApprovalOpenStep {
    pub user_id: String,
    pub authority: String,
    pub candidate_user_ids: Vec<String>,
    pub required_role: Option<String>,
    pub stage: Option<String>,
    /// `JSON.stringify(step.snapshot)` when the step carries one.
    pub snapshot_json: Option<String>,
}

/// Workflow approval-open request for one expense submission
/// (field-for-field the workflow `OpenOwnerApproval` subset with
/// `kind = "expense"` and `phase = "request"` fixed by the submit
/// path; `assignee` is always `None`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseSubmissionOpenRequest {
    pub key: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub record_id: String,
    pub phase: String,
    pub requester_user_id: String,
    pub assignee_user_id: Option<String>,
    pub record_version: i64,
    pub steps: Vec<ExpenseApprovalOpenStep>,
    pub now: i64,
}

/// Workflow-owned approval-open port. People Payroll has no
/// workflow dependency; composition binds this to the landed
/// workflow `open_owner_approval` (instance/step writes, cycle
/// supersede, same-key replay). Errors propagate unchanged.
pub trait ExpenseApprovalOpenPort: Send + Sync {
    fn open_submission<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a ExpenseSubmissionOpenRequest,
    ) -> PgWorkFuture<'a, String, BusinessError>;
}

/// Fail-loud unbound open port (expense precedent): an unbound
/// submission can never fabricate an approval instance.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoExpenseApprovalOpenPort;

impl ExpenseApprovalOpenPort for NoExpenseApprovalOpenPort {
    fn open_submission<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _request: &'a ExpenseSubmissionOpenRequest,
    ) -> PgWorkFuture<'a, String, BusinessError> {
        Box::pin(
            async move { Err(crate::domain::expense::expense_approval_port_unavailable().into()) },
        )
    }
}

/// Failure of [`PgExpenseFlowFacts::submit_expense_claim`]: a
/// transaction/business error, the setup-requirements list
/// (composition throws it joined as `422 EXPENSE_SETUP_REQUIRED`),
/// or the route blocked reason (`422 EXPENSE_ROUTE_REQUIRED`
/// verbatim).
#[derive(Debug)]
pub enum ExpenseSubmitError {
    Tx(PgTransactionError<BusinessError>),
    SetupRequired(Vec<String>),
    RouteBlocked(String),
}

impl From<PgTransactionError<BusinessError>> for ExpenseSubmitError {
    fn from(error: PgTransactionError<BusinessError>) -> Self {
        Self::Tx(error)
    }
}

impl From<sqlx::Error> for ExpenseSubmitError {
    fn from(error: sqlx::Error) -> Self {
        Self::Tx(PgTransactionError::from(error))
    }
}

/// Staff facts the retained submit reads (`activeStaff` subset).
/// Supplied by composition from its selected-work staff read;
/// `own` likewise arrives pre-resolved (TS `samePerson` alias
/// resolution stays composition's identity port).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseSubmitStaffFacts {
    pub user_id: String,
    pub person_id: String,
    pub engagement_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub start_date: String,
    pub end_date: Option<String>,
    pub level_active: bool,
}

/// Pure submit verdict over already-read facts.
#[derive(Clone, Debug, PartialEq)]
pub enum ExpenseSubmitDecision {
    Ready,
    Denied(BusinessError),
    SetupRequired(Vec<String>),
    RouteBlocked(String),
}

/// Retained V2 submit gates (`createTransitionExpenseV2`, submit
/// arm) in exact order over already-read facts: owner/status/
/// cancelled (`403 EXPENSE_OWNER_REQUIRED`) → setup requirements
/// (`422 EXPENSE_SETUP_REQUIRED`, joined list) → route blocked
/// (`422 EXPENSE_ROUTE_REQUIRED`, reason verbatim; empty reason
/// is JS-falsy and passes).
pub fn expense_submit_decision(
    own: bool,
    row: &crate::domain::expense::ExpenseRow,
    problems: &[String],
    route_blocked_reason: Option<&str>,
) -> ExpenseSubmitDecision {
    if !own || !["draft", "rejected"].contains(&row.status.as_str()) || row.cancelled_at.is_some() {
        return ExpenseSubmitDecision::Denied(BusinessError::new(
            FailureKind::Forbidden,
            "EXPENSE_OWNER_REQUIRED",
            "Only the claimant or preparer can submit an editable claim.",
        ));
    }
    if !problems.is_empty() {
        return ExpenseSubmitDecision::SetupRequired(problems.to_vec());
    }
    if let Some(reason) = route_blocked_reason && !reason.is_empty() {
        return ExpenseSubmitDecision::RouteBlocked(reason.to_owned());
    }
    ExpenseSubmitDecision::Ready
}

/// Build the workflow open request from the landed people route
/// fact: phase `request`, requester is the claimant staff user,
/// assignee `null`, scope from the route scope, record version is
/// the post-submit version — exactly the retained
/// `openApproval(key, 'expense', id, 'request', staff.user_id,
/// null, route, expectedVersion + 1)` call.
pub fn expense_submission_open_request(
    key: &str,
    company_id: &str,
    record_id: &str,
    staff_user_id: &str,
    route: &PeopleExpenseRouteFact,
    expected_version: i64,
    now: TimestampMillis,
) -> ExpenseSubmissionOpenRequest {
    ExpenseSubmissionOpenRequest {
        key: key.to_owned(),
        company_id: company_id.to_owned(),
        branch_id: route.scope.branch_id.clone(),
        department_id: route.scope.department_id.clone(),
        record_id: record_id.to_owned(),
        phase: "request".to_owned(),
        requester_user_id: staff_user_id.to_owned(),
        assignee_user_id: None,
        record_version: expected_version + 1,
        steps: route
            .steps
            .iter()
            .map(|step| ExpenseApprovalOpenStep {
                user_id: step.user_id.clone(),
                authority: step.authority.clone(),
                candidate_user_ids: step.candidate_user_ids.clone(),
                required_role: step.required_role.clone(),
                stage: step.stage.clone(),
                snapshot_json: step.snapshot.as_ref().map(|v| v.to_string()),
            })
            .collect(),
        now: now.get(),
    }
}

/// Result of a successful expense submission.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseSubmitOutcome {
    pub instance_id: String,
    pub stage: String,
    pub status: &'static str,
    pub version: i64,
}

impl PgExpenseFlowFacts {
    /// Submit one expense claim in retained effect order:
    ///
    /// 1. pure gates + setup requirements (landed
    ///    `setup_problems` over the supplied staff/evidence facts);
    /// 2. fresh spending route via the landed `expense_route`
    ///    verbatim (full steps + scope preserved for the open);
    /// 3. route-blocked refusal (reason verbatim);
    /// 4. version/status guard equivalent — the DB row must still
    ///    be at `expected_version` in a submittable state (the
    ///    retained staged `pp_guard_expense_draft_rejected`
    ///    assertion, evaluated immediately here; missing row is
    ///    `EXPENSE_NOT_FOUND`, stale is `EXPENSE_CHANGED`);
    /// 5. workflow open via the bound port;
    /// 6. people-owned transition via the registered
    ///    `pp_expense_workflow_stmt_2` verbatim (employee/
    ///    engagement/scope from staff facts, first route stage,
    ///    version+1).
    ///
    /// Receipt/category staged guards and command replay stay
    /// with the composition-owned submit binding (see module
    /// docs); this executor owns gates 1–6 on the caller's
    /// connection inside its transaction.
    #[allow(clippy::too_many_arguments)]
    pub async fn submit_expense_claim<P>(
        &self,
        connection: &mut PgConnection,
        port: &P,
        actor: &ExpenseFlowFactsActor,
        key: &str,
        row: &crate::domain::expense::ExpenseRow,
        expected_version: i64,
        own: bool,
        staff: &ExpenseSubmitStaffFacts,
        has_receipt: bool,
        now: TimestampMillis,
    ) -> Result<ExpenseSubmitOutcome, ExpenseSubmitError>
    where
        P: ExpenseApprovalOpenPort,
    {
        let problems = crate::domain::expense::setup_problems(
            row,
            Some(staff.start_date.as_str()),
            staff.end_date.as_deref(),
            staff.level_active,
            has_receipt,
        );
        // Gate 1 (owner/status/cancelled) precedes route reads in
        // retained order; requirements were computed above from
        // already-read facts, route reads follow.
        if !own
            || !["draft", "rejected"].contains(&row.status.as_str())
            || row.cancelled_at.is_some()
        {
            return Err(ExpenseSubmitError::Tx(
                match expense_submit_decision(own, row, &problems, None) {
                    ExpenseSubmitDecision::Denied(error) => error.into(),
                    _ => unreachable!("owner gate just failed"),
                },
            ));
        }

        let prepared_by = row
            .prepared_by
            .clone()
            .unwrap_or_else(|| row.created_by.clone());
        let mut department = PgExpenseDepartmentPort;
        let route = expense_route(
            connection,
            &mut department,
            ExpenseRouteRequest {
                company_id: &actor.company_id,
                user_id: &staff.user_id,
                excluded: std::slice::from_ref(&prepared_by),
                department_only: false,
                kind: spending_kind(row.request_kind == "payment"),
                now,
            },
        )
        .await?;

        match expense_submit_decision(own, row, &problems, route.blocked_reason.as_deref()) {
            ExpenseSubmitDecision::Ready => {}
            ExpenseSubmitDecision::Denied(error) => {
                return Err(ExpenseSubmitError::Tx(error.into()));
            }
            ExpenseSubmitDecision::SetupRequired(problems) => {
                return Err(ExpenseSubmitError::SetupRequired(problems));
            }
            ExpenseSubmitDecision::RouteBlocked(reason) => {
                return Err(ExpenseSubmitError::RouteBlocked(reason));
            }
        }

        let current: Option<(i64, String, Option<i64>)> = sqlx::query_as(
            "SELECT version::bigint,status,cancelled_at FROM finance_expenses WHERE id=$1 AND company_id=$2",
        )
        .bind(&row.id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *connection)
        .await?;
        let Some((current_version, current_status, cancelled_at)) = current else {
            return Err(ExpenseSubmitError::Tx(
                crate::domain::expense::expense_not_found().into(),
            ));
        };
        if current_version != expected_version
            || !["draft", "rejected"].contains(&current_status.as_str())
            || cancelled_at.is_some()
        {
            return Err(ExpenseSubmitError::Tx(
                crate::domain::expense::changed("EXPENSE_CHANGED").into(),
            ));
        }

        let Some(first_stage) = route.steps.first().map(|step| step.stage.clone()) else {
            return Err(ExpenseSubmitError::Tx(
                BusinessError::new(
                    FailureKind::Conflict,
                    "EXPENSE_ROUTE_REQUIRED",
                    "The approval route for this expense is blocked.",
                )
                .into(),
            ));
        };
        let first_stage = first_stage.unwrap_or_default();

        let request = expense_submission_open_request(
            key,
            &actor.company_id,
            &row.id,
            &staff.user_id,
            &route,
            expected_version,
            now,
        );
        let instance_id = port.open_submission(connection, &request).await?;

        let stmt = crate::adapters::native_command_sql::statement("pp_expense_workflow_stmt_2")
            .expect("expense workflow stmt 2 must be registered");
        sqlx::query(sqlx::AssertSqlSafe(stmt.sql))
            .bind(&staff.person_id)
            .bind(&staff.engagement_id)
            .bind(&staff.branch_id)
            .bind(&staff.department_id)
            .bind(&first_stage)
            .bind(now.get())
            .bind(now.get())
            .bind(&row.id)
            .execute(&mut *connection)
            .await?;

        Ok(ExpenseSubmitOutcome {
            instance_id,
            stage: first_stage,
            status: "in_review",
            version: expected_version + 1,
        })
    }
}

/// Workflow close-approvals request for the expense cancel arm
/// (field-for-field the workflow `close_owner_approvals` inputs
/// with `kind = "expense"` fixed; the retained action is always
/// `cancel`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseCloseRequest {
    pub key: String,
    pub company_id: String,
    pub record_id: String,
    pub user_id: String,
    pub reason: String,
    pub expected_version: i64,
    pub now: i64,
}

/// Workflow-owned close-approvals port. Composition binds this to
/// the landed workflow `close_owner_approvals`. Errors propagate
/// unchanged.
pub trait ExpenseApprovalClosePort: Send + Sync {
    fn close_approvals<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a ExpenseCloseRequest,
    ) -> PgWorkFuture<'a, (), BusinessError>;
}

/// Fail-loud unbound close port (expense precedent).
#[derive(Clone, Copy, Debug, Default)]
pub struct NoExpenseApprovalClosePort;

impl ExpenseApprovalClosePort for NoExpenseApprovalClosePort {
    fn close_approvals<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _request: &'a ExpenseCloseRequest,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(
            async move { Err(crate::domain::expense::expense_approval_port_unavailable().into()) },
        )
    }
}

/// Pure cancel verdict over already-read facts.
#[derive(Clone, Debug, PartialEq)]
pub enum ExpenseCancelDecision {
    Ready,
    Denied(BusinessError),
}

/// Retained V2 cancel gates (`createTransitionExpenseV2`, cancel
/// arm) in exact order: the shared non-submit reason gate first
/// (`422 REASON_REQUIRED`, trimmed length ≥ 3), then the owner
/// gate — requester (`own`, pre-resolved by composition exactly
/// as submit) in `draft`/`rejected`/`in_review` and not cancelled
/// (`403 EXPENSE_OWNER_REQUIRED`).
pub fn expense_cancel_decision(
    own: bool,
    row: &crate::domain::expense::ExpenseRow,
    reason: &str,
) -> ExpenseCancelDecision {
    if reason.trim().len() < 3 {
        return ExpenseCancelDecision::Denied(BusinessError::new(
            FailureKind::InvalidInput,
            "REASON_REQUIRED",
            "Record the reason for this decision.",
        ));
    }
    if !own
        || !["draft", "rejected", "in_review"].contains(&row.status.as_str())
        || row.cancelled_at.is_some()
    {
        return ExpenseCancelDecision::Denied(BusinessError::new(
            FailureKind::Forbidden,
            "EXPENSE_OWNER_REQUIRED",
            "Only the requester can cancel an unposted claim.",
        ));
    }
    ExpenseCancelDecision::Ready
}

/// Result of a successful expense cancellation. `status` is the
/// retained mutation result status (`cancelled`); the DB row lands
/// at `status='rejected'` / `workflow_stage='cancelled'` via
/// `pp_expense_workflow_stmt_3`, exactly as retained.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseCancelOutcome {
    pub status: &'static str,
    pub version: i64,
}

impl PgExpenseFlowFacts {
    /// Cancel one expense claim in retained effect order:
    ///
    /// 1. pure gates (reason → owner/status/cancelled);
    /// 2. version guard equivalent — the DB row must still be at
    ///    `expected_version` in a cancellable state (the retained
    ///    staged `PP_GUARD_EXPENSE_CANCEL_VERSION` assertion,
    ///    evaluated immediately here, before the close exactly as
    ///    the staged list orders it; missing row is
    ///    `EXPENSE_NOT_FOUND`, stale is `EXPENSE_CHANGED`);
    /// 3. workflow close via the bound port (`cancel` for every
    ///    open expense instance);
    /// 4. people-owned transition via the registered
    ///    `pp_expense_workflow_stmt_3` verbatim (cancelled stage/
    ///    rejected status, `cancelled_at`, rejection reason,
    ///    version+1).
    ///
    /// Command replay stays with the composition-owned binding.
    #[allow(clippy::too_many_arguments)]
    pub async fn cancel_expense_claim<P>(
        &self,
        connection: &mut PgConnection,
        port: &P,
        actor: &ExpenseFlowFactsActor,
        key: &str,
        row: &crate::domain::expense::ExpenseRow,
        expected_version: i64,
        own: bool,
        reason: &str,
        now: TimestampMillis,
    ) -> TxResult<ExpenseCancelOutcome>
    where
        P: ExpenseApprovalClosePort,
    {
        match expense_cancel_decision(own, row, reason) {
            ExpenseCancelDecision::Ready => {}
            ExpenseCancelDecision::Denied(error) => return Err(error.into()),
        }

        let current: Option<(i64, String, Option<i64>)> = sqlx::query_as(
            "SELECT version::bigint,status,cancelled_at FROM finance_expenses WHERE id=$1 AND company_id=$2",
        )
        .bind(&row.id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *connection)
        .await?;
        let Some((current_version, current_status, cancelled_at)) = current else {
            return Err(crate::domain::expense::expense_not_found().into());
        };
        if current_version != expected_version
            || !["draft", "rejected", "in_review"].contains(&current_status.as_str())
            || cancelled_at.is_some()
        {
            return Err(crate::domain::expense::changed("EXPENSE_CHANGED").into());
        }

        let request = ExpenseCloseRequest {
            key: key.to_owned(),
            company_id: actor.company_id.clone(),
            record_id: row.id.clone(),
            user_id: actor.user_id.clone(),
            reason: reason.to_owned(),
            expected_version,
            now: now.get(),
        };
        port.close_approvals(connection, &request).await?;

        let stmt = crate::adapters::native_command_sql::statement("pp_expense_workflow_stmt_3")
            .expect("expense workflow stmt 3 must be registered");
        sqlx::query(sqlx::AssertSqlSafe(stmt.sql))
            .bind(now.get())
            .bind(reason)
            .bind(now.get())
            .bind(&row.id)
            .execute(&mut *connection)
            .await?;

        Ok(ExpenseCancelOutcome {
            status: "cancelled",
            version: expected_version + 1,
        })
    }
}

/// Workflow prepare-decision request (field-for-field the workflow
/// `prepare_owner_decision` inputs with `kind = "expense"` fixed,
/// plus the retained TS `override` flag — see the port docs on the
/// workflow port's current override gap).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpensePrepareRequest {
    pub key: String,
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub record_id: String,
    pub approve: bool,
    pub note: String,
    pub expected_version: i64,
    pub override_decision: bool,
    pub now: i64,
}

/// Workflow prepare-decision outcome: the TS `decision.final` /
/// `decision.next?.stage` pair plus the instance phase. The landed
/// workflow port returns only `final_decision`/`phase`; composition
/// derives `next_stage` from the advanced instance's next pending
/// step when binding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpensePrepareOutcome {
    pub final_decision: bool,
    pub next_stage: Option<String>,
    pub phase: String,
}

/// Workflow-owned prepare-decision port. Composition binds this to
/// the landed workflow `prepare_owner_decision`. Errors propagate
/// unchanged.
pub trait ExpenseApprovalPreparePort: Send + Sync {
    fn prepare_decision<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a ExpensePrepareRequest,
    ) -> PgWorkFuture<'a, ExpensePrepareOutcome, BusinessError>;
}

/// Fail-loud unbound prepare port (expense precedent).
#[derive(Clone, Copy, Debug, Default)]
pub struct NoExpenseApprovalPreparePort;

impl ExpenseApprovalPreparePort for NoExpenseApprovalPreparePort {
    fn prepare_decision<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _request: &'a ExpensePrepareRequest,
    ) -> PgWorkFuture<'a, ExpensePrepareOutcome, BusinessError> {
        Box::pin(
            async move { Err(crate::domain::expense::expense_approval_port_unavailable().into()) },
        )
    }
}

/// Which retained arm a decision takes (also the people-write arm).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExpenseDecisionArm {
    /// GL-return arm (`pp_expense_workflow_stmt_4`, no port call).
    GlReturn,
    /// Decide arm (`pp_expense_workflow_stmt_6`).
    Decision,
    /// Accounts-approval arm (`pp_expense_workflow_stmt_5`).
    AccountingApproval,
}

/// Pre-port branch selection in retained TS order: shared reason
/// gate (`422 REASON_REQUIRED`, trimmed ≥ 3 — all non-submit
/// actions), then the GL-return arm predicate (`gl_posting` +
/// `approved` + reject), then the pending gate
/// (`409 EXPENSE_NOT_PENDING` via the landed changed code).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExpenseDecisionPre {
    GlReturn,
    Decide,
}

pub fn expense_decision_pre_gates(
    row: &crate::domain::expense::ExpenseRow,
    reason: &str,
    approve: bool,
) -> Result<ExpenseDecisionPre, BusinessError> {
    if reason.trim().len() < 3 {
        return Err(BusinessError::invalid(
            "REASON_REQUIRED",
            "Record the reason for this decision.",
        ));
    }
    if row.workflow_stage == "gl_posting" && row.status == "approved" && !approve {
        return Ok(ExpenseDecisionPre::GlReturn);
    }
    if row.status != "in_review" || row.cancelled_at.is_some() {
        return Err(crate::domain::expense::changed("EXPENSE_NOT_PENDING"));
    }
    Ok(ExpenseDecisionPre::Decide)
}

/// Result of a successful people-side decision application.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseDecisionApplication {
    pub arm: ExpenseDecisionArm,
    pub status: String,
    pub stage: String,
    pub version: i64,
    pub final_decision: bool,
}

fn expense_stmt(kind: &str) -> &'static crate::adapters::native_command_sql::NativeStatement {
    crate::adapters::native_command_sql::statement(kind)
        .expect("expense workflow statement must be registered")
}

impl PgExpenseFlowFacts {
    /// Apply one expense decision in retained effect order:
    ///
    /// 1. pure pre-gates (reason → GL-return arm → pending);
    /// 2. GL-return arm: landed `plan_gl_return`, DB version
    ///    guard read, `pp_expense_workflow_stmt_4` — no port call,
    ///    exactly as retained;
    /// 3. decide arms: workflow prepare via the bound port, then
    ///    the landed pure `plan_decision` (accounting-required and
    ///    independence gates, status/stage transition);
    /// 4. DB version guard read (the retained staged version
    ///    assertions, evaluated immediately here — missing row
    ///    `EXPENSE_NOT_FOUND`, stale `EXPENSE_CHANGED`);
    /// 5. people write: `pp_expense_workflow_stmt_5` on the
    ///    accounts-approval arm, else `pp_expense_workflow_stmt_6`
    ///    (rejection reason only on reject).
    ///
    /// All writes run on the caller's transaction; a failure after
    /// the port prepare relies on that transaction rolling back,
    /// exactly as the retained staged-effects commit discards the
    /// whole command. Notifications stay composition's.
    #[allow(clippy::too_many_arguments)]
    pub async fn apply_expense_decision<P>(
        &self,
        connection: &mut PgConnection,
        port: &P,
        actor: &ExpenseFlowFactsActor,
        key: &str,
        row: &crate::domain::expense::ExpenseRow,
        expected_version: i64,
        approve: bool,
        reason: &str,
        override_decision: bool,
        now: TimestampMillis,
    ) -> TxResult<ExpenseDecisionApplication>
    where
        P: ExpenseApprovalPreparePort,
    {
        let input = crate::domain::expense::ExpenseDecisionInput {
            expected_version,
            reason: reason.to_owned(),
            override_decision,
        };
        match expense_decision_pre_gates(row, reason, approve)? {
            ExpenseDecisionPre::GlReturn => {
                let plan = crate::domain::expense::plan_gl_return(&input, row)?;
                Self::guard_expense_version(
                    connection,
                    &actor.company_id,
                    &row.id,
                    expected_version,
                )
                .await?;
                let stmt = expense_stmt("pp_expense_workflow_stmt_4");
                sqlx::query(sqlx::AssertSqlSafe(stmt.sql))
                    .bind(reason)
                    .bind(now.get())
                    .bind(&row.id)
                    .execute(&mut *connection)
                    .await?;
                Ok(ExpenseDecisionApplication {
                    arm: ExpenseDecisionArm::GlReturn,
                    status: plan.status,
                    stage: plan.stage,
                    version: plan.version,
                    final_decision: plan.final_decision,
                })
            }
            ExpenseDecisionPre::Decide => {
                let request = ExpensePrepareRequest {
                    key: key.to_owned(),
                    company_id: actor.company_id.clone(),
                    user_id: actor.user_id.clone(),
                    assignment_id: actor.assignment_id.clone(),
                    role: actor.role.clone(),
                    record_id: row.id.clone(),
                    approve,
                    note: reason.to_owned(),
                    expected_version,
                    override_decision,
                    now: now.get(),
                };
                let prepared = port.prepare_decision(connection, &request).await?;
                let plan = crate::domain::expense::plan_decision(
                    &actor.user_id,
                    &input,
                    row,
                    approve,
                    prepared.final_decision,
                    prepared.next_stage.as_deref(),
                )?;
                Self::guard_expense_version(
                    connection,
                    &actor.company_id,
                    &row.id,
                    expected_version,
                )
                .await?;

                let (arm, status, stage) = if plan.status == "approved" {
                    let stmt = expense_stmt("pp_expense_workflow_stmt_5");
                    sqlx::query(sqlx::AssertSqlSafe(stmt.sql))
                        .bind(&actor.user_id)
                        .bind(now.get())
                        .bind(&row.id)
                        .execute(&mut *connection)
                        .await?;
                    (
                        ExpenseDecisionArm::AccountingApproval,
                        plan.status.clone(),
                        plan.stage.clone(),
                    )
                } else {
                    let stmt = expense_stmt("pp_expense_workflow_stmt_6");
                    sqlx::query(sqlx::AssertSqlSafe(stmt.sql))
                        .bind(&plan.status)
                        .bind(&plan.stage)
                        .bind(if approve { None::<&str> } else { Some(reason) })
                        .bind(now.get())
                        .bind(&row.id)
                        .execute(&mut *connection)
                        .await?;
                    (
                        ExpenseDecisionArm::Decision,
                        plan.status.clone(),
                        plan.stage.clone(),
                    )
                };
                Ok(ExpenseDecisionApplication {
                    arm,
                    status,
                    stage,
                    version: plan.version,
                    final_decision: plan.final_decision,
                })
            }
        }
    }

    /// Immediate equivalent of the retained staged expense-version
    /// assertions: the DB row must still sit at `expected_version`.
    async fn guard_expense_version(
        connection: &mut PgConnection,
        company_id: &str,
        record_id: &str,
        expected_version: i64,
    ) -> TxResult<()> {
        let current: Option<i64> = sqlx::query_scalar(
            "SELECT version::bigint FROM finance_expenses WHERE id=$1 AND company_id=$2",
        )
        .bind(record_id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
        let Some(current_version) = current else {
            return Err(crate::domain::expense::expense_not_found().into());
        };
        if current_version != expected_version {
            return Err(crate::domain::expense::changed("EXPENSE_CHANGED").into());
        }
        Ok(())
    }
}

/// Actor facts the retained decision-evidence builders shape
/// (`StaffActor` subset). `authority_entries` carries the actor
/// authority object's entries in retained construction order
/// (composition projects its `WorkContext.authority` entries
/// 1:1 — serde_json `Value` maps are sorted, so ordered entries,
/// not a `Value` object, preserve the retained key order).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseDecisionEvidenceActor {
    pub user_id: String,
    pub company_id: String,
    pub assignment_id: String,
    pub role: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub authority_entries: Vec<(String, Value)>,
}

/// Ordered JSON object construction with JS spread semantics:
/// a repeated key overwrites the value in place (position kept),
/// matching `JSON.stringify` insertion order.
fn ordered_object_json(entries: &[(String, Value)]) -> String {
    let mut out = String::from("{");
    for (index, (key, value)) in entries.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&serde_json::to_string(key).unwrap_or_else(|_| "\"\"".into()));
        out.push(':');
        out.push_str(&value.to_string());
    }
    out.push('}');
    out
}

fn set_entry(entries: &mut Vec<(String, Value)>, key: &str, value: Value) {
    if let Some(existing) = entries.iter_mut().find(|(k, _)| k == key) {
        existing.1 = value;
    } else {
        entries.push((key.to_owned(), value));
    }
}

fn active_authority_entries(
    actor: &ExpenseDecisionEvidenceActor,
    include_scope: bool,
) -> Vec<(String, Value)> {
    let mut entries = vec![
        ("role".to_owned(), Value::String(actor.role.clone())),
        (
            "assignmentId".to_owned(),
            Value::String(actor.assignment_id.clone()),
        ),
    ];
    for (key, value) in &actor.authority_entries {
        set_entry(&mut entries, key, value.clone());
    }
    if include_scope {
        set_entry(
            &mut entries,
            "companyId",
            Value::String(actor.company_id.clone()),
        );
        set_entry(
            &mut entries,
            "branchId",
            actor.branch_id.clone().map_or(Value::Null, Value::String),
        );
        set_entry(
            &mut entries,
            "departmentId",
            actor
                .department_id
                .clone()
                .map_or(Value::Null, Value::String),
        );
    }
    entries
}

/// Plain decision evidence (`prepareDecision` non-override,
/// non-pooled arm): `{"activeAuthority":{role, assignmentId,
/// ...authority, companyId, branchId, departmentId}}` — byte-exact
/// retained key order.
pub fn plain_decision_evidence_json(actor: &ExpenseDecisionEvidenceActor) -> String {
    let authority = ordered_object_json(&active_authority_entries(actor, true));
    format!("{{\"activeAuthority\":{authority}}}")
}

/// Override decision evidence (`prepareDecision` override arm):
/// `{override, outcome, originalApproverUserId,
/// actualApproverUserId, activeAuthority:{role, assignmentId,
/// ...authority}}` — note no company/branch/department suffix.
pub fn override_decision_evidence_json(
    actor: &ExpenseDecisionEvidenceActor,
    approve: bool,
    original_approver_user_id: &str,
) -> String {
    let authority = ordered_object_json(&active_authority_entries(actor, false));
    format!(
        "{{\"override\":true,\"outcome\":{},\"originalApproverUserId\":{},\"actualApproverUserId\":{},\"activeAuthority\":{}}}",
        if approve { "\"approve\"" } else { "\"reject\"" },
        serde_json::to_string(original_approver_user_id).unwrap_or_else(|_| "\"\"".into()),
        serde_json::to_string(&actor.user_id).unwrap_or_else(|_| "\"\"".into()),
        authority,
    )
}

/// Inputs for the pooled expense evidence assembly (the retained
/// `expenseDecisionEvidence` shape). Assignments/receipts rows
/// are composition-supplied `Value`s (identity/files ports);
/// `person` is the raw JSON text from
/// [`expense_decision_person`] (`None` → `null`, the retained
/// BusinessRuleError catch); `route_snapshot_json` is the step's
/// stored snapshot text embedded verbatim.
pub struct ExpensePoolEvidenceInput<'a> {
    pub actor: &'a ExpenseDecisionEvidenceActor,
    pub company_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
    pub stage: Option<&'a str>,
    pub authority: &'a str,
    pub required_role: Option<&'a str>,
    pub route_snapshot_json: Option<&'a str>,
    pub eligible_person_ids: &'a [String],
    pub assignments: &'a [Value],
    pub person_json: Option<&'a str>,
    pub receipts: &'a [Value],
}

/// Pooled expense decision evidence, byte-exact retained shape:
/// `{actorId, companyId, branchId, departmentId, stage, authority,
/// requiredRole, route, eligiblePersonIds, activeAuthority,
/// assignments, person, receipts}`.
pub fn expense_pool_evidence_json(input: &ExpensePoolEvidenceInput<'_>) -> String {
    let opt = |value: Option<&str>| match value {
        Some(text) => serde_json::to_string(text).unwrap_or_else(|_| "null".into()),
        None => "null".to_owned(),
    };
    let route = match input.route_snapshot_json {
        Some(text) if !text.is_empty() => text.to_owned(),
        _ => "{}".to_owned(),
    };
    let person = input.person_json.unwrap_or("null");
    let assignments = serde_json::to_string(&Value::Array(input.assignments.to_vec()))
        .unwrap_or_else(|_| "[]".into());
    let receipts = serde_json::to_string(&Value::Array(input.receipts.to_vec()))
        .unwrap_or_else(|_| "[]".into());
    let eligible = serde_json::to_string(&Value::Array(
        input
            .eligible_person_ids
            .iter()
            .map(|id| Value::String(id.clone()))
            .collect(),
    ))
    .unwrap_or_else(|_| "[]".into());
    let authority = ordered_object_json(&active_authority_entries(input.actor, false));
    format!(
        "{{\"actorId\":{},\"companyId\":{},\"branchId\":{},\"departmentId\":{},\"stage\":{},\"authority\":{},\"requiredRole\":{},\"route\":{},\"eligiblePersonIds\":{},\"activeAuthority\":{},\"assignments\":{},\"person\":{},\"receipts\":{}}}",
        serde_json::to_string(&input.actor.user_id).unwrap_or_else(|_| "\"\"".into()),
        opt(Some(input.company_id)),
        opt(input.branch_id),
        opt(input.department_id),
        opt(input.stage),
        serde_json::to_string(input.authority).unwrap_or_else(|_| "\"\"".into()),
        opt(input.required_role),
        route,
        eligible,
        authority,
        assignments,
        person,
        receipts,
    )
}

/// The retained `activeStaff` row for the evidence `person` arm:
/// the Operations `staffSelect` shape (active-SQL predicate with
/// the assignment-active EXISTS on `now` binds), projected to an
/// ordered JSON object in SELECT column order. Exactly-one
/// semantics mirror the retained catch in
/// `expenseDecisionEvidence`: zero or multiple rows read `None`
/// (the caller embeds `null`); persistence failures propagate.
pub async fn expense_decision_person(
    connection: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    now: TimestampMillis,
) -> TxResult<Option<String>> {
    // `staffSelect` active variant: company + user binds flank the
    // two assignment-freshness `now` binds in retained order.
    const SQL: &str = "SELECT p.id person_id,p.user_id,p.legal_name,e.id engagement_id,e.version::bigint engagement_version,\
         e.company_id,e.branch_id,e.department_id,e.worker_type,e.start_date::text,e.end_date::text,e.manager_person_id,e.level_id,l.name level_name,l.rank::bigint level_rank,l.level_number::bigint,e.position_id,pos.is_ceo,pos.roster_required,e.self_service_top_level \
         FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id \
         LEFT JOIN staff_levels l ON l.id=e.level_id AND l.company_id=e.company_id \
         LEFT JOIN organization_positions pos ON pos.id=e.position_id AND pos.company_id=e.company_id AND pos.active=1 \
         WHERE p.company_id=$1 AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL \
         AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) \
         AND p.user_id=$4 AND EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=p.user_id AND a.company_id=p.company_id \
           AND a.revoked_at IS NULL AND iam_assignment_active(a.id,$2) AND iam_principal_active(a.user_id,a.company_id,$3) AND a.valid_from<=$2 AND a.valid_until>$3)";
    let rows = sqlx::query(SQL)
        .bind(company_id)
        .bind(now.get())
        .bind(now.get())
        .bind(user_id)
        .fetch_all(&mut *connection)
        .await?;
    if rows.len() != 1 {
        return Ok(None);
    }
    let row = &rows[0];
    const COLUMNS: &[&str] = &[
        "person_id",
        "user_id",
        "legal_name",
        "engagement_id",
        "engagement_version",
        "company_id",
        "branch_id",
        "department_id",
        "worker_type",
        "start_date",
        "end_date",
        "manager_person_id",
        "level_id",
        "level_name",
        "level_rank",
        "level_number",
        "position_id",
        "is_ceo",
        "roster_required",
        "self_service_top_level",
    ];
    let mut entries: Vec<(String, Value)> = Vec::with_capacity(COLUMNS.len());
    for column in COLUMNS {
        let value = if let Ok(Some(flag)) = row.try_get::<Option<bool>, _>(*column) {
            Value::Bool(flag)
        } else if let Ok(Some(number)) = row.try_get::<Option<i32>, _>(*column) {
            Value::Number(number.into())
        } else if let Ok(Some(number)) = row.try_get::<Option<i64>, _>(*column) {
            Value::Number(number.into())
        } else if let Ok(Some(text)) = row.try_get::<Option<String>, _>(*column) {
            Value::String(text)
        } else {
            Value::Null
        };
        entries.push(((*column).to_owned(), value));
    }
    Ok(Some(ordered_object_json(&entries)))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::adapters::expense_route::{ExpenseRouteFact, RouteStepFact};
    use crate::adapters::spending_users::SpendingScope;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use serde_json::json;
    use sqlx::Connection;

    const NOW: i64 = 1_768_478_400_000; // 2026-01-15T12:00:00Z

    fn now() -> TimestampMillis {
        TimestampMillis::new(NOW)
    }

    fn actor() -> ExpenseFlowFactsActor {
        ExpenseFlowFactsActor {
            user_id: "boss-user".into(),
            company_id: "company".into(),
            assignment_id: "a-boss".into(),
            role: "holding_owner".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept-a".into()),
            has_inventory_read: false,
            has_commerce_read: false,
            has_leave_evidence_read: false,
            has_authority_context: true,
            session_id: Some("session-1".into()),
            authority_revision: Some(1),
            assignment_version: Some(1),
            role_revision: None,
            identity_version: None,
            emergency_until: None,
            hr_appointment_version: None,
        }
    }

    #[test]
    fn snapshot_policy_verdict_counts_any_present_value() {
        // TS `departmentPolicyVersion !== undefined`: present 0/null
        // count; absent, null snapshot and non-objects do not.
        assert!(snapshot_has_department_policy(Some(
            &json!({"departmentPolicyVersion": 0})
        )));
        assert!(snapshot_has_department_policy(Some(
            &json!({"departmentPolicyVersion": null})
        )));
        assert!(!snapshot_has_department_policy(Some(&json!({}))));
        assert!(!snapshot_has_department_policy(Some(&Value::Null)));
        assert!(!snapshot_has_department_policy(Some(&json!("dept"))));
        assert!(!snapshot_has_department_policy(None));
    }

    #[test]
    fn payment_flag_selects_the_retained_spending_kind() {
        assert_eq!(spending_kind(false).as_str(), "expense");
        assert_eq!(spending_kind(true).as_str(), "payment");
    }

    #[test]
    fn people_route_maps_1_to_1_onto_the_workflow_mirror_fact() {
        let route = ExpenseRouteFact {
            scope: SpendingScope {
                company_id: "company".into(),
                branch_id: Some("branch".into()),
                department_id: Some("dept-a".into()),
            },
            steps: vec![
                RouteStepFact {
                    user_id: "boss-user".into(),
                    authority: "department".into(),
                    candidate_user_ids: vec!["boss-user".into()],
                    required_role: None,
                    stage: Some("department_approval".into()),
                    snapshot: Some(json!({"departmentPolicyVersion": 2})),
                },
                RouteStepFact {
                    user_id: "preparer-user".into(),
                    authority: "named".into(),
                    candidate_user_ids: vec!["preparer-user".into(), "preparer2-user".into()],
                    required_role: Some("finance_preparer".into()),
                    stage: Some("accounts_review".into()),
                    snapshot: Some(json!({"spendingPolicy": 1})),
                },
            ],
            blocked_reason: None,
        };
        let mapped = flow_route_from_people(route);
        assert_eq!(
            mapped,
            ExpenseFlowRouteFact {
                steps: vec![
                    ExpenseFlowRouteStepFact {
                        user_id: "boss-user".into(),
                        authority: "department".into(),
                        candidate_user_ids: vec!["boss-user".into()],
                        required_role: None,
                        stage: Some("department_approval".into()),
                        snapshot_department_policy: true,
                    },
                    ExpenseFlowRouteStepFact {
                        user_id: "preparer-user".into(),
                        authority: "named".into(),
                        candidate_user_ids: vec!["preparer-user".into(), "preparer2-user".into()],
                        required_role: Some("finance_preparer".into()),
                        stage: Some("accounts_review".into()),
                        snapshot_department_policy: false,
                    },
                ],
                blocked_reason: None,
            }
        );

        // Blocked routes keep their reason and empty step list.
        let blocked = flow_route_from_people(ExpenseRouteFact {
            scope: SpendingScope {
                company_id: "company".into(),
                branch_id: None,
                department_id: None,
            },
            steps: Vec::new(),
            blocked_reason: Some("Assign a reporting manager.".into()),
        });
        assert!(blocked.steps.is_empty());
        assert_eq!(
            blocked.blocked_reason.as_deref(),
            Some("Assign a reporting manager.")
        );
    }

    // -- DB-gated -----------------------------------------------------------

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('branch','branch','main','Main branch','company','branch'),\
             ('dept-a','department','dept-a','Department A','company','branch');\
             INSERT INTO staff_levels(id,company_id,code,name,rank,active,version,created_at,updated_at,level_number) VALUES \
             ('l1','company','L1','CEO',60,1,1,0,0,1),\
             ('l2','company','L2','Executive',50,1,1,0,0,2),\
             ('l3','company','L3','Manager',40,1,1,0,0,3),\
             ('l4','company','L4','Senior',30,1,1,0,0,4),\
             ('l6','company','L6','Staff',10,1,1,0,0,6),\
             ('lx','company','LX','Retired',1,0,1,0,0,5);\
             INSERT INTO organization_positions(id,company_id,branch_id,department_id,title,level_id,reports_to_position_id,is_ceo,active,version,created_by,created_at,updated_at,requirements,roster_required) VALUES \
             ('pos-ceo','company','branch','dept-a','Chief Executive','l1',NULL,1,1,1,'system',0,0,'',0),\
             ('pos-staff','company','branch','dept-a','Specialist','l3',NULL,0,1,1,'system',0,0,'',0);\
             INSERT INTO spending_approval_templates(company_id,version,exceptions_json,reason,updated_by,updated_at) VALUES \
             ('company',2,'[]','Template reason','system',0);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-boss','boss-user','company','Boss User','TH','active',1,'system',0,0),\
             ('p-claim','claimant-user','company','Claimant User','TH','active',1,'system',0,0),\
             ('p-pre','preparer-user','company','Preparer A','TH','active',1,'system',0,0),\
             ('p-pre2','preparer2-user','company','Preparer B','TH','active',1,'system',0,0),\
             ('p-rev','reviewer-user','company','Reviewer User','TH','active',1,'system',0,0),\
             ('p-pay','payer-user','company','Payer User','TH','active',1,'system',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,job_title,currency,version,created_by,created_at,updated_at,level_id,position_id) VALUES \
             ('e-boss','p-boss','company','branch','dept-a','employee','salaried','active','2020-01-01',NULL,NULL,'Executive','THB',1,'system',0,0,'l1','pos-ceo'),\
             ('e-claim','p-claim','company','branch','dept-a','employee','salaried','active','2020-01-01',NULL,'p-boss','Claimant','THB',1,'system',0,0,'l4','pos-staff'),\
             ('e-pre','p-pre','company','branch','dept-a','employee','salaried','active','2020-01-01',NULL,'p-boss','Preparer','THB',1,'system',0,0,'l3','pos-staff'),\
             ('e-pre2','p-pre2','company','branch','dept-a','employee','salaried','active','2020-01-01',NULL,'p-boss','Preparer Two','THB',1,'system',0,0,'l3','pos-staff'),\
             ('e-rev','p-rev','company','branch','dept-a','employee','salaried','active','2020-01-01',NULL,'p-boss','Reviewer','THB',1,'system',0,0,'l2','pos-staff'),\
             ('e-pay','p-pay','company','branch','dept-a','employee','salaried','active','2020-01-01',NULL,'p-boss','Payer','THB',1,'system',0,0,'l6','pos-staff');\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-boss','boss-user','holding_owner','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-claim','claimant-user','employee','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-pre','preparer-user','finance_preparer','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-pre2','preparer2-user','finance_preparer','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-rev','reviewer-user','finance_approver','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-pay','payer-user','treasury','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             INSERT INTO authority_seats(company_id,kind,scope_id,person_id,effective_at) VALUES \
             ('company','head','dept-a','p-boss',0),\
             ('company','ceo','company','p-boss',0) ON CONFLICT (company_id,kind,scope_id) DO UPDATE SET person_id=EXCLUDED.person_id,effective_at=EXCLUDED.effective_at;\
             INSERT INTO finance_charts(id,company_id,name,base_currency,status,version,created_by,created_at,updated_at) VALUES \
             ('chart','company','Chart','THB','active',1,'system',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,is_control,status,version,created_at,updated_at) VALUES \
             ('acct','chart','company','5100','Expense','expense','THB',0,'active',1,0,0);\
             INSERT INTO finance_expenses(id,company_id,employee_id,engagement_id,branch_id,department_id,claimant_user_id,claimant_name,expense_date,merchant,currency,amount_minor,tax_minor,category_account_id,receipt_reference,business_purpose,prepared_by,status,workflow_version,workflow_stage,version,created_by,created_at,updated_at,accounting_json,request_kind) VALUES \
             ('exp-draft','company','p-claim','e-claim','branch','dept-a','claimant-user','Claimant User','2026-01-10','Shop','THB',1000,0,'acct','R1','Purpose','preparer-user','draft',2,'draft',1,'claimant-user',0,0,'{\"preparedBy\":\"preparer-user\"}','expense'),\
             ('exp-pending','company','p-claim','e-claim','branch','dept-a','claimant-user','Claimant User','2026-01-10','Shop','THB',1000,0,'acct','R2','Purpose','preparer-user','in_review',2,'accounts_review',1,'claimant-user',0,0,'{\"preparedBy\":\"preparer-user\"}','expense');\
             INSERT INTO approval_instances(id,company_id,branch_id,department_id,record_type,record_id,phase,cycle,requester_user_id,assignee_user_id,state,current_step,blocked_reason,version,created_at,updated_at) VALUES \
             ('inst-pending','company','branch','dept-a','expense','exp-pending','request',1,'claimant-user','preparer-user','pending',1,NULL,1,1,1);\
             INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state,approver_pool_json,required_role,stage,route_snapshot_json) VALUES \
             ('step-0','inst-pending',0,'boss-user','department','approved',NULL,NULL,'department_approval','{\"departmentPolicyVersion\":2}'),\
             ('step-1','inst-pending',1,'preparer-user','named','pending','[\"preparer-user\",\"preparer2-user\"]','finance_preparer','accounts_review','{}')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn expense_flow_facts_draft_route_pending_pool_and_absent_parity() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let facts = PgExpenseFlowFacts;
            let actor = actor();

            // Draft (no saved steps): the fresh route is the modern
            // spending route — department policy step first, then the
            // independent Accounting stages.
            let draft = facts
                .expense_route(
                    &mut transaction,
                    ExpenseFlowRouteRequest {
                        actor: &actor,
                        company: "company",
                        owner_user_id: "claimant-user",
                        excluded: &["preparer-user"],
                        payment: false,
                        now: now(),
                    },
                )
                .await
                .unwrap();
            assert_eq!(draft.blocked_reason, None);
            assert_eq!(
                draft
                    .steps
                    .iter()
                    .map(|s| s.stage.as_deref())
                    .collect::<Vec<_>>(),
                [
                    Some("department_approval"),
                    Some("accounts_review"),
                    Some("accounts_approval"),
                ]
            );
            assert_eq!(draft.steps[0].user_id, "boss-user");
            assert!(draft.steps[0].snapshot_department_policy);
            assert_eq!(
                draft.steps[1].required_role.as_deref(),
                Some("finance_preparer")
            );
            assert!(
                draft.steps[1]
                    .candidate_user_ids
                    .contains(&"preparer2-user".to_owned())
            );
            assert_eq!(draft.steps[2].user_id, "reviewer-user");

            // Payment kind selects the payment spending route; the
            // claimant's profile is complete either way.
            let payment = facts
                .expense_route(
                    &mut transaction,
                    ExpenseFlowRouteRequest {
                        actor: &actor,
                        company: "company",
                        owner_user_id: "claimant-user",
                        excluded: &["preparer-user"],
                        payment: true,
                        now: now(),
                    },
                )
                .await
                .unwrap();
            assert_eq!(payment, draft);

            // Pending (saved instance + pooled step): fresh route is
            // not consulted by the workflow resolver; the pooled
            // step revalidates to the surviving preparer only (the
            // recorded preparer and the approved department approver
            // are both forbidden).
            let pool = facts
                .expense_pool_candidates(&mut transaction, &actor, "exp-pending", 1, now())
                .await
                .unwrap();
            assert_eq!(pool, vec!["preparer2-user".to_owned()]);
            // The non-pooled approved step and unknown ordinals read
            // empty, exactly as the workflow pool gate has it.
            assert!(facts
                .expense_pool_candidates(&mut transaction, &actor, "exp-pending", 0, now())
                .await
                .unwrap()
                .is_empty());
            assert!(facts
                .expense_pool_candidates(&mut transaction, &actor, "exp-pending", 99, now())
                .await
                .unwrap()
                .is_empty());

            // Absent expense: no instance (and no route claim) reads
            // as the empty pool list — the TS `claim == null` arm.
            // The workflow resolver turns the absent *document*
            // into FLOW_NOT_FOUND (batch None) before this port.
            assert!(facts
                .expense_pool_candidates(&mut transaction, &actor, "exp-absent", 1, now())
                .await
                .unwrap()
                .is_empty());
            assert!(facts
                .expense_pool_candidates(&mut transaction, &actor, "exp-draft", 1, now())
                .await
                .unwrap()
                .is_empty());

            // Absent route owner: blocked fact, never a success.
            let absent = facts
                .expense_route(
                    &mut transaction,
                    ExpenseFlowRouteRequest {
                        actor: &actor,
                        company: "company",
                        owner_user_id: "ghost-user",
                        excluded: &[],
                        payment: false,
                        now: now(),
                    },
                )
                .await
                .unwrap();
            assert!(absent.steps.is_empty());
            assert_eq!(
                absent.blocked_reason.as_deref(),
                Some(
                    "An active employee or contractor engagement and account are required in this company."
                )
            );

            // Strict spending pools by role at the document scope.
            assert_eq!(
                facts
                    .expense_spending_users(
                        &mut transaction,
                        &actor,
                        Some("branch"),
                        Some("dept-a"),
                        "finance_approver",
                        now(),
                    )
                    .await
                    .unwrap(),
                vec!["reviewer-user".to_owned()]
            );
            assert_eq!(
                facts
                    .expense_spending_users(
                        &mut transaction,
                        &actor,
                        Some("branch"),
                        Some("dept-a"),
                        "treasury",
                        now(),
                    )
                    .await
                    .unwrap(),
                vec!["payer-user".to_owned()]
            );

            transaction.rollback().await.unwrap();
        })
        .await;
    }

    fn submit_row(status: &str, cancelled_at: Option<i64>) -> crate::domain::expense::ExpenseRow {
        crate::domain::expense::ExpenseRow {
            id: "exp-draft".into(),
            company_id: "company".into(),
            request_kind: "expense".into(),
            payee_party_id: None,
            employee_id: Some("p-claim".into()),
            engagement_id: Some("e-claim".into()),
            branch_id: Some("branch".into()),
            department_id: Some("dept-a".into()),
            claimant_user_id: Some("claimant-user".into()),
            claimant_name: Some("Claimant User".into()),
            legal_name: None,
            expense_date: Some("2026-01-10".into()),
            merchant: Some("Shop".into()),
            currency: Some("THB".into()),
            amount_minor: Some(1000),
            tax_minor: 0,
            category_account_id: Some("acct".into()),
            receipt_reference: Some("R1".into()),
            business_purpose: "Purpose".into(),
            prepared_by: Some("preparer-user".into()),
            approved_by: None,
            status: status.into(),
            workflow_version: 2,
            workflow_stage: "draft".into(),
            accounting_json: serde_json::json!({}),
            invoice_id: None,
            journal_id: None,
            rejection_reason: None,
            reversal_journal_id: None,
            cancelled_at,
            submitted_at: None,
            posted_at: None,
            reimbursed_at: None,
            version: 1,
            created_by: "claimant-user".into(),
            created_at: 0,
            updated_at: 0,
        }
    }

    fn submit_staff(user_id: &str) -> ExpenseSubmitStaffFacts {
        ExpenseSubmitStaffFacts {
            user_id: user_id.into(),
            person_id: "p-claim".into(),
            engagement_id: "e-claim".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept-a".into()),
            start_date: "2020-01-01".into(),
            end_date: None,
            level_active: true,
        }
    }

    #[test]
    fn submit_decision_gates_in_retained_order() {
        let row = submit_row("draft", None);
        // Owner gate first (403 exact), before setup/route.
        match expense_submit_decision(false, &row, &["missing".into()], Some("blocked")) {
            ExpenseSubmitDecision::Denied(error) => {
                assert_eq!(error.kind, FailureKind::Forbidden);
                assert_eq!(error.code, "EXPENSE_OWNER_REQUIRED");
                assert_eq!(
                    error.message,
                    "Only the claimant or preparer can submit an editable claim."
                );
            }
            other => panic!("expected Denied, got {other:?}"),
        }
        // Cancelled rows fail the same owner gate.
        assert!(matches!(
            expense_submit_decision(true, &submit_row("draft", Some(1)), &[], None),
            ExpenseSubmitDecision::Denied(_)
        ));
        // Setup requirements precede the route refusal.
        assert!(matches!(
            expense_submit_decision(true, &row, &["missing".into()], Some("blocked")),
            ExpenseSubmitDecision::SetupRequired(ref problems) if problems == &["missing".to_owned()]
        ));
        // Route reason verbatim; empty reason is JS-falsy (passes).
        assert!(matches!(
            expense_submit_decision(true, &row, &[], Some("Route blocked.")),
            ExpenseSubmitDecision::RouteBlocked(ref reason) if reason == "Route blocked."
        ));
        assert!(matches!(
            expense_submit_decision(true, &row, &[], Some("")),
            ExpenseSubmitDecision::Ready
        ));
        assert!(matches!(
            expense_submit_decision(true, &submit_row("rejected", None), &[], None),
            ExpenseSubmitDecision::Ready
        ));
    }

    /// Test-local workflow open-port double (mirrors the landed
    /// workflow open semantics: supersede pending/blocked, cycle
    /// max+1, same-key replay returns the existing instance).
    #[derive(Default)]
    struct FakeOpenPort {
        calls: std::sync::Mutex<Vec<ExpenseSubmissionOpenRequest>>,
    }

    impl ExpenseApprovalOpenPort for FakeOpenPort {
        fn open_submission<'a>(
            &'a self,
            connection: &'a mut PgConnection,
            request: &'a ExpenseSubmissionOpenRequest,
        ) -> PgWorkFuture<'a, String, BusinessError> {
            Box::pin(async move {
                self.calls.lock().unwrap().push(request.clone());
                let instance_id = format!("approval-{}", request.key);
                let existing: Option<String> =
                    sqlx::query_scalar("SELECT id FROM approval_instances WHERE id=$1")
                        .bind(&instance_id)
                        .fetch_optional(&mut *connection)
                        .await?;
                if existing.is_some() {
                    return Ok(instance_id);
                }
                sqlx::query(
                    "UPDATE approval_instances SET state='superseded',version=version+1,updated_at=$1 WHERE record_type='expense' AND record_id=$2 AND company_id=$3 AND state IN ('pending','blocked')",
                )
                .bind(request.now)
                .bind(&request.record_id)
                .bind(&request.company_id)
                .execute(&mut *connection)
                .await?;
                let cycle: i64 = sqlx::query_scalar(
                    "SELECT COALESCE(MAX(cycle),0)+1 FROM approval_instances WHERE record_type='expense' AND record_id=$1 AND phase=$2",
                )
                .bind(&request.record_id)
                .bind(&request.phase)
                .fetch_one(&mut *connection)
                .await?;
                let state = if request.steps.is_empty() {
                    "approved"
                } else {
                    "pending"
                };
                sqlx::query(
                    "INSERT INTO approval_instances(id,company_id,branch_id,department_id,record_type,record_id,phase,cycle,requester_user_id,assignee_user_id,state,current_step,version,created_at,updated_at) VALUES($1,$2,$3,$4,'expense',$5,$6,$11,$7,$8,$9,0,1,$10,$10)",
                )
                .bind(&instance_id)
                .bind(&request.company_id)
                .bind(&request.branch_id)
                .bind(&request.department_id)
                .bind(&request.record_id)
                .bind(&request.phase)
                .bind(&request.requester_user_id)
                .bind(&request.assignee_user_id)
                .bind(state)
                .bind(request.now)
                .bind(cycle)
                .execute(&mut *connection)
                .await?;
                for (ordinal, step) in request.steps.iter().enumerate() {
                    let pool_json = if step.candidate_user_ids.len() > 1 {
                        Some(serde_json::to_string(&step.candidate_user_ids).unwrap())
                    } else {
                        None
                    };
                    sqlx::query(
                        "INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,approver_pool_json,required_role,stage,route_snapshot_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
                    )
                    .bind(format!("{instance_id}-{ordinal}"))
                    .bind(&instance_id)
                    .bind(ordinal as i64)
                    .bind(&step.user_id)
                    .bind(&step.authority)
                    .bind(pool_json)
                    .bind(&step.required_role)
                    .bind(&step.stage)
                    .bind(&step.snapshot_json)
                    .execute(&mut *connection)
                    .await?;
                }
                Ok(instance_id)
            })
        }
    }

    #[tokio::test]
    async fn submit_expense_claim_happy_denials_and_stale() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let facts = PgExpenseFlowFacts;
            let actor = actor();
            let port = FakeOpenPort::default();
            let staff = submit_staff("claimant-user");

            // Happy submit: opened request-phase instance with the
            // full fresh route, people transition written verbatim.
            let outcome = facts
                .submit_expense_claim(
                    &mut transaction,
                    &port,
                    &actor,
                    "sub-1",
                    &submit_row("draft", None),
                    1,
                    true,
                    &staff,
                    true,
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(outcome.instance_id, "approval-sub-1");
            assert_eq!(outcome.stage, "department_approval");
            assert_eq!(outcome.status, "in_review");
            assert_eq!(outcome.version, 2);
            {
                let calls = port.calls.lock().unwrap();
                assert_eq!(calls.len(), 1);
                assert_eq!(calls[0].phase, "request");
                assert_eq!(calls[0].requester_user_id, "claimant-user");
                assert_eq!(calls[0].steps.len(), 3);
                assert_eq!(calls[0].record_version, 2);
                assert_eq!(calls[0].branch_id.as_deref(), Some("branch"));
            }
            let (status, stage, version, employee, submitted): (String, String, i64, Option<String>, Option<i64>) =
                sqlx::query_as(
                    "SELECT status,workflow_stage,version::bigint,employee_id,submitted_at FROM finance_expenses WHERE id='exp-draft'",
                )
                .fetch_one(&mut *transaction)
                .await
                .unwrap();
            assert_eq!(status, "in_review");
            assert_eq!(stage, "department_approval");
            assert_eq!(version, 2);
            assert_eq!(employee.as_deref(), Some("p-claim"));
            assert_eq!(submitted, Some(NOW));

            // Duplicate submit (stale expected version): changed
            // denial before any new open.
            let calls_before = port.calls.lock().unwrap().len();
            let error = facts
                .submit_expense_claim(
                    &mut transaction,
                    &port,
                    &actor,
                    "sub-1",
                    &submit_row("draft", None),
                    1,
                    true,
                    &staff,
                    true,
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                ExpenseSubmitError::Tx(PgTransactionError::Business(error)) => {
                    assert_eq!(error.kind, FailureKind::Conflict);
                    assert_eq!(error.code, "EXPENSE_CHANGED");
                }
                other => panic!("expected changed denial, got {other:?}"),
            }
            assert_eq!(port.calls.lock().unwrap().len(), calls_before);

            // Wrong owner: 403 owner gate, no open call.
            let error = facts
                .submit_expense_claim(
                    &mut transaction,
                    &port,
                    &actor,
                    "sub-2",
                    &submit_row("draft", None),
                    2,
                    false,
                    &staff,
                    true,
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                ExpenseSubmitError::Tx(PgTransactionError::Business(error)) => {
                    assert_eq!(error.code, "EXPENSE_OWNER_REQUIRED");
                }
                other => panic!("expected owner denial, got {other:?}"),
            }
            assert_eq!(port.calls.lock().unwrap().len(), calls_before);

            // Missing receipt: setup-required arm, no open call.
            let error = facts
                .submit_expense_claim(
                    &mut transaction,
                    &port,
                    &actor,
                    "sub-3",
                    &submit_row("draft", None),
                    2,
                    true,
                    &staff,
                    false,
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                ExpenseSubmitError::SetupRequired(problems) => {
                    assert_eq!(problems, ["Attach the receipt before submitting."]);
                }
                other => panic!("expected setup-required, got {other:?}"),
            }
            assert_eq!(port.calls.lock().unwrap().len(), calls_before);

            // Blocked route (absent owner engagement): route refusal
            // verbatim, no open call.
            let ghost = submit_staff("ghost-user");
            let error = facts
                .submit_expense_claim(
                    &mut transaction,
                    &port,
                    &actor,
                    "sub-4",
                    &submit_row("draft", None),
                    2,
                    true,
                    &ghost,
                    true,
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                ExpenseSubmitError::RouteBlocked(reason) => {
                    assert!(!reason.is_empty(), "blocked reason must ride verbatim");
                }
                other => panic!("expected route-blocked, got {other:?}"),
            }
            assert_eq!(port.calls.lock().unwrap().len(), calls_before);

            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[test]
    fn cancel_decision_gates_in_retained_order() {
        // Reason gate first, even for a wrong owner.
        match expense_cancel_decision(false, &submit_row("posted", Some(1)), " x ") {
            ExpenseCancelDecision::Denied(error) => {
                assert_eq!(error.kind, FailureKind::InvalidInput);
                assert_eq!(error.code, "REASON_REQUIRED");
                assert_eq!(error.message, "Record the reason for this decision.");
            }
            other => panic!("expected Denied, got {other:?}"),
        }
        // Owner/status/cancelled gate next (403 exact).
        for (own, row) in [
            (false, submit_row("draft", None)),
            (true, submit_row("posted", None)),
            (true, submit_row("approved", None)),
            (true, submit_row("draft", Some(1))),
        ] {
            match expense_cancel_decision(own, &row, "long enough") {
                ExpenseCancelDecision::Denied(error) => {
                    assert_eq!(error.kind, FailureKind::Forbidden);
                    assert_eq!(error.code, "EXPENSE_OWNER_REQUIRED");
                    assert_eq!(
                        error.message,
                        "Only the requester can cancel an unposted claim."
                    );
                }
                other => panic!("expected Denied, got {other:?}"),
            }
        }
        for status in ["draft", "rejected", "in_review"] {
            assert!(matches!(
                expense_cancel_decision(true, &submit_row(status, None), "long enough"),
                ExpenseCancelDecision::Ready
            ));
        }
    }

    /// Test-local workflow close double: supersedes open expense
    /// instances and records cancel decisions keyed by command
    /// (replay returns success), mirroring the landed workflow
    /// `close_owner_approvals` semantics. Records the DB status
    /// observed at call time to prove close-before-state order.
    #[derive(Default)]
    struct FakeClosePort {
        calls: std::sync::Mutex<Vec<ExpenseCloseRequest>>,
        status_at_call: std::sync::Mutex<Vec<String>>,
    }

    impl ExpenseApprovalClosePort for FakeClosePort {
        fn close_approvals<'a>(
            &'a self,
            connection: &'a mut PgConnection,
            request: &'a ExpenseCloseRequest,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.calls.lock().unwrap().push(request.clone());
                let status: String =
                    sqlx::query_scalar("SELECT status FROM finance_expenses WHERE id=$1")
                        .bind(&request.record_id)
                        .fetch_one(&mut *connection)
                        .await?;
                self.status_at_call.lock().unwrap().push(status);
                let prior: Option<String> = sqlx::query_scalar(
                    "SELECT action FROM approval_decisions WHERE command_id=$1 ORDER BY insertion_order DESC LIMIT 1",
                )
                .bind(&request.key)
                .fetch_optional(&mut *connection)
                .await?;
                if prior.as_deref() == Some("cancel") {
                    return Ok(());
                }
                sqlx::query(
                    "UPDATE approval_instances SET state='superseded',version=version+1,updated_at=$1 WHERE record_type='expense' AND record_id=$2 AND company_id=$3 AND state IN ('pending','blocked','approved')",
                )
                .bind(request.now)
                .bind(&request.record_id)
                .bind(&request.company_id)
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "INSERT INTO approval_decisions(id,instance_id,action,actor_user_id,reason,reviewed_version,command_id,created_at) SELECT $1||'-'||id,id,'cancel',$2,$3,$4,$1,$5 FROM approval_instances WHERE record_type='expense' AND record_id=$6 AND company_id=$7 ON CONFLICT (id) DO NOTHING",
                )
                .bind(&request.key)
                .bind(&request.user_id)
                .bind(&request.reason)
                .bind(request.expected_version)
                .bind(request.now)
                .bind(&request.record_id)
                .bind(&request.company_id)
                .execute(&mut *connection)
                .await?;
                Ok(())
            })
        }
    }

    #[tokio::test]
    async fn cancel_expense_claim_states_denials_and_order() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let facts = PgExpenseFlowFacts;
            let actor = actor();
            let port = FakeClosePort::default();

            // Cancel from draft: close runs while the row is still
            // draft (close-before-state), then stmt_3 lands.
            let outcome = facts
                .cancel_expense_claim(
                    &mut transaction,
                    &port,
                    &actor,
                    "can-1",
                    &submit_row("draft", None),
                    1,
                    true,
                    "no longer needed",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(outcome.status, "cancelled");
            assert_eq!(outcome.version, 2);
            assert_eq!(port.status_at_call.lock().unwrap()[0], "draft");
            let (status, stage, cancelled_at, reason, version): (
                String,
                String,
                Option<i64>,
                Option<String>,
                i64,
            ) = sqlx::query_as(
                "SELECT status,workflow_stage,cancelled_at,rejection_reason,version::bigint FROM finance_expenses WHERE id='exp-draft'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(status, "rejected");
            assert_eq!(stage, "cancelled");
            assert_eq!(cancelled_at, Some(NOW));
            assert_eq!(reason.as_deref(), Some("no longer needed"));
            assert_eq!(version, 2);

            // Cancel from in_review (seeded pending instance): the
            // close supersedes it before the state write.
            let mut pending_row = submit_row("in_review", None);
            pending_row.id = "exp-pending".into();
            let outcome = facts
                .cancel_expense_claim(
                    &mut transaction,
                    &port,
                    &actor,
                    "can-2",
                    &pending_row,
                    1,
                    true,
                    "duplicate claim",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(outcome.version, 2);
            assert_eq!(port.status_at_call.lock().unwrap()[1], "in_review");
            let instance_state: String = sqlx::query_scalar(
                "SELECT state FROM approval_instances WHERE id='inst-pending'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(instance_state, "superseded");

            // Wrong owner: denied before any close call or write.
            let calls_before = port.calls.lock().unwrap().len();
            let error = facts
                .cancel_expense_claim(
                    &mut transaction,
                    &port,
                    &actor,
                    "can-3",
                    &submit_row("draft", None),
                    2,
                    false,
                    "long enough reason",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "EXPENSE_OWNER_REQUIRED");
                }
                other => panic!("expected owner denial, got {other:?}"),
            }
            assert_eq!(port.calls.lock().unwrap().len(), calls_before);

            // Short reason: REASON_REQUIRED before the owner gate
            // would matter, and before any close call.
            let error = facts
                .cancel_expense_claim(
                    &mut transaction,
                    &port,
                    &actor,
                    "can-4",
                    &submit_row("draft", None),
                    2,
                    false,
                    " x ",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::InvalidInput);
                    assert_eq!(error.code, "REASON_REQUIRED");
                }
                other => panic!("expected reason denial, got {other:?}"),
            }
            assert_eq!(port.calls.lock().unwrap().len(), calls_before);

            // Stale version: changed denial, close never called.
            let error = facts
                .cancel_expense_claim(
                    &mut transaction,
                    &port,
                    &actor,
                    "can-5",
                    &submit_row("draft", None),
                    99,
                    true,
                    "long enough reason",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "EXPENSE_CHANGED");
                }
                other => panic!("expected changed denial, got {other:?}"),
            }
            assert_eq!(port.calls.lock().unwrap().len(), calls_before);

            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[test]
    fn decision_pre_gates_order_reason_glreturn_pending() {
        let mut row = submit_row("in_review", None);
        // Reason gate first.
        let error = expense_decision_pre_gates(&row, " x ", true).unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "REASON_REQUIRED");
        // GL-return arm selection before the pending gate.
        row.status = "approved".into();
        row.workflow_stage = "gl_posting".into();
        assert_eq!(
            expense_decision_pre_gates(&row, "long enough", false).unwrap(),
            ExpenseDecisionPre::GlReturn
        );
        // Approve on gl_posting is not the return arm; pending gate
        // (status approved != in_review) denies.
        let error = expense_decision_pre_gates(&row, "long enough", true).unwrap_err();
        assert_eq!(error.code, "EXPENSE_NOT_PENDING");
        // Ordinary in-review approve decides.
        let row = submit_row("in_review", None);
        assert_eq!(
            expense_decision_pre_gates(&row, "long enough", true).unwrap(),
            ExpenseDecisionPre::Decide
        );
    }

    /// Scripted workflow prepare double (mirrors the landed
    /// workflow semantics: decision row, step update, instance
    /// advance/approve/reject from the scripted outcome).
    struct FakePreparePort {
        outcome: ExpensePrepareOutcome,
        calls: std::sync::Mutex<Vec<ExpensePrepareRequest>>,
    }

    impl ExpenseApprovalPreparePort for FakePreparePort {
        fn prepare_decision<'a>(
            &'a self,
            connection: &'a mut PgConnection,
            request: &'a ExpensePrepareRequest,
        ) -> PgWorkFuture<'a, ExpensePrepareOutcome, BusinessError> {
            Box::pin(async move {
                self.calls.lock().unwrap().push(request.clone());
                let instance: (String, i64) = sqlx::query_as(
                    "SELECT id,current_step FROM approval_instances WHERE record_type='expense' AND record_id=$1 AND company_id=$2 ORDER BY insertion_order DESC LIMIT 1",
                )
                .bind(&request.record_id)
                .bind(&request.company_id)
                .fetch_one(&mut *connection)
                .await?;
                let step_id: String = sqlx::query_scalar(
                    "SELECT id FROM approval_steps WHERE instance_id=$1 AND ordinal=$2",
                )
                .bind(&instance.0)
                .bind(instance.1)
                .fetch_one(&mut *connection)
                .await?;
                let step_state = if request.approve {
                    "approved"
                } else {
                    "rejected"
                };
                sqlx::query("UPDATE approval_steps SET state=$1,approver_user_id=$2 WHERE id=$3")
                    .bind(step_state)
                    .bind(&request.user_id)
                    .bind(&step_id)
                    .execute(&mut *connection)
                    .await?;
                let (instance_state, current_step) = if !request.approve {
                    ("rejected", instance.1)
                } else if self.outcome.final_decision {
                    ("approved", instance.1)
                } else {
                    ("pending", instance.1 + 1)
                };
                sqlx::query(
                    "UPDATE approval_instances SET state=$1,current_step=$2,version=version+1,updated_at=$3 WHERE id=$4",
                )
                .bind(instance_state)
                .bind(current_step)
                .bind(request.now)
                .bind(&instance.0)
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "INSERT INTO approval_decisions(id,instance_id,step_id,action,actor_user_id,approver_user_id,reason,reviewed_version,command_id,created_at) VALUES($1,$2,$3,$4,$5,$5,$6,$7,$8,$9) ON CONFLICT (id) DO NOTHING",
                )
                .bind(format!("decision-{}", request.key))
                .bind(&instance.0)
                .bind(&step_id)
                .bind(if request.approve { "approve" } else { "reject" })
                .bind(&request.user_id)
                .bind(&request.note)
                .bind(request.expected_version)
                .bind(&request.key)
                .bind(request.now)
                .execute(&mut *connection)
                .await?;
                Ok(self.outcome.clone())
            })
        }
    }

    fn decision_row(
        state: &str,
        stage: &str,
        accounting: Value,
    ) -> crate::domain::expense::ExpenseRow {
        let mut row = submit_row(state, None);
        row.id = "exp-pending".into();
        row.workflow_stage = stage.into();
        row.accounting_json = accounting;
        row
    }

    #[tokio::test]
    async fn decision_arms_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let facts = PgExpenseFlowFacts;
            let actor = actor();
            let accounting_done = serde_json::json!({
                "preparedBy": "preparer-user",
                "periodId": "period-1",
                "entryDate": "2026-01-10",
            });

            // Approve accounts_review (non-final): stmt_6 lands
            // in_review/accounts_approval, no rejection reason.
            let approve = FakePreparePort {
                outcome: ExpensePrepareOutcome {
                    final_decision: false,
                    next_stage: Some("accounts_approval".into()),
                    phase: "request".into(),
                },
                calls: Default::default(),
            };
            let applied = facts
                .apply_expense_decision(
                    &mut transaction,
                    &approve,
                    &actor,
                    "dec-1",
                    &decision_row("in_review", "accounts_review", accounting_done.clone()),
                    1,
                    true,
                    "looks right",
                    false,
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(applied.arm, ExpenseDecisionArm::Decision);
            assert_eq!((applied.status.as_str(), applied.stage.as_str()), ("in_review", "accounts_approval"));
            assert_eq!(applied.version, 2);
            let (status, stage, reason): (String, String, Option<String>) = sqlx::query_as(
                "SELECT status,workflow_stage,rejection_reason FROM finance_expenses WHERE id='exp-pending'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!((status.as_str(), stage.as_str()), ("in_review", "accounts_approval"));
            assert_eq!(reason, None);

            // Reject: stmt_6 rejected/draft with the reason.
            sqlx::raw_sql(
                "UPDATE approval_instances SET state='pending',current_step=1,version=1 WHERE id='inst-pending'; \
                 UPDATE approval_steps SET state='pending' WHERE instance_id='inst-pending' AND ordinal=1",
            )
            .execute(&mut *transaction)
            .await
            .unwrap();
            let reject = FakePreparePort {
                outcome: ExpensePrepareOutcome {
                    final_decision: true,
                    next_stage: None,
                    phase: "request".into(),
                },
                calls: Default::default(),
            };
            let mut reject_row = decision_row("in_review", "accounts_review", accounting_done.clone());
            reject_row.version = 2;
            let applied = facts
                .apply_expense_decision(
                    &mut transaction,
                    &reject,
                    &actor,
                    "dec-2",
                    &reject_row,
                    2,
                    false,
                    "missing receipt",
                    false,
                    now(),
                )
                .await
                .unwrap();
            assert_eq!((applied.status.as_str(), applied.stage.as_str()), ("rejected", "draft"));
            let reason: Option<String> = sqlx::query_scalar(
                "SELECT rejection_reason FROM finance_expenses WHERE id='exp-pending'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(reason.as_deref(), Some("missing receipt"));

            // Accounting approval arm: stmt_5 approved/gl_posting.
            sqlx::raw_sql(
                "UPDATE finance_expenses SET status='in_review',workflow_stage='accounts_approval',version=1,rejection_reason=NULL WHERE id='exp-pending'; \
                 UPDATE approval_instances SET state='pending',current_step=1,version=1 WHERE id='inst-pending'; \
                 UPDATE approval_steps SET state='pending' WHERE instance_id='inst-pending'",
            )
            .execute(&mut *transaction)
            .await
            .unwrap();
            let approve_final = FakePreparePort {
                outcome: ExpensePrepareOutcome {
                    final_decision: true,
                    next_stage: None,
                    phase: "request".into(),
                },
                calls: Default::default(),
            };
            let applied = facts
                .apply_expense_decision(
                    &mut transaction,
                    &approve_final,
                    &actor,
                    "dec-3",
                    &decision_row("in_review", "accounts_approval", accounting_done.clone()),
                    1,
                    true,
                    "approved",
                    false,
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(applied.arm, ExpenseDecisionArm::AccountingApproval);
            assert_eq!((applied.status.as_str(), applied.stage.as_str()), ("approved", "gl_posting"));
            let (status, stage, approved_by): (String, String, Option<String>) = sqlx::query_as(
                "SELECT status,workflow_stage,approved_by FROM finance_expenses WHERE id='exp-pending'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!((status.as_str(), stage.as_str()), ("approved", "gl_posting"));
            assert_eq!(approved_by.as_deref(), Some("boss-user"));

            // Independence: the accounting preparer cannot approve
            // their own preparation (after the port prepare, as
            // retained staged semantics).
            let mut preparer_actor = actor.clone();
            preparer_actor.user_id = "preparer-user".into();
            let mut indep_row = decision_row("in_review", "accounts_approval", accounting_done.clone());
            indep_row.version = 2;
            let error = facts
                .apply_expense_decision(
                    &mut transaction,
                    &approve_final,
                    &preparer_actor,
                    "dec-4",
                    &indep_row,
                    2,
                    true,
                    "approved",
                    false,
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Forbidden);
                    assert_eq!(error.code, "INDEPENDENT_MANAGER_REQUIRED");
                }
                other => panic!("expected independence denial, got {other:?}"),
            }

            // Accounting required: incomplete accounting blocks.
            let mut accounting_row = decision_row(
                "in_review",
                "accounts_review",
                serde_json::json!({"preparedBy": "preparer-user"}),
            );
            accounting_row.version = 2;
            let error = facts
                .apply_expense_decision(
                    &mut transaction,
                    &approve_final,
                    &actor,
                    "dec-5",
                    &accounting_row,
                    2,
                    true,
                    "approved",
                    false,
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::InvalidInput);
                    assert_eq!(error.code, "ACCOUNTING_REQUIRED");
                }
                other => panic!("expected accounting denial, got {other:?}"),
            }

            // GL return: no port call, stmt_4 lands.
            sqlx::raw_sql(
                "UPDATE finance_expenses SET status='approved',workflow_stage='gl_posting',version=7,journal_id=NULL WHERE id='exp-pending'",
            )
            .execute(&mut *transaction)
            .await
            .unwrap();
            let mut gl_row = decision_row("approved", "gl_posting", accounting_done.clone());
            gl_row.version = 7;
            let calls_before = approve_final.calls.lock().unwrap().len();
            let applied = facts
                .apply_expense_decision(
                    &mut transaction,
                    &approve_final,
                    &actor,
                    "dec-6",
                    &gl_row,
                    7,
                    false,
                    "returning for correction",
                    false,
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(applied.arm, ExpenseDecisionArm::GlReturn);
            assert_eq!((applied.status.as_str(), applied.stage.as_str()), ("rejected", "draft"));
            assert_eq!(approve_final.calls.lock().unwrap().len(), calls_before);
            let (status, reason): (String, Option<String>) = sqlx::query_as(
                "SELECT status,rejection_reason FROM finance_expenses WHERE id='exp-pending'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(status, "rejected");
            assert_eq!(reason.as_deref(), Some("returning for correction"));

            // Stale expected version: changed denial.
            let error = facts
                .apply_expense_decision(
                    &mut transaction,
                    &approve_final,
                    &actor,
                    "dec-7",
                    &decision_row("in_review", "accounts_review", accounting_done),
                    99,
                    true,
                    "approved",
                    false,
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "EXPENSE_CHANGED");
                }
                other => panic!("expected changed denial, got {other:?}"),
            }

            transaction.rollback().await.unwrap();
        })
        .await;
    }

    fn evidence_actor() -> ExpenseDecisionEvidenceActor {
        ExpenseDecisionEvidenceActor {
            user_id: "boss-user".into(),
            company_id: "company".into(),
            assignment_id: "a-boss".into(),
            role: "finance_approver".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            authority_entries: vec![
                ("sessionId".into(), Value::String("s1".into())),
                ("revision".into(), json!(2)),
                ("assignmentVersion".into(), json!(7)),
            ],
        }
    }

    #[test]
    fn plain_and_override_evidence_are_byte_exact() {
        let actor = evidence_actor();
        assert_eq!(
            plain_decision_evidence_json(&actor),
            "{\"activeAuthority\":{\"role\":\"finance_approver\",\"assignmentId\":\"a-boss\",\"sessionId\":\"s1\",\"revision\":2,\"assignmentVersion\":7,\"companyId\":\"company\",\"branchId\":\"branch\",\"departmentId\":null}}"
        );
        assert_eq!(
            override_decision_evidence_json(&actor, true, "preparer-user"),
            "{\"override\":true,\"outcome\":\"approve\",\"originalApproverUserId\":\"preparer-user\",\"actualApproverUserId\":\"boss-user\",\"activeAuthority\":{\"role\":\"finance_approver\",\"assignmentId\":\"a-boss\",\"sessionId\":\"s1\",\"revision\":2,\"assignmentVersion\":7}}"
        );
        assert_eq!(
            override_decision_evidence_json(&actor, false, "preparer-user"),
            "{\"override\":true,\"outcome\":\"reject\",\"originalApproverUserId\":\"preparer-user\",\"actualApproverUserId\":\"boss-user\",\"activeAuthority\":{\"role\":\"finance_approver\",\"assignmentId\":\"a-boss\",\"sessionId\":\"s1\",\"revision\":2,\"assignmentVersion\":7}}"
        );

        // JS spread semantics: an authority entry naming companyId
        // keeps its position, the explicit value overwrites in place.
        let mut colliding = evidence_actor();
        colliding.authority_entries = vec![
            ("companyId".into(), Value::String("authority-co".into())),
            ("revision".into(), json!(2)),
        ];
        assert_eq!(
            plain_decision_evidence_json(&colliding),
            "{\"activeAuthority\":{\"role\":\"finance_approver\",\"assignmentId\":\"a-boss\",\"companyId\":\"company\",\"revision\":2,\"branchId\":\"branch\",\"departmentId\":null}}"
        );
    }

    #[test]
    fn pooled_evidence_is_byte_exact_and_empty_edge_safe() {
        let actor = evidence_actor();
        let assignments = vec![json!({"id":"a-1"})];
        let receipts = vec![json!({"id":"r-1"})];
        let eligible = vec!["boss-user".to_owned()];
        assert_eq!(
            expense_pool_evidence_json(&ExpensePoolEvidenceInput {
                actor: &actor,
                company_id: "company",
                branch_id: Some("branch"),
                department_id: None,
                stage: Some("accounts_review"),
                authority: "named",
                required_role: Some("finance_approver"),
                route_snapshot_json: Some("{\"departmentPolicyVersion\":2}"),
                eligible_person_ids: &eligible,
                assignments: &assignments,
                person_json: Some("{\"person_id\":\"p-boss\"}"),
                receipts: &receipts,
            }),
            "{\"actorId\":\"boss-user\",\"companyId\":\"company\",\"branchId\":\"branch\",\"departmentId\":null,\"stage\":\"accounts_review\",\"authority\":\"named\",\"requiredRole\":\"finance_approver\",\"route\":{\"departmentPolicyVersion\":2},\"eligiblePersonIds\":[\"boss-user\"],\"activeAuthority\":{\"role\":\"finance_approver\",\"assignmentId\":\"a-boss\",\"sessionId\":\"s1\",\"revision\":2,\"assignmentVersion\":7},\"assignments\":[{\"id\":\"a-1\"}],\"person\":{\"person_id\":\"p-boss\"},\"receipts\":[{\"id\":\"r-1\"}]}"
        );

        // Empty edge: no snapshot text, no person, empty pools.
        assert_eq!(
            expense_pool_evidence_json(&ExpensePoolEvidenceInput {
                actor: &actor,
                company_id: "company",
                branch_id: None,
                department_id: None,
                stage: None,
                authority: "department",
                required_role: None,
                route_snapshot_json: None,
                eligible_person_ids: &[],
                assignments: &[],
                person_json: None,
                receipts: &[],
            }),
            "{\"actorId\":\"boss-user\",\"companyId\":\"company\",\"branchId\":null,\"departmentId\":null,\"stage\":null,\"authority\":\"department\",\"requiredRole\":null,\"route\":{},\"eligiblePersonIds\":[],\"activeAuthority\":{\"role\":\"finance_approver\",\"assignmentId\":\"a-boss\",\"sessionId\":\"s1\",\"revision\":2,\"assignmentVersion\":7},\"assignments\":[],\"person\":null,\"receipts\":[]}"
        );
    }

    #[tokio::test]
    async fn decision_person_reads_ordered_row_and_absent_none() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();

            let person = expense_decision_person(&mut transaction, "company", "boss-user", now())
                .await
                .unwrap()
                .expect("boss person");
            let parsed: Value = serde_json::from_str(&person).unwrap();
            assert!(person.starts_with("{\"person_id\":\"p-boss\",\"user_id\":\"boss-user\""));
            assert_eq!(parsed["legal_name"], "Boss User");
            assert_eq!(parsed["engagement_id"], "e-boss");
            assert_eq!(parsed["engagement_version"], 1);
            assert_eq!(parsed["company_id"], "company");
            assert_eq!(parsed["branch_id"], "branch");
            assert_eq!(parsed["department_id"], "dept-a");
            assert_eq!(parsed["worker_type"], "employee");
            assert_eq!(parsed["start_date"], "2020-01-01");
            assert_eq!(parsed["end_date"], Value::Null);
            assert_eq!(parsed["level_name"], "CEO");
            assert_eq!(parsed["level_rank"], 60);
            assert_eq!(parsed["level_number"], 1);
            assert_eq!(parsed["position_id"], "pos-ceo");
            assert_eq!(parsed["is_ceo"], 1);

            // Absent user and foreign company read None (the
            // retained BusinessRuleError catch embeds null).
            assert!(
                expense_decision_person(&mut transaction, "company", "ghost-user", now())
                    .await
                    .unwrap()
                    .is_none()
            );
            assert!(
                expense_decision_person(&mut transaction, "other-co", "boss-user", now())
                    .await
                    .unwrap()
                    .is_none()
            );

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
