//! Owner-local overtime flow facts for Workflow/Work reads:
//! the inherent PG facts port following the expense/leave
//! `*_flow_facts` pattern, for the kind composition binds
//! owner-side.
//!
//! Census — overtime has **no** workflow flow-resolution shape:
//!
//! * it is not one of the eleven `FlowKind`s, has no
//!   `definitions("overtime")` branch and no
//!   `OvertimeFlowFactsPort` / resolver in
//!   `modules/workflow/server/src/application/flow_resolution.rs`;
//! * `enrichFlowWork` short-circuits it: `"overtime"` is in the
//!   38-kind exemption list (owners keep their own
//!   review/handoff state), exactly as the Rust
//!   `domain::flow_work::EXEMPT_KINDS` carries it.
//!
//! The facts overtime actually consumes are the retained TS
//! overtime application (`application/overtime.ts`):
//!
//! * `overtimeSetup` → `peopleRequestRoute(company, user)` —
//!   the **Organization** route (`peopleRoute` in
//!   `department-authority.ts`: `departmentRoute` steps, then the
//!   appointed/legacy HR tail). Preview labels steps
//!   `hr_admin → Independent HR approval`, else `Reporting
//!   manager`; the submit path filters the route to
//!   `stage == "department_approval"` steps for advance
//!   authorization (`phase 'start'`) and opens the full route
//!   otherwise (phase `'request'`). Route steps therefore carry
//!   `stage` (`department_approval` / `hr_approval`) — unlike the
//!   leave `LeaveRouteStep{authority, user_id}` mirror.
//! * `approvalView('overtime', …)` saved-step facts: pool
//!   revalidation (`expensePoolCandidates`) is **expense-only**
//!   in the retained view (`record_type === "expense"` gates both
//!   `stepBlock` and `poolCandidates`); for overtime the eligible
//!   seed is `[current.approver_user_id]` expanded through
//!   person identities. The landed narrow
//!   [`PgOvertimeApproval`](super::overtime_work::PgOvertimeApproval)
//!   proves the same named-step/pool-membership facts owner-side.
//!
//! People Payroll has no workflow dependency (see `Cargo.toml`).
//! Following the expense/leave precedent, this module carries:
//!
//! * `OvertimeFlowFactsActor` — the *same* local actor mirror as
//!   the expense/leave ports (`ExpenseFlowFactsActor`,
//!   field-for-field workflow `FlowResolutionActor`).
//! * [`OvertimeFlowRouteFact`] / [`OvertimeFlowRouteStepFact`] —
//!   field-for-field mirrors of the retained TS `ApprovalRoute`
//!   subset overtime consumes (`steps` + `blockedReason`; the
//!   route `scope` is used internally for the HR-tail binds and
//!   dropped from the fact, exactly as the workflow expense fact
//!   drops scope). Composition maps them 1:1 when binding.
//!
//! Reads executed verbatim from landed owner fns/plans:
//!
//! * department steps: [`PgExpenseDepartmentPort::department_route`]
//!   (landed Organization `departmentRoute` port; a blocked route
//!   returns unchanged, a missing/ambiguous requester propagates
//!   `STAFF_LINK_REQUIRED` exactly as the retained throw).
//! * HR tail (`peopleRoute`): appointed `hr` seat via the
//!   registry plan `dept_auth_read_seat` (`SQL_HR_SEAT`, shared
//!   verbatim from `expense_approval`; no effective-at gate, as
//!   retained) resolved through landed `staff_people`, else the
//!   legacy eligible `hr_admin` users on the route scope via
//!   `pc_eligible_role_users` (`SQL_ELIGIBLE_ROLE_USERS`, shared
//!   verbatim ibid.). No independent reviewer reads the retained
//!   blocked route (`Appoint an independent HR reviewer…`,
//!   steps emptied).
//! * saved-step identity expansion: landed
//!   [`PgExpenseIdentityPort::identity_ids`] (`personIdentityIds`).
//!
//! Documented divergence (lead decision, flagged like leave):
//! TS overtime uses the **Organization** `peopleRoute` above —
//! *not* the Operations `requestRoute` leave branch the Rust
//! workflow leave resolver ported (no `stage`, named/holding-owner
//! first step). This port follows the TS overtime consumer
//! verbatim (stage-carrying department steps + HR tail, blocked
//! shape instead of thrown 409 route failures); do not swap in
//! the leave algorithm, which would lose the
//! `department_approval` authorization filter input.
//!
//! Composition contract (lead): there is no workflow trait to
//! bind yet. Bind [`PgOvertimeFlowFacts`] wherever the overtime
//! route/pool facts are consumed (overtime setup/preview/submit
//! route, `approvalView('overtime')` eligible-seed expansion),
//! mapping the mirror facts 1:1; if a workflow `OvertimeFlowPort`
//! is added later, shape it on these inherent signatures exactly
//! as expense/leave. `overtime_pool_candidates` expands identities
//! only — it is not expense-style revalidation and must not be
//! wired as one.
use crate::adapters::expense_approval::{SQL_ELIGIBLE_ROLE_USERS, SQL_HR_SEAT};
use crate::adapters::expense_flow_facts::ExpenseFlowFactsActor;
use crate::adapters::expense_ports::{PgExpenseDepartmentPort, PgExpenseIdentityPort};
use crate::adapters::expense_route::{ExpenseDepartmentPort, ExpenseIdentityPort, RouteStepFact};
use crate::adapters::native_read_sql::{
    RD_OVERTIME_ELIGIBILITY, RD_OVERTIME_OVERLAP, RD_OVERTIME_PREVIEW_TIME, RD_OVERTIME_REVIEWER,
    RD_OVERTIME_ROSTER_SHIFT_EFFECT, RD_OVERTIME_TIME_CONFLICT, read_statement,
};
use crate::adapters::staff_facts::staff_people;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::FailureKind;
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::HashSet;

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// The actor facts all people-payroll flow-facts ports bind:
/// field-for-field mirror of the workflow `FlowResolutionActor`
/// (defined once with the expense port; see its docs).
pub type OvertimeFlowFactsActor = ExpenseFlowFactsActor;

/// One route step: field-for-field mirror of the retained TS
/// `RouteStep` subset the landed people route fact carries
/// (identical fields to the people-local `RouteStepFact`).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct OvertimeFlowRouteStepFact {
    pub user_id: String,
    pub authority: String,
    pub candidate_user_ids: Vec<String>,
    pub required_role: Option<String>,
    pub stage: Option<String>,
    pub snapshot: Option<Value>,
}

/// The fresh overtime route: `steps` + `blocked_reason` (the TS
/// `ApprovalRoute` subset overtime consumes; `scope` dropped —
/// see module docs).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct OvertimeFlowRouteFact {
    pub steps: Vec<OvertimeFlowRouteStepFact>,
    pub blocked_reason: Option<String>,
}

/// Map one landed department-route step onto the mirror fact
/// (field copy, verbatim).
fn flow_step_from_people(step: RouteStepFact) -> OvertimeFlowRouteStepFact {
    OvertimeFlowRouteStepFact {
        user_id: step.user_id,
        authority: step.authority,
        candidate_user_ids: step.candidate_user_ids,
        required_role: step.required_role,
        stage: step.stage,
        snapshot: step.snapshot,
    }
}

/// Retained blocked reason when no independent HR reviewer exists
/// (Organization `peopleRoute` tail).
const MSG_HR_REVIEWER_REQUIRED: &str = "Appoint an independent HR reviewer for this request.";

/// Eligible scoped workflow-role users (`pc_eligible_role_users`
/// via the shared verbatim statement; binds company, role, now,
/// now, role, branch, department) — the retained legacy
/// `eligibleRoleUsers(scope, 'hr_admin')` read.
async fn eligible_role_users(
    connection: &mut PgConnection,
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    role: &str,
    now: i64,
) -> TxResult<Vec<String>> {
    let rows = sqlx::query(SQL_ELIGIBLE_ROLE_USERS)
        .bind(company_id)
        .bind(role)
        .bind(now)
        .bind(now)
        .bind(role)
        .bind(branch_id)
        .bind(department_id)
        .fetch_all(&mut *connection)
        .await?;
    let mut ids = Vec::with_capacity(rows.len());
    for row in rows {
        ids.push(row.try_get::<String, _>("user_id")?);
    }
    Ok(ids)
}

/// Latest `overtime` approval instance (workflow
/// `readDefinitionsInstance` provenance, subset column).
/// Binds: company, record_id.
const SQL_LATEST_OVERTIME_INSTANCE: &str = "SELECT id FROM approval_instances WHERE company_id=$1 AND record_type='overtime' AND record_id=$2 ORDER BY insertion_order DESC LIMIT 1";

/// Saved steps of one instance, ordinal order (workflow
/// `readDefinitionsApprovalSteps` provenance, subset columns).
/// Binds: instance_id.
const SQL_OVERTIME_INSTANCE_STEPS: &str =
    "SELECT ordinal,approver_user_id FROM approval_steps WHERE instance_id=$1 ORDER BY ordinal";

/// Saved approver at `ordinal` (pending pool seed): the retained
/// non-expense eligible seed is the singleton saved approver
/// before identity expansion. Pure selection over
/// `(ordinal, approver)` rows.
fn saved_approver(steps: &[(i64, String)], ordinal: i64) -> Option<String> {
    steps
        .iter()
        .find(|(step_ordinal, _)| *step_ordinal == ordinal)
        .map(|(_, approver)| approver.clone())
}

/// Workflow-bound overtime facts (adapter shape): the inherent
/// reads above. Stateless; every read runs on the caller's
/// connection.
pub struct PgOvertimeFlowFacts;

impl PgOvertimeFlowFacts {
    /// Fresh people route for one owner (draft/setup arm of the
    /// retained overtime application): landed department route,
    /// then the Organization HR tail — appointed `hr` seat first,
    /// else legacy eligible `hr_admin` on the route scope. A
    /// blocked department route or a missing independent reviewer
    /// returns the retained blocked fact with empty steps; a
    /// missing/ambiguous requester propagates the department
    /// port's `STAFF_LINK_REQUIRED` business error unchanged.
    pub async fn overtime_route_steps(
        &self,
        connection: &mut PgConnection,
        _actor: &OvertimeFlowFactsActor,
        company: &str,
        owner_user_id: &str,
        excluded: &[&str],
        now: TimestampMillis,
    ) -> TxResult<OvertimeFlowRouteFact> {
        let excluded: Vec<String> = excluded.iter().map(|id| (*id).to_owned()).collect();
        let mut department = PgExpenseDepartmentPort;
        let route = department
            .department_route(connection, company, owner_user_id, &excluded)
            .await?;
        if let Some(reason) = route.blocked_reason.clone() {
            return Ok(OvertimeFlowRouteFact {
                steps: Vec::new(),
                blocked_reason: Some(reason),
            });
        }
        let mut forbidden: HashSet<String> = route
            .steps
            .iter()
            .map(|step| step.user_id.clone())
            .collect();
        forbidden.insert(owner_user_id.to_owned());
        forbidden.extend(excluded.iter().cloned());
        let seat = sqlx::query(SQL_HR_SEAT)
            .bind(company)
            .bind("hr")
            .bind(company)
            .fetch_optional(&mut *connection)
            .await?;
        let appointed_person: Option<String> = match seat {
            Some(row) => row.try_get::<Option<String>, _>("person_id")?,
            None => None,
        };
        let people = staff_people(connection, company).await?;
        let appointed = appointed_person
            .as_deref()
            .and_then(|person_id| people.iter().find(|person| person.person_id == person_id));
        let legacy = eligible_role_users(
            connection,
            company,
            route.scope.branch_id.as_deref(),
            route.scope.department_id.as_deref(),
            "hr_admin",
            now.get(),
        )
        .await?;
        let (reviewer, appointed_person_id) = match appointed {
            Some(hr) if hr.user_id.is_empty() || forbidden.contains(&hr.user_id) => {
                match legacy
                    .into_iter()
                    .find(|candidate| !forbidden.contains(candidate))
                {
                    Some(reviewer) => (reviewer, None),
                    None => {
                        return Ok(OvertimeFlowRouteFact {
                            steps: Vec::new(),
                            blocked_reason: Some(MSG_HR_REVIEWER_REQUIRED.to_owned()),
                        });
                    }
                }
            }
            Some(hr) => (hr.user_id.clone(), Some(hr.person_id.clone())),
            None => match legacy
                .into_iter()
                .find(|candidate| !forbidden.contains(candidate))
            {
                Some(reviewer) => (reviewer, None),
                None => {
                    return Ok(OvertimeFlowRouteFact {
                        steps: Vec::new(),
                        blocked_reason: Some(MSG_HR_REVIEWER_REQUIRED.to_owned()),
                    });
                }
            },
        };
        let mut steps: Vec<OvertimeFlowRouteStepFact> =
            route.steps.into_iter().map(flow_step_from_people).collect();
        steps.push(OvertimeFlowRouteStepFact {
            user_id: reviewer.clone(),
            authority: "hr_admin".to_owned(),
            candidate_user_ids: vec![reviewer],
            required_role: None,
            stage: Some("hr_approval".to_owned()),
            snapshot: Some(json!({
                "appointmentKind": "hr",
                "appointedPersonId": appointed_person_id,
            })),
        });
        Ok(OvertimeFlowRouteFact {
            steps,
            blocked_reason: None,
        })
    }

    /// Pending saved-step pool for one ordinal of one overtime
    /// record: the saved approver of the latest `overtime`
    /// instance under the actor's company, expanded through
    /// person identities — the retained non-expense
    /// `eligibleApproverIds` seed (see module docs). No instance
    /// or ordinal reads as the empty list (absent-overtime
    /// parity); there is no expense-style revalidation.
    pub async fn overtime_pool_candidates(
        &self,
        connection: &mut PgConnection,
        actor: &OvertimeFlowFactsActor,
        record_id: &str,
        ordinal: i64,
        _now: TimestampMillis,
    ) -> TxResult<Vec<String>> {
        let instance_id: Option<String> = sqlx::query_scalar(SQL_LATEST_OVERTIME_INSTANCE)
            .bind(&actor.company_id)
            .bind(record_id)
            .fetch_optional(&mut *connection)
            .await?;
        let Some(instance_id) = instance_id else {
            return Ok(Vec::new());
        };
        let rows = sqlx::query(SQL_OVERTIME_INSTANCE_STEPS)
            .bind(&instance_id)
            .fetch_all(&mut *connection)
            .await?;
        let mut steps = Vec::with_capacity(rows.len());
        for row in rows {
            steps.push((
                row.try_get::<i64, _>("ordinal")?,
                row.try_get::<String, _>("approver_user_id")?,
            ));
        }
        let Some(approver) = saved_approver(&steps, ordinal) else {
            return Ok(Vec::new());
        };
        let mut identities = PgExpenseIdentityPort;
        identities
            .identity_ids(connection, &actor.company_id, &[approver])
            .await
    }
}

/// Overtime row facts the retained submit path gates on
/// (`OvertimeRow` subset: mode/state/creator/engagement).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimeSubmitRowFacts {
    pub mode: String,
    pub state: String,
    pub created_by: String,
    pub engagement_id: String,
}

/// The retained submit authorization verdict: whether this submit
/// opens the advance-authorization approval (`phase 'start'`,
/// filtered to `department_approval` steps, next state
/// `pending_authorization`) or the full route (`phase 'request'`,
/// next state `pending_verification`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimeSubmitVerdict {
    pub authorization: bool,
    pub phase: &'static str,
    pub next_state: &'static str,
    pub steps: Vec<OvertimeFlowRouteStepFact>,
}

/// Outcome of [`overtime_submit_decision`]: the ready verdict, a
/// static-gate denial (exact retained code/message), or the preview
/// blocker list. The blocked arm carries the strings because the
/// retained throw joins them (`409 OVERTIME_BLOCKED`,
/// `blockers.join(" ")`) and `BusinessError` messages are
/// `'static` — composition throws the joined message at its error
/// construction site, in retained order after the static gates.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OvertimeSubmitDecision {
    Ready(OvertimeSubmitVerdict),
    Denied(BusinessError),
    Blocked(Vec<String>),
}

/// Retained overtime submit authorization (`application/overtime.ts`
/// `applyCommand`, submit arm), in exact TS order over already-read
/// facts:
///
/// 1. permitted: submit is available only to the request creator
///    (`created_by === actor.userId`) in `draft`/`rejected`
///    (`getOvertime` permittedActions), else `403 OVERTIME_ACTION`;
/// 2. mode: the submitted details' mode must equal the row mode,
///    else `409 OVERTIME_MODE`;
/// 3. engagement: the actor's current staff engagement must still
///    be the row's, else `409 ENGAGEMENT_CHANGED`;
/// 4. blockers: the preview blockers (which already include the
///    route's `blockedReason` from setup, in setup order) deny a
///    non-save submit (`Blocked`, thrown joined as
///    `409 OVERTIME_BLOCKED` at composition);
/// 5. authorization: `mode === "advance" && !actual` where
///    `actual` is the retained derivation (`state` in
///    `authorized`/`returned` — unreachable post-gate on submit,
///    kept verbatim); the route steps filter to
///    `stage == "department_approval"` only under authorization.
///
/// Version, attachment and preview-time reads stay with the
/// composition-owned submit binding; this decision owns steps
/// 1–5 exactly.
pub fn overtime_submit_decision(
    actor_user_id: &str,
    input_mode: &str,
    row: &OvertimeSubmitRowFacts,
    staff_engagement_id: &str,
    route: &OvertimeFlowRouteFact,
    blockers: &[String],
) -> OvertimeSubmitDecision {
    use erpx_platform_shared_server::public::FailureKind;
    if row.created_by != actor_user_id || !["draft", "rejected"].contains(&row.state.as_str()) {
        return OvertimeSubmitDecision::Denied(BusinessError::new(
            FailureKind::Forbidden,
            "OVERTIME_ACTION",
            "This action is not available to you at the current stage.",
        ));
    }
    if input_mode != row.mode {
        return OvertimeSubmitDecision::Denied(BusinessError::new(
            FailureKind::Conflict,
            "OVERTIME_MODE",
            "Start a new request to change between advance and retrospective.",
        ));
    }
    if staff_engagement_id != row.engagement_id {
        return OvertimeSubmitDecision::Denied(BusinessError::new(
            FailureKind::Conflict,
            "ENGAGEMENT_CHANGED",
            "This request belongs to a previous engagement. Start a new request.",
        ));
    }
    if !blockers.is_empty() {
        return OvertimeSubmitDecision::Blocked(blockers.to_vec());
    }
    let actual = ["authorized", "returned"].contains(&row.state.as_str());
    let authorization = row.mode == "advance" && !actual;
    let steps = if authorization {
        route
            .steps
            .iter()
            .filter(|step| step.stage.as_deref() == Some("department_approval"))
            .cloned()
            .collect()
    } else {
        route.steps.clone()
    };
    OvertimeSubmitDecision::Ready(OvertimeSubmitVerdict {
        authorization,
        phase: if authorization { "start" } else { "request" },
        next_state: if authorization {
            "pending_authorization"
        } else {
            "pending_verification"
        },
        steps,
    })
}

impl PgOvertimeFlowFacts {
    /// Inherent submit-authorization decision over already-read
    /// route facts (see [`overtime_submit_decision`]); performs no
    /// reads of its own.
    pub fn submit_decision(
        &self,
        actor: &OvertimeFlowFactsActor,
        input_mode: &str,
        row: &OvertimeSubmitRowFacts,
        staff_engagement_id: &str,
        route: &OvertimeFlowRouteFact,
        blockers: &[String],
    ) -> OvertimeSubmitDecision {
        overtime_submit_decision(
            &actor.user_id,
            input_mode,
            row,
            staff_engagement_id,
            route,
            blockers,
        )
    }
}

/// Staff facts the retained preview reads (`activeStaff` subset:
/// engagement identity/type and engagement date bounds). Supplied
/// by composition from its selected-work staff read, exactly as
/// `submit_decision` takes the staff engagement id.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimePreviewStaffFacts {
    pub engagement_id: String,
    pub worker_type: String,
    pub start_date: String,
    pub end_date: Option<String>,
}

/// The submitted overtime details the preview validates (the
/// `OvertimeDetails` subset the retained preview consumes).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimePreviewInput {
    pub mode: String,
    pub start_local: String,
    pub end_local: String,
    pub timezone: String,
    pub break_minutes: i64,
    pub reason: String,
    pub late_explanation: String,
    pub roster_shift_id: Option<String>,
}

/// One preview reviewer label (retained `reviewers` projection).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimeReviewerFact {
    pub stage_label: String,
    pub user_id: String,
    pub name: String,
}

/// The retained preview outcome subset the submit binding consumes:
/// ordered blockers (`can_submit` iff empty), the fetched route,
/// converted interval/minutes, and reviewer labels. The retained
/// preview snapshot assembly (`{...input, startsAt, …}`) stays
/// composition's; this outcome carries every computed field it
/// needs verbatim.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimePreviewOutcome {
    pub blockers: Vec<String>,
    pub can_submit: bool,
    pub route: OvertimeFlowRouteFact,
    pub starts_at: i64,
    pub ends_at: i64,
    pub minutes: i64,
    pub reviewers: Vec<OvertimeReviewerFact>,
}

const MSG_ELIGIBILITY: &str =
    "Ask HR to configure explicit overtime eligibility for your engagement in People settings.";
const MSG_INTERVAL_DATES: &str = "The interval must fall within your engagement dates.";
const MSG_FUTURE_ACTUAL: &str = "Actual hours cannot be in the future.";
const MSG_LATE_EXPLANATION: &str = "Explain why these hours are being submitted retrospectively.";
const MSG_ALREADY_STARTED: &str = "Use a retrospective claim for work that has already started.";
const MSG_OVERLAP: &str = "Another overtime request overlaps this interval.";
const MSG_ROSTER_SHIFT: &str =
    "The roster reference must be one of your published assigned shifts.";
const MSG_TIME_INVALID: &str = "This local time does not exist in the selected timezone.";
const MSG_MINUTES_INVALID: &str =
    "Enter an interval of up to 24 hours and a break shorter than the interval.";

/// Setup blockers in retained order (`overtimeSetup`): the
/// eligibility denial first (`eligible === false`, or a contractor
/// without an explicit eligible row), then the route's blocked
/// reason (JS truthiness: empty reads as none).
pub fn overtime_setup_blockers(
    eligible: Option<bool>,
    worker_type: &str,
    route_blocked_reason: Option<&str>,
) -> Vec<String> {
    let mut blockers = Vec::new();
    if eligible == Some(false) || (worker_type == "contractor" && eligible != Some(true)) {
        blockers.push(MSG_ELIGIBILITY.to_owned());
    }
    if let Some(reason) = route_blocked_reason && !reason.is_empty() {
        blockers.push(reason.to_owned());
    }
    blockers
}

/// Retained `overtimeMinutes` (pure): whole-minute elapsed in
/// `(0, 1440]`, break strictly shorter than the interval; throws
/// `422 OVERTIME_TIME` with the retained message otherwise.
pub fn overtime_minutes(
    starts_at: i64,
    ends_at: i64,
    break_minutes: i64,
) -> Result<i64, BusinessError> {
    let elapsed_ms = ends_at - starts_at;
    let elapsed = elapsed_ms / 60_000;
    if elapsed_ms % 60_000 != 0 || elapsed <= 0 || elapsed > 1440 || break_minutes >= elapsed {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "OVERTIME_TIME",
            MSG_MINUTES_INVALID,
        ));
    }
    Ok(elapsed - break_minutes)
}

fn preview_plan_sql(kind: &str) -> String {
    let statement =
        read_statement(kind).expect("overtime preview read statement must be registered");
    assert_eq!(
        statement.sql.matches('?').count(),
        statement.bind_count,
        "{kind} plan bind count drift"
    );
    let mut out = String::with_capacity(statement.sql.len() + 8);
    let mut index = 0_usize;
    for ch in statement.sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

impl PgOvertimeFlowFacts {
    /// Retained `previewOvertime` computation over already-read
    /// staff facts, executing the registered plans verbatim on the
    /// caller's connection, in exact TS order:
    ///
    /// 1. setup reads: eligibility (`RD_OVERTIME_ELIGIBILITY`) and
    ///    the people route (`overtime_route_steps`, whose
    ///    `STAFF_LINK_REQUIRED` propagates); setup blockers are
    ///    eligibility first, then the route blocked reason;
    /// 2. time conversion (`RD_OVERTIME_PREVIEW_TIME`, retained
    ///    10-bind order): a missing row or local round-trip
    ///    mismatch throws `422 OVERTIME_TIME`; [`overtime_minutes`]
    ///    likewise;
    /// 3. engagement-date, future/late (or already-started),
    ///    overlap (`RD_OVERTIME_OVERLAP`) and roster-shift
    ///    (`RD_OVERTIME_ROSTER_SHIFT_EFFECT`) blockers in retained
    ///    order;
    /// 4. reviewer labels via `RD_OVERTIME_REVIEWER`
    ///    (`hr_admin` → "Independent HR approval", else
    ///    "Reporting manager"; missing name → "Assigned reviewer").
    ///
    /// `actual` is the retained preview flag (submit passes
    /// `action === 'actuals' || state in {authorized, returned}`).
    #[allow(clippy::too_many_arguments)]
    pub async fn overtime_preview(
        &self,
        connection: &mut PgConnection,
        actor: &OvertimeFlowFactsActor,
        staff: &OvertimePreviewStaffFacts,
        input: &OvertimePreviewInput,
        actual: bool,
        exclude_id: Option<&str>,
        now: TimestampMillis,
    ) -> TxResult<OvertimePreviewOutcome> {
        let eligible: Option<bool> = sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(
            preview_plan_sql(RD_OVERTIME_ELIGIBILITY),
        ))
        .bind(&actor.company_id)
        .bind(&staff.engagement_id)
        .fetch_optional(&mut *connection)
        .await?;
        let route = self
            .overtime_route_steps(
                connection,
                actor,
                &actor.company_id,
                &actor.user_id,
                &[],
                now,
            )
            .await?;
        let mut blockers = overtime_setup_blockers(
            eligible,
            &staff.worker_type,
            route.blocked_reason.as_deref(),
        );

        let time_row = sqlx::query(sqlx::AssertSqlSafe(preview_plan_sql(
            RD_OVERTIME_PREVIEW_TIME,
        )))
        .bind(&input.start_local)
        .bind(&input.timezone)
        .bind(&input.end_local)
        .bind(&input.timezone)
        .bind(&input.start_local)
        .bind(&input.timezone)
        .bind(&input.timezone)
        .bind(&input.end_local)
        .bind(&input.timezone)
        .bind(&input.timezone)
        .fetch_optional(&mut *connection)
        .await?;
        let Some(time_row) = time_row else {
            return Err(BusinessError::new(
                FailureKind::InvalidInput,
                "OVERTIME_TIME",
                MSG_TIME_INVALID,
            )
            .into());
        };
        let starts_at: i64 = time_row.try_get("starts_at")?;
        let ends_at: i64 = time_row.try_get("ends_at")?;
        let local_start: String = time_row.try_get("local_start")?;
        let local_end: String = time_row.try_get("local_end")?;
        if local_start != input.start_local || local_end != input.end_local {
            return Err(BusinessError::new(
                FailureKind::InvalidInput,
                "OVERTIME_TIME",
                MSG_TIME_INVALID,
            )
            .into());
        }
        let minutes = overtime_minutes(starts_at, ends_at, input.break_minutes)?;

        let start_date = input.start_local.get(..10).unwrap_or(&input.start_local);
        let end_date = input.end_local.get(..10).unwrap_or(&input.end_local);
        if start_date < staff.start_date.as_str()
            || staff.end_date.as_deref().is_some_and(|end| end_date > end)
        {
            blockers.push(MSG_INTERVAL_DATES.to_owned());
        }
        if actual || input.mode == "retrospective" {
            if ends_at > now.get() {
                blockers.push(MSG_FUTURE_ACTUAL.to_owned());
            }
            if input.mode == "retrospective" && input.late_explanation.trim().is_empty() {
                blockers.push(MSG_LATE_EXPLANATION.to_owned());
            }
        } else if starts_at < now.get() {
            blockers.push(MSG_ALREADY_STARTED.to_owned());
        }

        let overlap: Option<String> = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(
            preview_plan_sql(RD_OVERTIME_OVERLAP),
        ))
        .bind(&actor.company_id)
        .bind(&staff.engagement_id)
        .bind(exclude_id)
        .bind(ends_at)
        .bind(starts_at)
        .fetch_optional(&mut *connection)
        .await?;
        if overlap.is_some() {
            blockers.push(MSG_OVERLAP.to_owned());
        }

        if let Some(roster_shift_id) = &input.roster_shift_id {
            let effect: Option<i64> = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(
                preview_plan_sql(RD_OVERTIME_ROSTER_SHIFT_EFFECT),
            ))
            .bind(roster_shift_id)
            .bind(&actor.company_id)
            .bind(&staff.engagement_id)
            .fetch_optional(&mut *connection)
            .await?;
            if effect.is_none() {
                blockers.push(MSG_ROSTER_SHIFT.to_owned());
            }
        }

        let mut reviewers = Vec::with_capacity(route.steps.len());
        for step in &route.steps {
            let name: Option<String> = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(
                preview_plan_sql(RD_OVERTIME_REVIEWER),
            ))
            .bind(&actor.company_id)
            .bind(&step.user_id)
            .fetch_optional(&mut *connection)
            .await?;
            reviewers.push(OvertimeReviewerFact {
                stage_label: if step.authority == "hr_admin" {
                    "Independent HR approval".to_owned()
                } else {
                    "Reporting manager".to_owned()
                },
                user_id: step.user_id.clone(),
                name: name.unwrap_or_else(|| "Assigned reviewer".to_owned()),
            });
        }

        let can_submit = blockers.is_empty();
        Ok(OvertimePreviewOutcome {
            blockers,
            can_submit,
            route,
            starts_at,
            ends_at,
            minutes,
            reviewers,
        })
    }
}

/// One approval step handed to the workflow open port
/// (field-for-field the workflow `StaffApprovalStep` subset).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimeApprovalOpenStep {
    pub user_id: String,
    pub authority: String,
    pub candidate_user_ids: Vec<String>,
    pub required_role: Option<String>,
    pub stage: Option<String>,
    /// `JSON.stringify(step.snapshot)` when the step carries one.
    pub snapshot_json: Option<String>,
}

/// Workflow approval-open request for one overtime submission
/// (field-for-field the workflow `OpenOwnerApproval` subset with
/// `kind = "overtime"` fixed; `assignee` is always `None` on the
/// retained overtime submit path).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimeSubmissionOpenRequest {
    pub key: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub record_id: String,
    pub phase: String,
    pub requester_user_id: String,
    pub assignee_user_id: Option<String>,
    pub record_version: i64,
    pub steps: Vec<OvertimeApprovalOpenStep>,
    pub now: i64,
}

/// Workflow-owned approval-open port. People Payroll has no
/// workflow dependency, so composition binds this port to the
/// landed workflow `open_owner_approval` (instance/step writes,
/// cycle supersede, same-key replay): identical inputs/outputs,
/// errors propagate unchanged. The default-shaped expectation is
/// fail-loud — an unbound port must never fabricate an instance.
pub trait OvertimeApprovalOpenPort: Send + Sync {
    fn open_submission<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a OvertimeSubmissionOpenRequest,
    ) -> PgWorkFuture<'a, String, BusinessError>;
}

pub struct OvertimeSubmissionOpenInput<'a> {
    pub key: &'a str,
    pub actor: &'a OvertimeFlowFactsActor,
    pub record_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
    pub row: &'a OvertimeSubmitRowFacts,
    pub record_version: i64,
    pub verdict: &'a OvertimeSubmitVerdict,
    pub now: TimestampMillis,
}

pub struct OvertimeWithdrawalClose<'a> {
    pub actor: &'a OvertimeFlowFactsActor,
    pub key: &'a str,
    pub record_id: &'a str,
    pub row_version: i64,
    pub note: &'a str,
    pub now: TimestampMillis,
}

/// Build the workflow open request from a submit verdict: phase
/// and steps verbatim (the verdict already filtered
/// `department_approval` steps for authorization), requester is
/// the row creator, assignee `null` — exactly the retained
/// `openApproval(key, 'overtime', id, phase, row.created_by, null,
/// route, version)` call.
pub fn overtime_submission_open_request(
    input: OvertimeSubmissionOpenInput<'_>,
) -> OvertimeSubmissionOpenRequest {
    let OvertimeSubmissionOpenInput {
        key,
        actor,
        record_id,
        branch_id,
        department_id,
        row,
        record_version,
        verdict,
        now,
    } = input;
    OvertimeSubmissionOpenRequest {
        key: key.to_owned(),
        company_id: actor.company_id.clone(),
        branch_id: branch_id.map(str::to_owned),
        department_id: department_id.map(str::to_owned),
        record_id: record_id.to_owned(),
        phase: verdict.phase.to_owned(),
        requester_user_id: row.created_by.clone(),
        assignee_user_id: None,
        record_version,
        steps: verdict
            .steps
            .iter()
            .map(|step| OvertimeApprovalOpenStep {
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

/// Retained preview snapshot JSON (`JSON.stringify(p)` where `p`
/// is the preview result): input fields in schema order, then
/// `startsAt`, `endsAt`, `minutes`, `hours`, `blockers`,
/// `canSubmit`, `reviewers`.
pub fn overtime_preview_snapshot_json(
    input: &OvertimePreviewInput,
    outcome: &OvertimePreviewOutcome,
) -> String {
    serde_json::json!({
        "mode": input.mode,
        "startLocal": input.start_local,
        "endLocal": input.end_local,
        "timezone": input.timezone,
        "breakMinutes": input.break_minutes,
        "reason": input.reason,
        "lateExplanation": input.late_explanation,
        "rosterShiftId": input.roster_shift_id,
        "startsAt": outcome.starts_at,
        "endsAt": outcome.ends_at,
        "minutes": outcome.minutes,
        "hours": outcome.minutes as f64 / 60.0,
        "blockers": outcome.blockers,
        "canSubmit": outcome.can_submit,
        "reviewers": outcome
            .reviewers
            .iter()
            .map(|reviewer| serde_json::json!({
                "stage": reviewer.stage_label,
                "userId": reviewer.user_id,
                "name": reviewer.name,
            }))
            .collect::<Vec<_>>(),
    })
    .to_string()
}

impl PgOvertimeFlowFacts {
    /// Open the submission approval and persist the preview
    /// snapshot, in retained effect order: the workflow open port
    /// first (instance/step writes), then the people-owned
    /// snapshot statement (`pp_overtime_stmt_3`: planned snapshot
    /// under authorization, actuals snapshot otherwise,
    /// `decision_note` cleared). Port errors propagate unchanged
    /// and happen before any snapshot write. Returns the instance
    /// id (`approval-{key}` from the bound port).
    #[allow(clippy::too_many_arguments)]
    pub async fn open_submission_approval<P>(
        &self,
        connection: &mut PgConnection,
        port: &P,
        key: &str,
        actor: &OvertimeFlowFactsActor,
        record_id: &str,
        branch_id: Option<&str>,
        department_id: Option<&str>,
        row: &OvertimeSubmitRowFacts,
        record_version: i64,
        verdict: &OvertimeSubmitVerdict,
        input: &OvertimePreviewInput,
        outcome: &OvertimePreviewOutcome,
        now: TimestampMillis,
    ) -> TxResult<String>
    where
        P: OvertimeApprovalOpenPort,
    {
        let request = overtime_submission_open_request(OvertimeSubmissionOpenInput {
            key,
            actor,
            record_id,
            branch_id,
            department_id,
            row,
            record_version,
            verdict,
            now,
        });
        let instance_id = port.open_submission(connection, &request).await?;

        let stmt = crate::adapters::native_command_sql::statement("pp_overtime_stmt_3")
            .expect("overtime snapshot statement must be registered");
        sqlx::query(sqlx::AssertSqlSafe(stmt.sql))
            .bind(overtime_preview_snapshot_json(input, outcome))
            .bind(record_id)
            .bind(verdict.authorization)
            .execute(&mut *connection)
            .await?;
        Ok(instance_id)
    }
}

/// Workflow prepare-decision request (field-for-field the workflow
/// `prepare_owner_decision` inputs with `kind = "overtime"` fixed,
/// plus the retained TS `override` flag, the view-layer
/// `can_override` eligibility and the caller-built TS decision
/// evidence — the leave/expense workflow-prepare precedent:
/// composition forwards `can_override`/`evidence_json` into the
/// workflow `DecisionOverride` / `..._with_evidence` variants).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimePrepareRequest {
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
    /// Only consumed on the override arm (view `canOverride`).
    pub can_override: bool,
    /// Plain activeAuthority or override evidence payload (TS
    /// `decisionEvidence`, owner-built — see `create.rs`).
    pub evidence_json: String,
    pub now: i64,
}

/// Workflow prepare-decision outcome: the TS `decision.final` /
/// `decision.next?.stage` pair plus the instance phase. The landed
/// workflow port returns only `final_decision`/`phase`, so
/// composition binds `next_stage: None`; the native command path
/// (`create.rs`) derives the stage owner-side from the advanced
/// instance's current step after prepare (the workflow advance
/// lands `current_step` on the next pending step, whose stage is
/// the retained `next?.stage`). This helper's callers supply it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimePrepareOutcome {
    pub final_decision: bool,
    pub next_stage: Option<String>,
    pub phase: String,
}

/// Workflow-owned prepare-decision port. People Payroll has no
/// workflow dependency; composition binds this to the landed
/// workflow `prepare_owner_decision`. Errors propagate unchanged.
pub trait OvertimeApprovalPreparePort: Send + Sync {
    fn prepare_decision<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a OvertimePrepareRequest,
    ) -> PgWorkFuture<'a, OvertimePrepareOutcome, BusinessError>;
}

/// Workflow close-approvals request (the retained `cancel` arm the
/// withdraw path uses; field-for-field the workflow
/// `close_owner_approvals` inputs with `kind = "overtime"`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimeCloseRequest {
    pub key: String,
    pub company_id: String,
    pub record_id: String,
    pub user_id: String,
    pub reason: String,
    pub expected_version: i64,
    pub now: i64,
}

/// Workflow-owned close-approvals port; composition binds the
/// landed workflow `close_owner_approvals`.
pub trait OvertimeApprovalClosePort: Send + Sync {
    fn close_approvals<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a OvertimeCloseRequest,
    ) -> PgWorkFuture<'a, (), BusinessError>;
}

/// Overtime row facts the retained decide arm gates on
/// (`OvertimeRow` subset).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimeDecisionRowFacts {
    pub state: String,
    pub version: i64,
    pub engagement_id: String,
    pub start_local: String,
    pub end_local: String,
    pub ends_at: i64,
    pub minutes: i64,
    pub timezone: String,
    pub actuals_snapshot_present: bool,
}

/// Result of a people-side decision application.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimeDecisionApplication {
    pub next_state: &'static str,
    pub final_decision: bool,
    pub phase: String,
}

/// Retained decide-arm transition (`applyCommand` else-branch):
/// reject from authorization → `rejected`, otherwise `returned`;
/// approve from authorization → `authorized` when final else stays
/// `pending_authorization`; approve elsewhere → `approved` when
/// final, `pending_hr` when the next step is the HR stage, else
/// `pending_verification`.
pub fn overtime_decision_next_state(
    row_state: &str,
    approve: bool,
    final_decision: bool,
    next_stage: Option<&str>,
) -> &'static str {
    if !approve {
        if row_state == "pending_authorization" {
            "rejected"
        } else {
            "returned"
        }
    } else if row_state == "pending_authorization" {
        if final_decision {
            "authorized"
        } else {
            "pending_authorization"
        }
    } else if final_decision {
        "approved"
    } else if next_stage == Some("hr_approval") {
        "pending_hr"
    } else {
        "pending_verification"
    }
}

fn overtime_stmt(kind: &str) -> &'static crate::adapters::native_command_sql::NativeStatement {
    crate::adapters::native_command_sql::statement(kind)
        .expect("overtime statement must be registered")
}

impl PgOvertimeFlowFacts {
    /// Apply one overtime decision in retained effect order:
    /// workflow prepare (port) → approved gates + handoff insert
    /// when the transition lands `approved` → decision-note update
    /// (`pp_overtime_stmt_5`) → state update
    /// (`pp_overtime_stmt_6`, version+1). The approved gates mirror
    /// TS exactly: final + actuals snapshot present + interval
    /// ended (`OVERTIME_REVIEW`), then no manual time-entry
    /// conflict on the worked dates (`OVERTIME_RECONCILIATION`, via
    /// `RD_OVERTIME_TIME_CONFLICT`). All writes run on the caller's
    /// transaction; a gate failure after the port prepare relies on
    /// that transaction rolling back, exactly as the retained
    /// staged-effects commit discards the whole command.
    /// `can_override`/`evidence_json` ride the prepare request
    /// verbatim (the caller owns the TS evidence assembly, exactly
    /// as the leave/expense adapters own theirs).
    #[allow(clippy::too_many_arguments)]
    pub async fn apply_overtime_decision<P>(
        &self,
        connection: &mut PgConnection,
        port: &P,
        actor: &OvertimeFlowFactsActor,
        key: &str,
        record_id: &str,
        row: &OvertimeDecisionRowFacts,
        approve: bool,
        note: &str,
        override_decision: bool,
        can_override: bool,
        evidence_json: &str,
        now: TimestampMillis,
    ) -> TxResult<OvertimeDecisionApplication>
    where
        P: OvertimeApprovalPreparePort,
    {
        let request = OvertimePrepareRequest {
            key: key.to_owned(),
            company_id: actor.company_id.clone(),
            user_id: actor.user_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            role: actor.role.clone(),
            record_id: record_id.to_owned(),
            approve,
            note: note.to_owned(),
            expected_version: row.version,
            override_decision,
            can_override,
            evidence_json: evidence_json.to_owned(),
            now: now.get(),
        };
        let prepared = port.prepare_decision(connection, &request).await?;
        let next_state = overtime_decision_next_state(
            &row.state,
            approve,
            prepared.final_decision,
            prepared.next_stage.as_deref(),
        );

        if next_state == "approved" {
            if !prepared.final_decision || !row.actuals_snapshot_present || row.ends_at > now.get()
            {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "OVERTIME_REVIEW",
                    "Complete independent actual-hours reviews before handoff.",
                )
                .into());
            }
            let start_date = row.start_local.get(..10).unwrap_or(&row.start_local);
            let end_date = row.end_local.get(..10).unwrap_or(&row.end_local);
            let conflict: Option<String> = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(
                preview_plan_sql(RD_OVERTIME_TIME_CONFLICT),
            ))
            .bind(&actor.company_id)
            .bind(&row.engagement_id)
            .bind(start_date)
            .bind(end_date)
            .fetch_optional(&mut *connection)
            .await?;
            if conflict.is_some() {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "OVERTIME_RECONCILIATION",
                    "Manual overtime exists on these dates. Ask Payroll to reconcile that entry before final approval; an approved time entry cannot be overwritten.",
                )
                .into());
            }
            let stmt = overtime_stmt("pp_overtime_stmt_4");
            sqlx::query(sqlx::AssertSqlSafe(stmt.sql))
                .bind(format!("handoff-{record_id}"))
                .bind(record_id)
                .bind(&actor.company_id)
                .bind(&row.engagement_id)
                .bind(row.version + 1)
                .bind(start_date)
                .bind(row.minutes)
                .bind(&row.timezone)
                .bind(&actor.user_id)
                .bind(now.get())
                .execute(&mut *connection)
                .await?;
        }

        let note_stmt = overtime_stmt("pp_overtime_stmt_5");
        sqlx::query(sqlx::AssertSqlSafe(note_stmt.sql))
            .bind(note)
            .bind(record_id)
            .execute(&mut *connection)
            .await?;

        let state_stmt = overtime_stmt("pp_overtime_stmt_6");
        sqlx::query(sqlx::AssertSqlSafe(state_stmt.sql))
            .bind(next_state)
            .bind(row.version + 1)
            .bind(now.get())
            .bind(record_id)
            .execute(&mut *connection)
            .await?;

        Ok(OvertimeDecisionApplication {
            next_state,
            final_decision: prepared.final_decision,
            phase: prepared.phase,
        })
    }

    /// Withdraw one overtime request in retained effect order:
    /// workflow close (`cancel`) first, then the state update to
    /// `withdrawn` at version+1 (`pp_overtime_stmt_6`). No
    /// decision-note write on this arm, exactly as retained.
    pub async fn close_overtime_withdrawal<C>(
        &self,
        connection: &mut PgConnection,
        port: &C,
        input: OvertimeWithdrawalClose<'_>,
    ) -> TxResult<()>
    where
        C: OvertimeApprovalClosePort,
    {
        let OvertimeWithdrawalClose {
            actor,
            key,
            record_id,
            row_version,
            note,
            now,
        } = input;
        let request = OvertimeCloseRequest {
            key: key.to_owned(),
            company_id: actor.company_id.clone(),
            record_id: record_id.to_owned(),
            user_id: actor.user_id.clone(),
            reason: note.to_owned(),
            expected_version: row_version,
            now: now.get(),
        };
        port.close_approvals(connection, &request).await?;

        let stmt = overtime_stmt("pp_overtime_stmt_6");
        sqlx::query(sqlx::AssertSqlSafe(stmt.sql))
            .bind("withdrawn")
            .bind(row_version + 1)
            .bind(now.get())
            .bind(record_id)
            .execute(&mut *connection)
            .await?;
        Ok(())
    }
}

/// Failure of [`PgOvertimeFlowFacts::submit_actuals`]: a
/// transaction/business error, or the preview blocker list
/// (composition throws it joined as `409 OVERTIME_BLOCKED`, in
/// retained order after the static gates).
#[derive(Debug)]
pub enum OvertimeActualsError {
    Tx(PgTransactionError<BusinessError>),
    Blocked(Vec<String>),
}

impl From<PgTransactionError<BusinessError>> for OvertimeActualsError {
    fn from(error: PgTransactionError<BusinessError>) -> Self {
        Self::Tx(error)
    }
}

impl From<sqlx::Error> for OvertimeActualsError {
    fn from(error: sqlx::Error) -> Self {
        Self::Tx(PgTransactionError::from(error))
    }
}

/// Result of a successful actuals submission.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimeActualsOutcome {
    pub next_state: &'static str,
    pub instance_id: String,
    pub preview: OvertimePreviewOutcome,
}

fn actuals_action_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "OVERTIME_ACTION",
        "This action is not available to you at the current stage.",
    )
}

fn actuals_mode_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "OVERTIME_MODE",
        "Start a new request to change between advance and retrospective.",
    )
}

fn actuals_engagement_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ENGAGEMENT_CHANGED",
        "This request belongs to a previous engagement. Start a new request.",
    )
}

/// Retained overtime actuals authorization (`applyCommand`,
/// `actuals` arm) over already-read facts, in exact TS order
/// relative to the pure gates: permitted (creator in
/// `authorized`/`returned` — the `getOvertime` actuals grant) →
/// mode → engagement → preview blockers. The verdict is always
/// the non-authorization arm (`actual` is true by action):
/// full route, phase `request`, next state
/// `pending_verification`.
pub fn overtime_actuals_decision(
    actor_user_id: &str,
    input_mode: &str,
    row: &OvertimeSubmitRowFacts,
    staff_engagement_id: &str,
    route: &OvertimeFlowRouteFact,
    blockers: &[String],
) -> OvertimeSubmitDecision {
    if row.created_by != actor_user_id || !["authorized", "returned"].contains(&row.state.as_str())
    {
        return OvertimeSubmitDecision::Denied(actuals_action_denied());
    }
    if input_mode != row.mode {
        return OvertimeSubmitDecision::Denied(actuals_mode_denied());
    }
    if staff_engagement_id != row.engagement_id {
        return OvertimeSubmitDecision::Denied(actuals_engagement_denied());
    }
    if !blockers.is_empty() {
        return OvertimeSubmitDecision::Blocked(blockers.to_vec());
    }
    OvertimeSubmitDecision::Ready(OvertimeSubmitVerdict {
        authorization: false,
        phase: "request",
        next_state: "pending_verification",
        steps: route.steps.clone(),
    })
}

impl PgOvertimeFlowFacts {
    /// Submit actual hours for one authorized/returned overtime
    /// row, in retained effect order:
    ///
    /// 1. permitted + mode pre-gates (before any read, exactly as
    ///    retained — permitted at the permitted-actions check,
    ///    mode before preview);
    /// 2. preview with `actual = true` and self-exclusion
    ///    (registered plans verbatim via
    ///    [`PgOvertimeFlowFacts::overtime_preview`]);
    /// 3. engagement gate, then blocker gate
    ///    ([`OvertimeActualsError::Blocked`] carries the joined
    ///    throw to composition);
    /// 4. details UPDATE (`pp_overtime_stmt_2`);
    /// 5. workflow open via the bound port (phase `request`, full
    ///    route steps verbatim);
    /// 6. snapshot (`pp_overtime_stmt_3`, authorization `false` →
    ///    actuals snapshot, decision note cleared);
    /// 7. state UPDATE (`pp_overtime_stmt_6` →
    ///    `pending_verification`, version+1).
    #[allow(clippy::too_many_arguments)]
    pub async fn submit_actuals<P>(
        &self,
        connection: &mut PgConnection,
        port: &P,
        key: &str,
        actor: &OvertimeFlowFactsActor,
        record_id: &str,
        branch_id: Option<&str>,
        department_id: Option<&str>,
        row: &OvertimeSubmitRowFacts,
        row_version: i64,
        staff: &OvertimePreviewStaffFacts,
        input: &OvertimePreviewInput,
        now: TimestampMillis,
    ) -> Result<OvertimeActualsOutcome, OvertimeActualsError>
    where
        P: OvertimeApprovalOpenPort,
    {
        if row.created_by != actor.user_id
            || !["authorized", "returned"].contains(&row.state.as_str())
        {
            return Err(OvertimeActualsError::Tx(actuals_action_denied().into()));
        }
        if input.mode != row.mode {
            return Err(OvertimeActualsError::Tx(actuals_mode_denied().into()));
        }

        let preview = self
            .overtime_preview(connection, actor, staff, input, true, Some(record_id), now)
            .await?;

        if staff.engagement_id != row.engagement_id {
            return Err(OvertimeActualsError::Tx(actuals_engagement_denied().into()));
        }
        if !preview.blockers.is_empty() {
            return Err(OvertimeActualsError::Blocked(preview.blockers.clone()));
        }
        let verdict = match overtime_actuals_decision(
            &actor.user_id,
            &input.mode,
            row,
            &staff.engagement_id,
            &preview.route,
            &preview.blockers,
        ) {
            OvertimeSubmitDecision::Ready(verdict) => verdict,
            OvertimeSubmitDecision::Denied(error) => {
                return Err(OvertimeActualsError::Tx(error.into()));
            }
            OvertimeSubmitDecision::Blocked(blockers) => {
                return Err(OvertimeActualsError::Blocked(blockers));
            }
        };

        let details_stmt = crate::adapters::native_command_sql::statement("pp_overtime_stmt_2")
            .expect("overtime details statement must be registered");
        sqlx::query(sqlx::AssertSqlSafe(details_stmt.sql))
            .bind(&input.start_local)
            .bind(&input.end_local)
            .bind(&input.timezone)
            .bind(preview.starts_at)
            .bind(preview.ends_at)
            .bind(input.break_minutes)
            .bind(preview.minutes)
            .bind(&input.reason)
            .bind(&input.late_explanation)
            .bind(&input.roster_shift_id)
            .bind(record_id)
            .execute(&mut *connection)
            .await?;

        let request = overtime_submission_open_request(OvertimeSubmissionOpenInput {
            key,
            actor,
            record_id,
            branch_id,
            department_id,
            row,
            record_version: row_version + 1,
            verdict: &verdict,
            now,
        });
        let instance_id = port.open_submission(connection, &request).await?;

        let stmt = crate::adapters::native_command_sql::statement("pp_overtime_stmt_3")
            .expect("overtime snapshot statement must be registered");
        sqlx::query(sqlx::AssertSqlSafe(stmt.sql))
            .bind(overtime_preview_snapshot_json(input, &preview))
            .bind(record_id)
            .bind(false)
            .execute(&mut *connection)
            .await?;

        let state_stmt = crate::adapters::native_command_sql::statement("pp_overtime_stmt_6")
            .expect("overtime state statement must be registered");
        sqlx::query(sqlx::AssertSqlSafe(state_stmt.sql))
            .bind(verdict.next_state)
            .bind(row_version + 1)
            .bind(now.get())
            .bind(record_id)
            .execute(&mut *connection)
            .await?;

        Ok(OvertimeActualsOutcome {
            next_state: verdict.next_state,
            instance_id,
            preview,
        })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use erpx_platform_shared_server::public::FailureKind;
    use sqlx::Connection;

    const NOW: i64 = 1_768_478_400_000; // 2026-01-15T12:00:00Z

    fn now() -> TimestampMillis {
        TimestampMillis::new(NOW)
    }

    fn actor(company: &str) -> OvertimeFlowFactsActor {
        OvertimeFlowFactsActor {
            user_id: "requester-user".into(),
            company_id: company.into(),
            assignment_id: "a-req".into(),
            role: "plain-role".into(),
            branch_id: Some("branch-1".into()),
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
    fn department_step_maps_field_for_field_onto_the_mirror() {
        let step = RouteStepFact {
            user_id: "head-user".into(),
            authority: "department".into(),
            candidate_user_ids: vec!["head-user".into()],
            required_role: None,
            stage: Some("department_approval".into()),
            snapshot: Some(json!({"departmentPolicyVersion": 0})),
        };
        let mapped = flow_step_from_people(step);
        assert_eq!(
            mapped,
            OvertimeFlowRouteStepFact {
                user_id: "head-user".into(),
                authority: "department".into(),
                candidate_user_ids: vec!["head-user".into()],
                required_role: None,
                stage: Some("department_approval".into()),
                snapshot: Some(json!({"departmentPolicyVersion": 0})),
            }
        );
    }

    #[test]
    fn saved_approver_selects_the_ordinal_or_none() {
        let steps = vec![(0, "head-user".to_owned()), (1, "hr-user".to_owned())];
        assert_eq!(saved_approver(&steps, 0).as_deref(), Some("head-user"));
        assert_eq!(saved_approver(&steps, 1).as_deref(), Some("hr-user"));
        assert_eq!(saved_approver(&steps, 99), None);
        assert_eq!(saved_approver(&[], 0), None);
    }

    fn submit_row(mode: &str, state: &str) -> OvertimeSubmitRowFacts {
        OvertimeSubmitRowFacts {
            mode: mode.into(),
            state: state.into(),
            created_by: "requester-user".into(),
            engagement_id: "e-req".into(),
        }
    }

    fn submit_route() -> OvertimeFlowRouteFact {
        OvertimeFlowRouteFact {
            steps: vec![
                OvertimeFlowRouteStepFact {
                    user_id: "head-user".into(),
                    authority: "department".into(),
                    candidate_user_ids: vec!["head-user".into()],
                    required_role: None,
                    stage: Some("department_approval".into()),
                    snapshot: None,
                },
                OvertimeFlowRouteStepFact {
                    user_id: "hr-user".into(),
                    authority: "hr_admin".into(),
                    candidate_user_ids: vec!["hr-user".into()],
                    required_role: None,
                    stage: Some("hr_approval".into()),
                    snapshot: None,
                },
            ],
            blocked_reason: None,
        }
    }

    fn ready(decision: OvertimeSubmitDecision) -> OvertimeSubmitVerdict {
        match decision {
            OvertimeSubmitDecision::Ready(verdict) => verdict,
            other => panic!("expected Ready, got {other:?}"),
        }
    }

    fn denied(decision: OvertimeSubmitDecision) -> BusinessError {
        match decision {
            OvertimeSubmitDecision::Denied(error) => error,
            other => panic!("expected Denied, got {other:?}"),
        }
    }

    #[test]
    fn submit_authorization_filters_department_stage_for_advance() {
        let verdict = ready(overtime_submit_decision(
            "requester-user",
            "advance",
            &submit_row("advance", "draft"),
            "e-req",
            &submit_route(),
            &[],
        ));
        assert!(verdict.authorization);
        assert_eq!(verdict.phase, "start");
        assert_eq!(verdict.next_state, "pending_authorization");
        assert_eq!(verdict.steps.len(), 1);
        assert_eq!(verdict.steps[0].user_id, "head-user");
        assert_eq!(
            verdict.steps[0].stage.as_deref(),
            Some("department_approval")
        );

        // Rejected rows submit through the same authorization arm.
        let verdict = ready(overtime_submit_decision(
            "requester-user",
            "advance",
            &submit_row("advance", "rejected"),
            "e-req",
            &submit_route(),
            &[],
        ));
        assert!(verdict.authorization);
    }

    #[test]
    fn submit_authorization_keeps_full_route_for_retrospective() {
        let verdict = ready(overtime_submit_decision(
            "requester-user",
            "retrospective",
            &submit_row("retrospective", "draft"),
            "e-req",
            &submit_route(),
            &[],
        ));
        assert!(!verdict.authorization);
        assert_eq!(verdict.phase, "request");
        assert_eq!(verdict.next_state, "pending_verification");
        assert_eq!(verdict.steps.len(), 2);
    }

    #[test]
    fn submit_authorization_gates_in_retained_order() {
        use erpx_platform_shared_server::public::FailureKind;
        let route = submit_route();

        // Wrong actor (not the creator): 403 before every other gate.
        let error = denied(overtime_submit_decision(
            "other-user",
            "retrospective",
            &submit_row("advance", "pending_hr"),
            "e-other",
            &route,
            &["blocked".into()],
        ));
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "OVERTIME_ACTION");
        assert_eq!(
            error.message,
            "This action is not available to you at the current stage."
        );

        // Owner in a non-submittable state: same 403.
        let error = denied(overtime_submit_decision(
            "requester-user",
            "advance",
            &submit_row("advance", "pending_authorization"),
            "e-req",
            &route,
            &[],
        ));
        assert_eq!(error.code, "OVERTIME_ACTION");

        // Mode mismatch precedes engagement and blockers.
        let error = denied(overtime_submit_decision(
            "requester-user",
            "retrospective",
            &submit_row("advance", "draft"),
            "e-other",
            &route,
            &["blocked".into()],
        ));
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "OVERTIME_MODE");
        assert_eq!(
            error.message,
            "Start a new request to change between advance and retrospective."
        );

        // Engagement mismatch precedes blockers.
        let error = denied(overtime_submit_decision(
            "requester-user",
            "advance",
            &submit_row("advance", "draft"),
            "e-other",
            &route,
            &["blocked".into()],
        ));
        assert_eq!(error.code, "ENGAGEMENT_CHANGED");
        assert_eq!(
            error.message,
            "This request belongs to a previous engagement. Start a new request."
        );

        // Blockers ride as the ordered list (composition throws them
        // joined as 409 OVERTIME_BLOCKED, the blocked-route reason
        // first as setup pushes it).
        let decision = overtime_submit_decision(
            "requester-user",
            "advance",
            &submit_row("advance", "draft"),
            "e-req",
            &route,
            &[
                "Appoint an independent HR reviewer for this request.".into(),
                "Another overtime request overlaps this interval.".into(),
            ],
        );
        assert_eq!(
            decision,
            OvertimeSubmitDecision::Blocked(vec![
                "Appoint an independent HR reviewer for this request.".to_owned(),
                "Another overtime request overlaps this interval.".to_owned(),
            ])
        );
    }

    #[test]
    fn setup_blockers_order_eligibility_then_route() {
        let eligibility = "Ask HR to configure explicit overtime eligibility for your engagement in People settings.";
        // No eligibility row + employee: clean; contractor: blocked.
        assert!(overtime_setup_blockers(None, "employee", None).is_empty());
        assert_eq!(
            overtime_setup_blockers(None, "contractor", None),
            [eligibility]
        );
        // Explicit ineligible blocks any worker type; eligible clears.
        assert_eq!(
            overtime_setup_blockers(Some(false), "employee", None),
            [eligibility]
        );
        assert!(overtime_setup_blockers(Some(true), "contractor", None).is_empty());
        // Route reason second; empty reason is JS-falsy (skipped).
        assert_eq!(
            overtime_setup_blockers(Some(false), "employee", Some("Route blocked.")),
            [eligibility, "Route blocked."]
        );
        assert!(overtime_setup_blockers(Some(true), "employee", Some("")).is_empty());
    }

    #[test]
    fn overtime_minutes_matches_retained_bounds() {
        assert_eq!(overtime_minutes(0, 120 * 60_000, 30).unwrap(), 90);
        assert_eq!(overtime_minutes(0, 1440 * 60_000, 0).unwrap(), 1440);
        for (starts, ends, break_minutes) in [
            (0, 90_000, 0),        // not a whole minute
            (60_000, 60_000, 0),   // zero elapsed
            (0, 1441 * 60_000, 0), // over 24h
            (0, 60 * 60_000, 60),  // break not shorter than interval
        ] {
            let error = overtime_minutes(starts, ends, break_minutes).unwrap_err();
            assert_eq!(error.kind, FailureKind::InvalidInput);
            assert_eq!(error.code, "OVERTIME_TIME");
            assert_eq!(
                error.message,
                "Enter an interval of up to 24 hours and a break shorter than the interval."
            );
        }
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
             ('branch-1','branch','main','Main branch','company','branch-1'),\
             ('dept-a','department','dept-a','Department A','company','branch-1');\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','plain-role','Plain',true,1,'active'),\
             ('*','hr-role','HR',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','plain-role',1,'[]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0),\
             ('*','hr-role',1,'[\"workflow.hr_admin\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-head','head-user','company','Head User','TH','active',1,'fixture',0,0),\
             ('p-hr','hr-user','company','HR User','TH','active',1,'fixture',0,0),\
             ('p-req','requester-user','company','Requester User','TH','active',1,'fixture',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,level_id,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-head','p-head','company','branch-1','dept-a','employee','salaried','active','2000-01-01','2999-12-31',NULL,NULL,'Staff','THB',1,'fixture',0,0),\
             ('e-hr','p-hr','company','branch-1','dept-a','employee','salaried','active','2000-01-01','2999-12-31','p-head',NULL,'Staff','THB',1,'fixture',0,0),\
             ('e-req','p-req','company','branch-1','dept-a','employee','salaried','active','2000-01-01','2999-12-31','p-head',NULL,'Staff','THB',1,'fixture',0,0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-head','head-user','plain-role','[]','company','branch-1',0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-hr','hr-user','hr-role','[]','company','branch-1',0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-req','requester-user','plain-role','[]','company','branch-1',0,9000000000000,NULL,1,'branch','branch-1',NULL,'manual',NULL);\
             INSERT INTO authority_seats(company_id,kind,scope_id,person_id,effective_at) VALUES \
             ('company','head','dept-a','p-head',0),\
             ('company','hr','company','p-hr',0),\
             ('company','ceo','company','p-head',0) ON CONFLICT (company_id,kind,scope_id) DO UPDATE SET person_id=EXCLUDED.person_id,effective_at=EXCLUDED.effective_at;\
             INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES \
             ('company','alias-user','local:alias-user','p-head','active','local',1),\
             ('company','head-user','local:head-user','p-head','active','local',1),\
             ('company','hr-user','local:hr-user','p-hr','active','local',1),\
             ('company','requester-user','local:requester-user','p-req','active','local',1);\
             INSERT INTO overtime_requests(id,company_id,engagement_id,person_id,branch_id,department_id,created_by,mode,state,timezone,start_local,end_local,starts_at,ends_at,break_minutes,minutes,reason,version,created_at,updated_at) VALUES \
             ('ot-draft','company','e-req','p-req','branch-1','dept-a','requester-user','advance','draft','UTC','2026-02-01T09:00','2026-02-01T11:00',1000,2000,0,120,'Reason',1,1,1),\
             ('ot-pending','company','e-req','p-req','branch-1','dept-a','requester-user','advance','pending_authorization','UTC','2026-02-01T09:00','2026-02-01T11:00',1000,2000,0,120,'Reason',1,1,1);\
             INSERT INTO approval_instances(id,company_id,record_type,record_id,phase,cycle,requester_user_id,state,current_step,created_at,updated_at) VALUES \
             ('inst-ot-1','company','overtime','ot-pending','start',1,'requester-user','pending',0,1,1);\
             INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state,stage) VALUES \
             ('step-ot1','inst-ot-1',0,'head-user','department','pending','department_approval'),\
             ('step-ot2','inst-ot-1',1,'hr-user','hr_admin','pending','hr_approval')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn overtime_flow_facts_draft_route_pending_pool_and_absent_parity() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let facts = PgOvertimeFlowFacts;
            let foreign_actor = actor("other-co");
            let actor = actor("company");

            // Draft route (appointed HR seat): department step from
            // the landed department port, then the appointed HR tail.
            let draft = facts
                .overtime_route_steps(
                    &mut transaction,
                    &actor,
                    "company",
                    "requester-user",
                    &[],
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(draft.blocked_reason, None);
            assert_eq!(draft.steps.len(), 2);
            assert_eq!(draft.steps[0].user_id, "head-user");
            assert_eq!(draft.steps[0].stage.as_deref(), Some("department_approval"));
            let hr = &draft.steps[1];
            assert_eq!(hr.user_id, "hr-user");
            assert_eq!(hr.authority, "hr_admin");
            assert_eq!(hr.stage.as_deref(), Some("hr_approval"));
            assert_eq!(
                hr.snapshot.clone().unwrap(),
                json!({"appointmentKind": "hr", "appointedPersonId": "p-hr"})
            );

            // No appointed seat: legacy eligible hr_admin tail, with
            // a null appointed person in the snapshot.
            sqlx::raw_sql("DELETE FROM authority_seats WHERE company_id='company' AND kind='hr'")
                .execute(&mut *transaction)
                .await
                .unwrap();
            let legacy = facts
                .overtime_route_steps(
                    &mut transaction,
                    &actor,
                    "company",
                    "requester-user",
                    &[],
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(legacy.blocked_reason, None);
            assert_eq!(legacy.steps.len(), 2);
            assert_eq!(legacy.steps[1].user_id, "hr-user");
            assert_eq!(
                legacy.steps[1].snapshot.clone().unwrap(),
                json!({"appointmentKind": "hr", "appointedPersonId": null})
            );

            // Pending pool: saved approver identity-expanded (the
            // head person carries an alias member row).
            let pool0 = facts
                .overtime_pool_candidates(&mut transaction, &actor, "ot-pending", 0, now())
                .await
                .unwrap();
            assert_eq!(pool0.first().map(String::as_str), Some("head-user"));
            assert!(pool0.contains(&"alias-user".to_owned()));
            assert_eq!(pool0.len(), 2);
            assert_eq!(
                facts
                    .overtime_pool_candidates(&mut transaction, &actor, "ot-pending", 1, now())
                    .await
                    .unwrap(),
                vec!["hr-user".to_owned()]
            );
            assert!(
                facts
                    .overtime_pool_candidates(&mut transaction, &actor, "ot-pending", 99, now())
                    .await
                    .unwrap()
                    .is_empty()
            );

            // Absent overtime parity: no instance reads empty (the
            // overtime read itself 404s at the owner boundary);
            // a foreign-company actor reads no instance either.
            assert!(
                facts
                    .overtime_pool_candidates(&mut transaction, &actor, "ot-absent", 0, now())
                    .await
                    .unwrap()
                    .is_empty()
            );
            assert!(
                facts
                    .overtime_pool_candidates(&mut transaction, &actor, "ot-draft", 0, now())
                    .await
                    .unwrap()
                    .is_empty()
            );
            assert!(
                facts
                    .overtime_pool_candidates(
                        &mut transaction,
                        &foreign_actor,
                        "ot-pending",
                        0,
                        now()
                    )
                    .await
                    .unwrap()
                    .is_empty()
            );

            // Absent route owner: the department port's retained
            // STAFF_LINK_REQUIRED propagates (never a blocked fact).
            let error = facts
                .overtime_route_steps(
                    &mut transaction,
                    &actor,
                    "company",
                    "ghost-user",
                    &[],
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Conflict);
                    assert_eq!(error.code, "STAFF_LINK_REQUIRED");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn submit_authorization_over_fetched_route() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let facts = PgOvertimeFlowFacts;
            let actor = actor("company");
            let route = facts
                .overtime_route_steps(
                    &mut transaction,
                    &actor,
                    "company",
                    "requester-user",
                    &[],
                    now(),
                )
                .await
                .unwrap();

            // Advance draft owned by the actor: department-filtered
            // authorization over the verbatim fetched route.
            let verdict = ready(facts.submit_decision(
                &actor,
                "advance",
                &submit_row("advance", "draft"),
                "e-req",
                &route,
                &[],
            ));
            assert!(verdict.authorization);
            assert_eq!(verdict.phase, "start");
            assert_eq!(verdict.steps.len(), 1);
            assert_eq!(verdict.steps[0].user_id, "head-user");

            // Blocked route fact (empty steps): its reason rides the
            // preview blockers and denies the submit.
            sqlx::raw_sql("DELETE FROM authority_seats WHERE company_id='company' AND kind='hr' AND person_id='p-hr'; DELETE FROM assignments WHERE user_id='hr-user'")
                .execute(&mut *transaction)
                .await
                .unwrap();
            let blocked_route = facts
                .overtime_route_steps(
                    &mut transaction,
                    &actor,
                    "company",
                    "requester-user",
                    &[],
                    now(),
                )
                .await
                .unwrap();
            let blockers = blocked_route
                .blocked_reason
                .clone()
                .into_iter()
                .collect::<Vec<_>>();
            let decision = facts.submit_decision(
                &actor,
                "advance",
                &submit_row("advance", "draft"),
                "e-req",
                &blocked_route,
                &blockers,
            );
            assert_eq!(
                decision,
                OvertimeSubmitDecision::Blocked(vec![
                    "Appoint an independent HR reviewer for this request.".to_owned(),
                ])
            );

            transaction.rollback().await.unwrap();
        })
        .await;
    }

    fn preview_staff() -> OvertimePreviewStaffFacts {
        OvertimePreviewStaffFacts {
            engagement_id: "e-req".into(),
            worker_type: "employee".into(),
            start_date: "2000-01-01".into(),
            end_date: None,
        }
    }

    fn preview_input() -> OvertimePreviewInput {
        OvertimePreviewInput {
            mode: "advance".into(),
            start_local: "2026-02-01T09:00".into(),
            end_local: "2026-02-01T11:00".into(),
            timezone: "UTC".into(),
            break_minutes: 0,
            reason: "Reason".into(),
            late_explanation: String::new(),
            roster_shift_id: None,
        }
    }

    #[tokio::test]
    async fn preview_blockers_order_and_clean_pass() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let facts = PgOvertimeFlowFacts;
            let actor = actor("company");
            let staff = preview_staff();
            let input = preview_input();

            // Clean advance preview: no blockers, reviewers labeled
            // from the fetched route in order.
            let outcome = facts
                .overtime_preview(&mut transaction, &actor, &staff, &input, false, None, now())
                .await
                .unwrap();
            assert!(outcome.blockers.is_empty(), "{:?}", outcome.blockers);
            assert!(outcome.can_submit);
            assert_eq!(outcome.minutes, 120);
            assert_eq!(outcome.route.steps.len(), 2);
            assert_eq!(outcome.reviewers.len(), 2);
            assert_eq!(outcome.reviewers[0].stage_label, "Reporting manager");
            assert_eq!(outcome.reviewers[0].name, "Head User");
            assert_eq!(outcome.reviewers[1].stage_label, "Independent HR approval");
            assert_eq!(outcome.reviewers[1].name, "HR User");

            // Overlapping submitted request (2026-02-01T10:00Z).
            sqlx::raw_sql(
                "INSERT INTO overtime_requests(id,company_id,engagement_id,person_id,branch_id,department_id,created_by,mode,state,timezone,start_local,end_local,starts_at,ends_at,break_minutes,minutes,reason,version,created_at,updated_at) VALUES \
                 ('ot-overlap','company','e-req','p-req','branch-1','dept-a','requester-user','advance','pending_verification','UTC','2026-02-01T10:00','2026-02-01T12:00',1769940000000,1769947200000,0,120,'Reason',1,1,1)",
            )
            .execute(&mut *transaction)
            .await
            .unwrap();
            let outcome = facts
                .overtime_preview(&mut transaction, &actor, &staff, &input, false, None, now())
                .await
                .unwrap();
            assert_eq!(
                outcome.blockers,
                ["Another overtime request overlaps this interval."]
            );
            assert!(!outcome.can_submit);

            // Excluding the overlapping row itself clears it.
            let outcome = facts
                .overtime_preview(
                    &mut transaction,
                    &actor,
                    &staff,
                    &input,
                    false,
                    Some("ot-overlap"),
                    now(),
                )
                .await
                .unwrap();
            assert!(outcome.blockers.is_empty(), "{:?}", outcome.blockers);

            // Roster shift that is not a published assigned shift
            // blocks after overlap.
            let mut with_roster = preview_input();
            with_roster.roster_shift_id = Some("missing-shift".into());
            let outcome = facts
                .overtime_preview(
                    &mut transaction,
                    &actor,
                    &staff,
                    &with_roster,
                    false,
                    None,
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                outcome.blockers,
                [
                    "Another overtime request overlaps this interval.",
                    "The roster reference must be one of your published assigned shifts.",
                ]
            );

            // Eligibility denial first, route blocked reason second
            // (setup order), then the preview-stage blockers.
            sqlx::raw_sql(
                "INSERT INTO overtime_eligibility(company_id,engagement_id,eligible,reason,updated_by,updated_at,version) VALUES ('company','e-req',false,'x','system',0,1); \
                 DELETE FROM authority_seats WHERE company_id='company' AND kind='hr'; \
                 DELETE FROM assignments WHERE user_id='hr-user'",
            )
            .execute(&mut *transaction)
            .await
            .unwrap();
            let outcome = facts
                .overtime_preview(
                    &mut transaction,
                    &actor,
                    &staff,
                    &with_roster,
                    false,
                    None,
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                outcome.blockers,
                [
                    "Ask HR to configure explicit overtime eligibility for your engagement in People settings.",
                    "Appoint an independent HR reviewer for this request.",
                    "Another overtime request overlaps this interval.",
                    "The roster reference must be one of your published assigned shifts.",
                ]
            );

            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[test]
    fn decision_next_state_matrix_matches_retained_arms() {
        // Reject arms.
        assert_eq!(
            overtime_decision_next_state("pending_authorization", false, true, None),
            "rejected"
        );
        assert_eq!(
            overtime_decision_next_state("pending_verification", false, true, None),
            "returned"
        );
        assert_eq!(
            overtime_decision_next_state("pending_hr", false, false, None),
            "returned"
        );
        // Authorization arm.
        assert_eq!(
            overtime_decision_next_state("pending_authorization", true, true, None),
            "authorized"
        );
        assert_eq!(
            overtime_decision_next_state(
                "pending_authorization",
                true,
                false,
                Some("department_approval")
            ),
            "pending_authorization"
        );
        // Verification/HR arms.
        assert_eq!(
            overtime_decision_next_state("pending_verification", true, false, Some("hr_approval")),
            "pending_hr"
        );
        assert_eq!(
            overtime_decision_next_state(
                "pending_verification",
                true,
                false,
                Some("department_approval")
            ),
            "pending_verification"
        );
        assert_eq!(
            overtime_decision_next_state("pending_hr", true, true, None),
            "approved"
        );
    }

    #[test]
    fn actuals_decision_gates_and_full_route_verdict() {
        let route = submit_route();

        // Authorized and returned owners pass with the full route.
        for state in ["authorized", "returned"] {
            let verdict = ready(overtime_actuals_decision(
                "requester-user",
                "advance",
                &submit_row("advance", state),
                "e-req",
                &route,
                &[],
            ));
            assert!(!verdict.authorization);
            assert_eq!(verdict.phase, "request");
            assert_eq!(verdict.next_state, "pending_verification");
            assert_eq!(verdict.steps.len(), 2);
        }

        // Draft rows and non-creators are denied before mode checks.
        for (actor_user, row_state) in [("requester-user", "draft"), ("other-user", "authorized")] {
            let error = denied(overtime_actuals_decision(
                actor_user,
                "retrospective",
                &submit_row("advance", row_state),
                "e-other",
                &route,
                &["blocked".into()],
            ));
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "OVERTIME_ACTION");
        }

        // Mode mismatch precedes engagement and blockers.
        let error = denied(overtime_actuals_decision(
            "requester-user",
            "retrospective",
            &submit_row("advance", "authorized"),
            "e-other",
            &route,
            &["blocked".into()],
        ));
        assert_eq!(error.code, "OVERTIME_MODE");

        // Engagement mismatch precedes blockers.
        let error = denied(overtime_actuals_decision(
            "requester-user",
            "advance",
            &submit_row("advance", "authorized"),
            "e-other",
            &route,
            &["blocked".into()],
        ));
        assert_eq!(error.code, "ENGAGEMENT_CHANGED");

        // Blockers ride as the ordered list.
        let decision = overtime_actuals_decision(
            "requester-user",
            "advance",
            &submit_row("advance", "returned"),
            "e-req",
            &route,
            &["The interval must fall within your engagement dates.".into()],
        );
        assert_eq!(
            decision,
            OvertimeSubmitDecision::Blocked(vec![
                "The interval must fall within your engagement dates.".to_owned(),
            ])
        );
    }

    #[test]
    fn submission_open_request_maps_verdict_verbatim() {
        let actor = actor("company");
        let row = submit_row("advance", "draft");
        let route = submit_route();
        let verdict = ready(overtime_submit_decision(
            "requester-user",
            "advance",
            &row,
            "e-req",
            &route,
            &[],
        ));
        let request = overtime_submission_open_request(OvertimeSubmissionOpenInput {
            key: "key-1",
            actor: &actor,
            record_id: "ot-1",
            branch_id: Some("branch-1"),
            department_id: Some("dept-a"),
            row: &row,
            record_version: 3,
            verdict: &verdict,
            now: now(),
        });
        assert_eq!(request.key, "key-1");
        assert_eq!(request.company_id, "company");
        assert_eq!(request.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(request.department_id.as_deref(), Some("dept-a"));
        assert_eq!(request.record_id, "ot-1");
        assert_eq!(request.phase, "start");
        assert_eq!(request.requester_user_id, "requester-user");
        assert_eq!(request.assignee_user_id, None);
        assert_eq!(request.record_version, 3);
        assert_eq!(request.now, NOW);
        assert_eq!(request.steps.len(), 1);
        assert_eq!(request.steps[0].user_id, "head-user");
        assert_eq!(
            request.steps[0].stage.as_deref(),
            Some("department_approval")
        );
        assert_eq!(request.steps[0].snapshot_json, None);
    }

    /// Test-local workflow open-port double: same-key replay returns
    /// the existing instance; a scripted phase fails with the
    /// workflow idempotency-conflict outcome. Records the planned
    /// snapshot visible at call time to prove open-before-snapshot
    /// ordering.
    #[derive(Default)]
    struct FakeOpenPort {
        calls: std::sync::Mutex<Vec<OvertimeSubmissionOpenRequest>>,
        planned_at_call: std::sync::Mutex<Vec<Option<String>>>,
        fail_phase: Option<String>,
    }

    impl OvertimeApprovalOpenPort for FakeOpenPort {
        fn open_submission<'a>(
            &'a self,
            connection: &'a mut PgConnection,
            request: &'a OvertimeSubmissionOpenRequest,
        ) -> PgWorkFuture<'a, String, BusinessError> {
            Box::pin(async move {
                self.calls.lock().unwrap().push(request.clone());
                let planned: Option<String> = sqlx::query_scalar(
                    "SELECT planned_snapshot::text FROM overtime_requests WHERE id=$1",
                )
                .bind(&request.record_id)
                .fetch_optional(&mut *connection)
                .await?
                .flatten();
                self.planned_at_call.lock().unwrap().push(planned);
                if self.fail_phase.as_deref() == Some(request.phase.as_str()) {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "IDEMPOTENCY_CONFLICT",
                        "This command key was already used for a different approval decision.",
                    )
                    .into());
                }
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
                    "UPDATE approval_instances SET state='superseded',version=version+1,updated_at=$1 WHERE record_type='overtime' AND record_id=$2 AND company_id=$3 AND state IN ('pending','blocked')",
                )
                .bind(request.now)
                .bind(&request.record_id)
                .bind(&request.company_id)
                .execute(&mut *connection)
                .await?;
                let cycle: i64 = sqlx::query_scalar(
                    "SELECT COALESCE(MAX(cycle),0)+1 FROM approval_instances WHERE record_type='overtime' AND record_id=$1 AND phase=$2",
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
                    "INSERT INTO approval_instances(id,company_id,branch_id,department_id,record_type,record_id,phase,cycle,requester_user_id,assignee_user_id,state,current_step,version,created_at,updated_at) VALUES($1,$2,$3,$4,'overtime',$5,$6,$11,$7,$8,$9,0,1,$10,$10)",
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
    async fn open_submission_start_request_replay_and_conflict() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let facts = PgOvertimeFlowFacts;
            let actor = actor("company");
            let route = facts
                .overtime_route_steps(
                    &mut transaction,
                    &actor,
                    "company",
                    "requester-user",
                    &[],
                    now(),
                )
                .await
                .unwrap();
            let outcome = facts
                .overtime_preview(
                    &mut transaction,
                    &actor,
                    &preview_staff(),
                    &preview_input(),
                    false,
                    None,
                    now(),
                )
                .await
                .unwrap();
            let port = FakeOpenPort::default();

            // Advance authorization: phase start, department step
            // only, planned snapshot persisted after the open.
            let verdict = ready(facts.submit_decision(
                &actor,
                "advance",
                &submit_row("advance", "draft"),
                "e-req",
                &route,
                &outcome.blockers,
            ));
            let instance_id = facts
                .open_submission_approval(
                    &mut transaction,
                    &port,
                    "key-1",
                    &actor,
                    "ot-draft",
                    Some("branch-1"),
                    Some("dept-a"),
                    &submit_row("advance", "draft"),
                    1,
                    &verdict,
                    &preview_input(),
                    &outcome,
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(instance_id, "approval-key-1");
            assert_eq!(port.planned_at_call.lock().unwrap()[0], None);
            let steps: Vec<(String, Option<String>, Option<String>)> = sqlx::query_as(
                "SELECT approver_user_id,stage,state FROM approval_steps WHERE instance_id=$1 ORDER BY ordinal",
            )
            .bind(&instance_id)
            .fetch_all(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(steps, vec![("head-user".to_owned(), Some("department_approval".to_owned()), Some("pending".to_owned()))]);
            let planned: Value = sqlx::query_scalar(
                "SELECT planned_snapshot FROM overtime_requests WHERE id='ot-draft'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(planned["mode"], "advance");
            assert_eq!(planned["minutes"], 120);
            assert_eq!(planned["hours"].as_f64(), Some(2.0));
            assert_eq!(planned["canSubmit"], true);
            assert_eq!(planned["reason"], "Reason");
            assert_eq!(planned["reviewers"][1]["stage"], "Independent HR approval");

            // Same-key replay: same instance, no duplicate steps.
            let replayed = facts
                .open_submission_approval(
                    &mut transaction,
                    &port,
                    "key-1",
                    &actor,
                    "ot-draft",
                    Some("branch-1"),
                    Some("dept-a"),
                    &submit_row("advance", "draft"),
                    1,
                    &verdict,
                    &preview_input(),
                    &outcome,
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(replayed, instance_id);
            let step_count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM approval_steps WHERE instance_id=$1",
            )
            .bind(&instance_id)
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(step_count, 1);

            // Retrospective: full route under phase request, actuals
            // snapshot written, planned snapshot untouched.
            let retro_verdict = ready(facts.submit_decision(
                &actor,
                "retrospective",
                &submit_row("retrospective", "draft"),
                "e-req",
                &route,
                &[],
            ));
            let retro_id = facts
                .open_submission_approval(
                    &mut transaction,
                    &port,
                    "key-2",
                    &actor,
                    "ot-draft",
                    Some("branch-1"),
                    Some("dept-a"),
                    &submit_row("retrospective", "draft"),
                    2,
                    &retro_verdict,
                    &preview_input(),
                    &outcome,
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(retro_id, "approval-key-2");
            let phases: Vec<String> = sqlx::query_scalar(
                "SELECT phase FROM approval_instances WHERE id=$1",
            )
            .bind(&retro_id)
            .fetch_all(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(phases, ["request"]);
            let (planned_after, actuals_after): (Value, Value) = sqlx::query_as(
                "SELECT planned_snapshot,actuals_snapshot FROM overtime_requests WHERE id='ot-draft'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(planned_after, planned);
            assert_eq!(actuals_after["mode"], "advance");

            // Port conflict propagates before any snapshot write.
            let failing = FakeOpenPort {
                fail_phase: Some("start".into()),
                ..Default::default()
            };
            let error = facts
                .open_submission_approval(
                    &mut transaction,
                    &failing,
                    "key-3",
                    &actor,
                    "ot-draft",
                    Some("branch-1"),
                    Some("dept-a"),
                    &submit_row("advance", "draft"),
                    3,
                    &verdict,
                    &preview_input(),
                    &outcome,
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Conflict);
                    assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            let planned_final: Value = sqlx::query_scalar(
                "SELECT planned_snapshot FROM overtime_requests WHERE id='ot-draft'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(planned_final, planned);

            transaction.rollback().await.unwrap();
        })
        .await;
    }

    fn decision_row(state: &str, actuals: bool) -> OvertimeDecisionRowFacts {
        OvertimeDecisionRowFacts {
            state: state.into(),
            version: 1,
            engagement_id: "e-req".into(),
            start_local: "2026-02-01T09:00".into(),
            end_local: "2026-02-01T11:00".into(),
            ends_at: 1000,
            minutes: 120,
            timezone: "UTC".into(),
            actuals_snapshot_present: actuals,
        }
    }

    /// Scripted workflow prepare double: writes the decision/step/
    /// instance transition from its scripted outcome (the real
    /// binding is the workflow `prepare_owner_decision` port).
    struct FakePreparePort {
        outcome: OvertimePrepareOutcome,
        fail: Option<BusinessError>,
    }

    impl OvertimeApprovalPreparePort for FakePreparePort {
        fn prepare_decision<'a>(
            &'a self,
            connection: &'a mut PgConnection,
            request: &'a OvertimePrepareRequest,
        ) -> PgWorkFuture<'a, OvertimePrepareOutcome, BusinessError> {
            Box::pin(async move {
                if let Some(error) = &self.fail {
                    return Err(error.clone().into());
                }
                let instance: (String, i64, String) = sqlx::query_as(
                    "SELECT id,current_step,phase FROM approval_instances WHERE record_type='overtime' AND record_id=$1 AND company_id=$2 ORDER BY insertion_order DESC LIMIT 1",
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
                sqlx::query(
                    "UPDATE approval_steps SET state=$1,approver_user_id=$2 WHERE instance_id=$3 AND ordinal=$4",
                )
                .bind(step_state)
                .bind(&request.user_id)
                .bind(&instance.0)
                .bind(instance.1)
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

    struct FakeClosePort;

    impl OvertimeApprovalClosePort for FakeClosePort {
        fn close_approvals<'a>(
            &'a self,
            connection: &'a mut PgConnection,
            request: &'a OvertimeCloseRequest,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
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
                    "UPDATE approval_instances SET state='superseded',version=version+1,updated_at=$1 WHERE record_type='overtime' AND record_id=$2 AND company_id=$3 AND state IN ('pending','blocked','approved')",
                )
                .bind(request.now)
                .bind(&request.record_id)
                .bind(&request.company_id)
                .execute(&mut *connection)
                .await?;
                sqlx::query(
                    "INSERT INTO approval_decisions(id,instance_id,action,actor_user_id,reason,reviewed_version,command_id,created_at) SELECT $1||'-'||id,id,'cancel',$2,$3,$4,$1,$5 FROM approval_instances WHERE record_type='overtime' AND record_id=$6 AND company_id=$7 ON CONFLICT (id) DO NOTHING",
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
    async fn decision_chain_and_withdraw_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let facts = PgOvertimeFlowFacts;
            let actor = actor("company");

            // Second record/instance for the verify->approve chain.
            sqlx::raw_sql(
                "INSERT INTO overtime_requests(id,company_id,engagement_id,person_id,branch_id,department_id,created_by,mode,state,timezone,start_local,end_local,starts_at,ends_at,break_minutes,minutes,reason,version,created_at,updated_at) VALUES \
                 ('ot-verify','company','e-req','p-req','branch-1','dept-a','requester-user','retrospective','pending_verification','UTC','2026-02-01T09:00','2026-02-01T11:00',1000,2000,0,120,'Reason',1,1,1); \
                 INSERT INTO approval_instances(id,company_id,record_type,record_id,phase,cycle,requester_user_id,state,current_step,created_at,updated_at) VALUES \
                 ('inst-ot-verify','company','overtime','ot-verify','request',1,'requester-user','pending',0,1,1); \
                 INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state,stage) VALUES \
                 ('step-otv1','inst-ot-verify',0,'head-user','department','pending','department_approval'),\
                 ('step-otv2','inst-ot-verify',1,'hr-user','hr_admin','pending','hr_approval')",
            )
            .execute(&mut *transaction)
            .await
            .unwrap();

            // Authorize (final from pending_authorization).
            let authorize = FakePreparePort {
                outcome: OvertimePrepareOutcome {
                    final_decision: true,
                    next_stage: None,
                    phase: "start".into(),
                },
                fail: None,
            };
            let applied = facts
                .apply_overtime_decision(
                    &mut transaction,
                    &authorize,
                    &actor,
                    "dec-1",
                    "ot-pending",
                    &decision_row("pending_authorization", false),
                    true,
                    "ok",
                    false,
                    false,
                    "{}",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(applied.next_state, "authorized");
            let (state, version, note): (String, i64, String) = sqlx::query_as(
                "SELECT state,version::bigint,decision_note FROM overtime_requests WHERE id='ot-pending'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!((state.as_str(), version, note.as_str()), ("authorized", 2, "ok"));

            // Verify (non-final, HR next) -> pending_hr.
            let verify = FakePreparePort {
                outcome: OvertimePrepareOutcome {
                    final_decision: false,
                    next_stage: Some("hr_approval".into()),
                    phase: "request".into(),
                },
                fail: None,
            };
            let applied = facts
                .apply_overtime_decision(
                    &mut transaction,
                    &verify,
                    &actor,
                    "dec-2",
                    "ot-verify",
                    &decision_row("pending_verification", true),
                    true,
                    "",
                    false,
                    false,
                    "{}",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(applied.next_state, "pending_hr");

            // Approve finals gate: no actuals snapshot -> review denial.
            let approve_final = FakePreparePort {
                outcome: OvertimePrepareOutcome {
                    final_decision: true,
                    next_stage: None,
                    phase: "request".into(),
                },
                fail: None,
            };
            let error = facts
                .apply_overtime_decision(
                    &mut transaction,
                    &approve_final,
                    &actor,
                    "dec-3",
                    "ot-verify",
                    &decision_row("pending_hr", false),
                    true,
                    "",
                    false,
                    false,
                    "{}",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Conflict);
                    assert_eq!(error.code, "OVERTIME_REVIEW");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // Approve final with actuals: approved + handoff row.
            let applied = facts
                .apply_overtime_decision(
                    &mut transaction,
                    &approve_final,
                    &actor,
                    "dec-4",
                    "ot-verify",
                    &decision_row("pending_hr", true),
                    true,
                    "",
                    false,
                    false,
                    "{}",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(applied.next_state, "approved");
            let handoff: (String, i64, String, i64) = sqlx::query_as(
                "SELECT id,request_version::bigint,work_date::text,minutes::bigint FROM overtime_payroll_handoffs WHERE request_id='ot-verify'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(
                handoff,
                (
                    "handoff-ot-verify".to_owned(),
                    2,
                    "2026-02-01".to_owned(),
                    120
                )
            );

            // Stale decision: port denial propagates, row untouched.
            let stale = FakePreparePort {
                outcome: OvertimePrepareOutcome {
                    final_decision: true,
                    next_stage: None,
                    phase: "start".into(),
                },
                fail: Some(BusinessError::new(
                    FailureKind::Conflict,
                    "TASK_APPROVAL_CHANGED",
                    "The task approval changed; reload before deciding.",
                )),
            };
            let error = facts
                .apply_overtime_decision(
                    &mut transaction,
                    &stale,
                    &actor,
                    "dec-5",
                    "ot-pending",
                    &decision_row("authorized", false),
                    true,
                    "",
                    false,
                    false,
                    "{}",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "TASK_APPROVAL_CHANGED");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            let state: String = sqlx::query_scalar(
                "SELECT state FROM overtime_requests WHERE id='ot-pending'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(state, "authorized");

            // Withdraw: close supersedes, state -> withdrawn.
            let close = FakeClosePort;
            facts
                .close_overtime_withdrawal(
                    &mut transaction,
                    &close,
                    OvertimeWithdrawalClose {
                        actor: &actor,
                        key: "wd-1",
                        record_id: "ot-pending",
                        row_version: 2,
                        note: "no longer needed",
                        now: now(),
                    },
                )
                .await
                .unwrap();
            let (state, version): (String, i64) = sqlx::query_as(
                "SELECT state,version::bigint FROM overtime_requests WHERE id='ot-pending'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!((state.as_str(), version), ("withdrawn", 3));
            let instance_state: String = sqlx::query_scalar(
                "SELECT state FROM approval_instances WHERE id='inst-ot-1'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(instance_state, "superseded");

            transaction.rollback().await.unwrap();
        })
        .await;
    }

    fn actuals_input() -> OvertimePreviewInput {
        OvertimePreviewInput {
            mode: "advance".into(),
            start_local: "2026-01-10T09:00".into(),
            end_local: "2026-01-10T11:00".into(),
            timezone: "UTC".into(),
            break_minutes: 0,
            reason: "Actual reason".into(),
            late_explanation: String::new(),
            roster_shift_id: None,
        }
    }

    #[tokio::test]
    async fn submit_actuals_authorized_returned_and_denials() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let facts = PgOvertimeFlowFacts;
            let actor = actor("company");
            let port = FakeOpenPort::default();

            // Authorized actuals: details updated, full-route
            // request instance opened, actuals snapshot persisted,
            // planned snapshot untouched, state pending_verification.
            let outcome = facts
                .submit_actuals(
                    &mut transaction,
                    &port,
                    "act-1",
                    &actor,
                    "ot-draft",
                    Some("branch-1"),
                    Some("dept-a"),
                    &submit_row("advance", "authorized"),
                    1,
                    &preview_staff(),
                    &actuals_input(),
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(outcome.next_state, "pending_verification");
            assert_eq!(outcome.instance_id, "approval-act-1");
            assert!(outcome.preview.can_submit);
            let phase: String = sqlx::query_scalar(
                "SELECT phase FROM approval_instances WHERE id='approval-act-1'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(phase, "request");
            let step_count: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM approval_steps WHERE instance_id='approval-act-1'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(step_count, 2);
            let (state, version, reason, actuals, planned): (String, i64, String, Value, Option<Value>) =
                sqlx::query_as(
                    "SELECT state,version::bigint,reason,actuals_snapshot,planned_snapshot FROM overtime_requests WHERE id='ot-draft'",
                )
                .fetch_one(&mut *transaction)
                .await
                .unwrap();
            assert_eq!((state.as_str(), version, reason.as_str()), ("pending_verification", 2, "Actual reason"));
            assert_eq!(actuals["mode"], "advance");
            assert_eq!(actuals["minutes"], 120);
            assert_eq!(actuals["reason"], "Actual reason");
            assert_eq!(planned, None);

            // Wrong state (draft facts): denied before any write.
            let calls_before = port.calls.lock().unwrap().len();
            let error = facts
                .submit_actuals(
                    &mut transaction,
                    &port,
                    "act-2",
                    &actor,
                    "ot-draft",
                    Some("branch-1"),
                    Some("dept-a"),
                    &submit_row("advance", "draft"),
                    2,
                    &preview_staff(),
                    &actuals_input(),
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                OvertimeActualsError::Tx(PgTransactionError::Business(error)) => {
                    assert_eq!(error.kind, FailureKind::Forbidden);
                    assert_eq!(error.code, "OVERTIME_ACTION");
                }
                other => panic!("expected business denial, got {other:?}"),
            }
            assert_eq!(port.calls.lock().unwrap().len(), calls_before);

            // Blocked preview (missing roster shift): Blocked arm,
            // still no instance or state write.
            let mut blocked_input = actuals_input();
            blocked_input.roster_shift_id = Some("missing-shift".into());
            let error = facts
                .submit_actuals(
                    &mut transaction,
                    &port,
                    "act-3",
                    &actor,
                    "ot-draft",
                    Some("branch-1"),
                    Some("dept-a"),
                    &submit_row("advance", "returned"),
                    2,
                    &preview_staff(),
                    &blocked_input,
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                OvertimeActualsError::Blocked(blockers) => assert_eq!(
                    blockers,
                    ["The roster reference must be one of your published assigned shifts."]
                ),
                other => panic!("expected Blocked, got {other:?}"),
            }
            assert_eq!(port.calls.lock().unwrap().len(), calls_before);

            // Returned actuals pass again at the next version.
            let outcome = facts
                .submit_actuals(
                    &mut transaction,
                    &port,
                    "act-4",
                    &actor,
                    "ot-draft",
                    Some("branch-1"),
                    Some("dept-a"),
                    &submit_row("advance", "returned"),
                    2,
                    &preview_staff(),
                    &actuals_input(),
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(outcome.instance_id, "approval-act-4");
            let version: i64 = sqlx::query_scalar(
                "SELECT version::bigint FROM overtime_requests WHERE id='ot-draft'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(version, 3);

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
