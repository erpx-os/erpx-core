//! Generic flow-assign executor: Rust port of the retained TS
//! `assignFlowPrimary` (`application/flow-routing.ts:610-666`) plus its
//! `nativeWorkflowCommit` ledger family (`adapters/native-workflow-commit.ts`).
//!
//! Order, codes and messages mirror TS exactly:
//! production feature gate (record refused, per-kind module owner asserted)
//! → command replay → `companyAuthority` → expense-authority snapshot read
//! → flow resolve → version check → historical-step lock → candidate check
//! → record scope → saved-route merge (journal parent `stock_gl` link)
//! → commit family (feature/authority/snapshot guards, route statements,
//! document-version guard, route/default/event writes, notification,
//! receipt/authority/audit/outbox) on the caller's transaction.
//!
//! Owner-split ports stay behind [`FlowAssignPorts`] for composition to
//! bind: production-module assert + feature guards (PMS), commit context
//! guards (Identity work-context/IAM/assignment), company-authority guard
//! (Identity), expense-authority snapshot guard (People Payroll) and the
//! assignee notification (Operations/Collaboration). Their defaults fail
//! loud; the journal-parent and administrator-name reads execute the
//! owners' registered SQL mirrored below. Per-kind purchase wrappers
//! (`withExpenseFlowAssignment` and siblings) stay composition-side,
//! exactly as in the retained TS adapter dispatch.
use crate::adapters::flow_resolution::{PgCombinedFlowResolver, PgCompanyAuthority};
use crate::adapters::native_command::NativeStatement;
use crate::application::flow_resolution::{
    CommerceFlowPurchaseGuard, CommerceOrderFlowFactsPort, CompanyAuthorityReader,
    ExpenseFlowFactsPort, ExpenseFlowGuard, InventoryFlowPurchaseGuard, InvoiceFlowFactsPort,
    InvoiceFlowGuard, JournalFlowGuard, MarkedCountAuthorityPort, RequestFlowFactsPort,
    WorkforceFlowPurchaseGuard,
};
use crate::domain::command_json::{JsonString, OrderedJson};
use crate::domain::flow_http::{AssignFlowInput, parse_flow_kind};
use crate::domain::flow_resolution::{FlowResolutionActor, OrderFlowStepFact};
use crate::domain::flow_work::{EnrichedFlowFact, FlowViewFacts};
use crate::domain::routing_attention::FlowKind;
use crate::domain::workflow_wave3;
use erpx_platform_runtime_server::public::postgres::{
    PersistenceError, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// `flow.assign` operation bound into every ledger row.
pub const FLOW_ASSIGN_OPERATION: &str = "flow.assign";

fn feature_soon() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FEATURE_COMING_SOON",
        "This workflow needs a separate pilot release",
    )
}
fn admin_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FLOW_ADMIN_REQUIRED",
        "A company administrator must assign workflow responsibilities.",
    )
}
fn version_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "VERSION_CONFLICT",
        "The workflow changed. Refresh before assigning.",
    )
}
fn step_locked() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "FLOW_STEP_LOCKED",
        "Historical steps cannot be reassigned.",
    )
}
fn staff_ineligible() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "FLOW_STAFF_INELIGIBLE",
        "Choose an active eligible staff member for this step.",
    )
}
fn accountant_ineligible() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "FLOW_STAFF_INELIGIBLE",
        "The accountant must also be eligible for the source order.",
    )
}
fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}
fn key_required() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    )
}
fn flow_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "FLOW_NOT_FOUND",
        "Workflow document not found in this company.",
    )
}
fn port_unbound() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FLOW_ASSIGN_PORT_UNAVAILABLE",
        "The flow assignment port is not bound.",
    )
}
fn invalid_saved() -> Error {
    PersistenceError::new("FLOW_ASSIGN_SAVED_INVALID").into()
}

/// Retained `scopeFor(row)`: company text, branch/department empty→null.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FlowAssignScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Production gate verdict fed to the planner (the executor performs the
/// module assert before replay and stages feature guards after the plan).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AssignProductionGate {
    Off,
    RecordBlocked,
    Owner(&'static str),
}

/// The linked parent order view for a journal assign (retained
/// `resolveFlow(actor, "order", parent.order_id)`).
#[derive(Clone, Copy, Debug)]
pub struct AssignParentView<'a> {
    pub order_id: &'a str,
    pub steps: &'a [OrderFlowStepFact],
    pub route_version: i64,
    pub defaults_revision: i64,
}

/// One executed plan: guard phase, write phase, ledger phase (in retained
/// commit order), the receipt result `{id, version}` and the commit
/// version (`view.recordVersion`, fed to the audit/outbox rows).
#[derive(Clone, Debug)]
pub struct AssignPlan {
    pub guards: Vec<NativeStatement>,
    pub writes: Vec<NativeStatement>,
    pub ledger: Vec<NativeStatement>,
    pub result: Value,
    pub record_version: i64,
}

/// Planner outcome: an exact replay short-circuits every later check
/// (retained order), otherwise a full executable plan.
#[derive(Clone, Debug)]
pub enum AssignOutcome {
    Replay(Value),
    Execute(AssignPlan),
}

/// Every fact the pure planner reads, gathered by the executor in
/// retained read order. Port-staged guard/notification statements ride
/// in the last four fields, already in commit-list position.
#[derive(Clone, Debug)]
pub struct AssignPlanFacts<'a> {
    pub actor: &'a FlowResolutionActor,
    pub input: &'a AssignFlowInput,
    pub key: &'a str,
    pub now: i64,
    pub event_id: &'a str,
    pub production: AssignProductionGate,
    pub prior: Option<&'a Value>,
    pub company_authority: bool,
    pub iam_json: Option<&'a str>,
    pub scope: &'a FlowAssignScope,
    pub steps: &'a [OrderFlowStepFact],
    pub route_version: i64,
    pub record_version: i64,
    pub defaults_revision: i64,
    pub existing_steps_json: Option<&'a str>,
    pub parent: Option<AssignParentView<'a>>,
    pub administrator_name: Option<&'a str>,
    pub feature_guards: Vec<NativeStatement>,
    pub authority_guards: Vec<NativeStatement>,
    pub expense_guards: Vec<NativeStatement>,
    pub notification_statements: Vec<NativeStatement>,
}

fn stmt(kind: &str, values: Vec<Value>) -> NativeStatement {
    NativeStatement {
        kind: kind.to_owned(),
        values,
    }
}

fn text_pair(key: &str, value: &str) -> (String, OrderedJson) {
    (key.to_owned(), OrderedJson::text(value))
}

/// Retained actor authority object fields, in the retained spread order
/// (`sessionId`, `revision`, `assignmentVersion`), present keys only.
fn authority_fields(actor: &FlowResolutionActor) -> Vec<(String, OrderedJson)> {
    let mut fields = Vec::new();
    if actor.has_authority_context {
        if let Some(session_id) = &actor.session_id {
            fields.push(text_pair("sessionId", session_id));
        }
        if let Some(revision) = actor.authority_revision {
            fields.push(("revision".to_owned(), OrderedJson::Number(revision as f64)));
        }
        if let Some(version) = actor.assignment_version {
            fields.push((
                "assignmentVersion".to_owned(),
                OrderedJson::Number(version as f64),
            ));
        }
    }
    fields
}

/// Retained commit `requestHash`: sha256 hex of the ordered fingerprint
/// object `{actor, assignment, role, authority?, company, branch?,
/// department?, operation, recordId, input}` (JSON.stringify omits
/// undefined fields, so absent authority/branch/department keys drop).
pub fn assign_request_hash(
    actor: &FlowResolutionActor,
    kind: FlowKind,
    id: &str,
    input: &AssignFlowInput,
) -> Result<String, Error> {
    let mut fields = vec![
        text_pair("actor", &actor.user_id),
        text_pair("assignment", &actor.assignment_id),
        text_pair("role", &actor.role),
    ];
    if actor.has_authority_context {
        fields.push((
            "authority".to_owned(),
            OrderedJson::object(authority_fields(actor)),
        ));
    }
    fields.push(text_pair("company", &actor.company_id));
    if let Some(branch_id) = &actor.branch_id {
        fields.push(text_pair("branch", branch_id));
    }
    if let Some(department_id) = &actor.department_id {
        fields.push(text_pair("department", department_id));
    }
    fields.push(text_pair("operation", FLOW_ASSIGN_OPERATION));
    fields.push(text_pair("recordId", id));
    fields.push((
        "input".to_owned(),
        OrderedJson::object(vec![
            text_pair("kind", kind.as_str()),
            text_pair("stepKey", &input.step_key),
            text_pair("userId", &input.user_id),
            (
                "expectedVersion".to_owned(),
                OrderedJson::Number(input.expected_version as f64),
            ),
            (
                "recordVersion".to_owned(),
                OrderedJson::Number(input.record_version as f64),
            ),
            text_pair("reason", &input.reason),
            (
                "saveDefault".to_owned(),
                OrderedJson::Bool(input.save_default),
            ),
        ]),
    ));
    let preimage = OrderedJson::object(fields)
        .encode()
        .map_err(|_| PersistenceError::new("FLOW_ASSIGN_HASH_INVALID"))?;
    Ok(hex::encode(Sha256::digest(preimage.as_bytes())))
}

fn saved_entry(
    primary_user_id: Option<&str>,
    team_name: &str,
    default_revision: i64,
) -> OrderedJson {
    OrderedJson::object(vec![
        (
            "primaryUserId".to_owned(),
            primary_user_id.map_or(OrderedJson::Null, OrderedJson::text),
        ),
        text_pair("teamName", team_name),
        (
            "defaultRevision".to_owned(),
            OrderedJson::Number(default_revision as f64),
        ),
    ])
}

/// Retained fresh saved map (`Object.fromEntries(view.steps.map(...))`)
/// at the given default revision (0 for the assign merge default, the
/// view defaults revision for the route-insert statement).
fn fresh_saved(steps: &[OrderFlowStepFact], default_revision: i64) -> OrderedJson {
    OrderedJson::object(
        steps
            .iter()
            .map(|step| {
                (
                    step.key.clone(),
                    saved_entry(
                        step.primary_user_id.as_deref(),
                        &step.team_name,
                        default_revision,
                    ),
                )
            })
            .collect(),
    )
}

/// Retained assign merge: existing parsed `steps_json` or the fresh map,
/// then `{...saved[step.key], primaryUserId, teamName}` at the assigned
/// step (overwritten keys keep position, new keys append in order).
/// A non-object saved entry spreads as empty, matching the retained
/// object-spread outcome for the reachable shapes.
fn merged_saved(
    facts: &AssignPlanFacts<'_>,
    step_key: &str,
    person: &str,
    team_name: &str,
) -> Result<String, Error> {
    let mut root = match facts.existing_steps_json {
        Some(text) => OrderedJson::parse_internal_projection(text).map_err(|_| invalid_saved())?,
        None => fresh_saved(facts.steps, 0),
    };
    let OrderedJson::Object(entries) = &mut root else {
        return Err(invalid_saved());
    };
    let position = entries
        .iter()
        .position(|(key, _)| key.as_str() == Some(step_key));
    let mut entry = match position {
        Some(index) => std::mem::replace(&mut entries[index].1, OrderedJson::Object(Vec::new())),
        None => OrderedJson::Object(Vec::new()),
    };
    if !matches!(entry, OrderedJson::Object(_)) {
        entry = OrderedJson::Object(Vec::new());
    }
    let OrderedJson::Object(fields) = &mut entry else {
        unreachable!("entry normalized to object above");
    };
    for (key, value) in [
        ("primaryUserId", OrderedJson::text(person)),
        ("teamName", OrderedJson::text(team_name)),
    ] {
        match fields.iter_mut().find(|(k, _)| k.as_str() == Some(key)) {
            Some((_, slot)) => *slot = value,
            None => fields.push((JsonString::Unicode(key.to_owned()), value)),
        }
    }
    match position {
        Some(index) => entries[index].1 = entry,
        None => entries.push((JsonString::Unicode(step_key.to_owned()), entry)),
    }
    root.encode_internal_projection()
        .map_err(|_| invalid_saved())
}

/// Retained `routeStatements(actor, key, view)` split into the commit's
/// guard phase (version guard, or defaults-revision guard) and write
/// phase (route insert staging the fresh saved map at view revision).
struct RouteStatements<'a> {
    company_id: &'a str,
    kind: FlowKind,
    id: &'a str,
    key: &'a str,
    route_version: i64,
    defaults_revision: i64,
    steps: &'a [OrderFlowStepFact],
    now: i64,
}

fn route_statements(
    RouteStatements {
        company_id,
        kind,
        id,
        key,
        route_version,
        defaults_revision,
        steps,
        now,
    }: RouteStatements<'_>,
) -> (Vec<NativeStatement>, Vec<NativeStatement>) {
    if route_version != 0 {
        return (
            vec![stmt(
                workflow_wave3::WF_NATIVE_GUARD_FLOW_ROUTE,
                vec![
                    serde_json::json!(key),
                    serde_json::json!(format!("flow-version-{}", kind.as_str())),
                    serde_json::json!(company_id),
                    serde_json::json!(kind.as_str()),
                    serde_json::json!(id),
                    serde_json::json!(route_version),
                ],
            )],
            Vec::new(),
        );
    }
    let saved = fresh_saved(steps, defaults_revision)
        .encode_internal_projection()
        .unwrap_or_default();
    (
        vec![stmt(
            workflow_wave3::WF_NATIVE_GUARD_FLOW_DEFAULTS,
            vec![
                serde_json::json!(key),
                serde_json::json!(format!("flow-defaults-version-{}", kind.as_str())),
                serde_json::json!(company_id),
                serde_json::json!(defaults_revision),
            ],
        )],
        vec![stmt(
            workflow_wave3::WF_FLOW_STAGEROUTESTATEMENTSEFFECT,
            vec![
                serde_json::json!(company_id),
                serde_json::json!(kind.as_str()),
                serde_json::json!(id),
                serde_json::json!(defaults_revision),
                serde_json::json!(saved),
                serde_json::json!(now),
            ],
        )],
    )
}

fn receipt_authority_text(facts: &AssignPlanFacts<'_>) -> Result<String, Error> {
    let mut fields = vec![
        text_pair("role", &facts.actor.role),
        text_pair("assignmentId", &facts.actor.assignment_id),
    ];
    if let Some(iam_json) = facts.iam_json {
        let iam = OrderedJson::parse_internal_projection(iam_json)
            .map_err(|_| PersistenceError::new("FLOW_ASSIGN_IAM_INVALID"))?;
        fields.push(("iam".to_owned(), iam));
    }
    fields.extend(authority_fields(facts.actor));
    fields.push(text_pair("companyId", &facts.scope.company_id));
    fields.push((
        "branchId".to_owned(),
        facts
            .scope
            .branch_id
            .as_deref()
            .map_or(OrderedJson::Null, OrderedJson::text),
    ));
    fields.push((
        "departmentId".to_owned(),
        facts
            .scope
            .department_id
            .as_deref()
            .map_or(OrderedJson::Null, OrderedJson::text),
    ));
    OrderedJson::object(fields)
        .encode()
        .map_err(|_| Error::from(PersistenceError::new("FLOW_ASSIGN_HASH_INVALID")))
}

fn valid_key(key: &str) -> bool {
    (8..=180).contains(&key.chars().count())
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '.' | '-'))
}

fn receipt_scope_matches(
    operation: Option<&str>,
    actor_id: Option<&str>,
    record_id: Option<&str>,
    authority_json: Option<&str>,
    actor: &FlowResolutionActor,
    id: &str,
) -> bool {
    if operation != Some(FLOW_ASSIGN_OPERATION)
        || actor_id != Some(actor.user_id.as_str())
        || record_id != Some(id)
    {
        return false;
    }
    match authority_json {
        None => false,
        Some(text) => serde_json::from_str::<Value>(text)
            .ok()
            .and_then(|value| {
                value
                    .get("companyId")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .is_some_and(|company_id| company_id == actor.company_id),
    }
}

/// Pure retained `assignFlowPrimary` after its reads: production-record
/// refusal → replay → company authority → version → step lock →
/// candidate → journal-parent eligibility → key admission → statement
/// family + ledger. The executor gathers [`AssignPlanFacts`] in the
/// retained read order and calls this once.
pub fn plan_assign(
    kind: FlowKind,
    id: &str,
    facts: &AssignPlanFacts<'_>,
) -> Result<AssignOutcome, Error> {
    if facts.production == AssignProductionGate::RecordBlocked {
        return Err(feature_soon().into());
    }
    if let Some(prior) = facts.prior {
        return Ok(AssignOutcome::Replay(prior.clone()));
    }
    if !facts.company_authority {
        return Err(admin_required().into());
    }
    let input = facts.input;
    if facts.route_version != input.expected_version || facts.record_version != input.record_version
    {
        return Err(version_conflict().into());
    }
    let step_index = facts
        .steps
        .iter()
        .position(|step| step.key == input.step_key);
    let current_index = facts.steps.iter().position(|step| step.status == "current");
    let (step, _) = match (step_index, current_index) {
        (Some(step_at), Some(current_at)) if step_at >= current_at => {
            (&facts.steps[step_at], step_at)
        }
        _ => return Err(step_locked().into()),
    };
    let person = step
        .candidates
        .iter()
        .find(|candidate| candidate.user_id == input.user_id)
        .ok_or_else(|| Error::Business(staff_ineligible()))?;
    if kind == FlowKind::Journal
        && let Some(parent) = &facts.parent
    {
        let eligible = parent
            .steps
            .iter()
            .find(|parent_step| parent_step.key == "stock_gl")
            .is_some_and(|parent_step| {
                parent_step
                    .candidates
                    .iter()
                    .any(|candidate| candidate.user_id == input.user_id)
            });
        if !eligible {
            return Err(accountant_ineligible().into());
        }
    }
    if !valid_key(facts.key) {
        return Err(key_required().into());
    }
    let saved = merged_saved(facts, &step.key, &person.user_id, &step.team_name)?;
    let company_id = &facts.actor.company_id;
    let (mut guards, mut writes) = route_statements(RouteStatements {
        company_id,
        kind,
        id,
        key: facts.key,
        route_version: facts.route_version,
        defaults_revision: facts.defaults_revision,
        steps: facts.steps,
        now: facts.now,
    });
    let mut staged_guards = facts.feature_guards.clone();
    staged_guards.extend(facts.authority_guards.iter().cloned());
    staged_guards.extend(facts.expense_guards.iter().cloned());
    staged_guards.append(&mut guards);
    if let Some(parent) = &facts.parent {
        let (parent_guards, mut parent_writes) = route_statements(RouteStatements {
            company_id,
            kind: FlowKind::Order,
            id: parent.order_id,
            key: facts.key,
            route_version: parent.route_version,
            defaults_revision: parent.defaults_revision,
            steps: parent.steps,
            now: facts.now,
        });
        staged_guards.extend(parent_guards);
        writes.append(&mut parent_writes);
        writes.push(stmt(
            workflow_wave3::WF_FLOW_STAGEASSIGNFLOWPRIMARYEFFECT,
            vec![
                serde_json::json!(input.user_id),
                serde_json::json!(company_id),
                serde_json::json!(parent.order_id),
            ],
        ));
    }
    staged_guards.push(stmt(
        workflow_wave3::WF_NATIVE_GUARD_FLOW_DOCUMENT,
        vec![
            serde_json::json!(facts.key),
            serde_json::json!("flow-document-version"),
            serde_json::json!(kind.as_str()),
            serde_json::json!(company_id),
            serde_json::json!(id),
            serde_json::json!(facts.record_version),
        ],
    ));
    writes.push(stmt(
        workflow_wave3::WF_FLOW_STAGEASSIGNFLOWPRIMARYEFFECT2,
        vec![
            serde_json::json!(saved),
            serde_json::json!(company_id),
            serde_json::json!(kind.as_str()),
            serde_json::json!(id),
        ],
    ));
    if input.save_default {
        writes.push(stmt(
            workflow_wave3::WF_FLOW_STAGEASSIGNFLOWPRIMARYEFFECT3,
            vec![
                serde_json::json!(company_id),
                serde_json::json!(kind.as_str()),
                serde_json::json!(step.key),
                serde_json::json!(facts.scope.branch_id),
                serde_json::json!(facts.scope.department_id),
                serde_json::json!(person.user_id),
                serde_json::json!(facts.actor.user_id),
                serde_json::json!(input.reason),
                serde_json::json!(facts.now),
            ],
        ));
    }
    let administrator = facts
        .administrator_name
        .filter(|name| !name.is_empty())
        .unwrap_or(&facts.actor.user_id);
    writes.push(stmt(
        workflow_wave3::WF_FLOW_STAGEASSIGNFLOWPRIMARYEFFECT4,
        vec![
            serde_json::json!(facts.event_id),
            serde_json::json!(facts.key),
            serde_json::json!(company_id),
            serde_json::json!(kind.as_str()),
            serde_json::json!(id),
            serde_json::json!(step.key),
            serde_json::json!(facts.actor.user_id),
            serde_json::json!(administrator),
            serde_json::json!(format!("{} → {}", input.reason, person.name)),
            serde_json::json!(facts.record_version),
            serde_json::json!(facts.now),
        ],
    ));
    writes.extend(facts.notification_statements.iter().cloned());
    let result_version = (if facts.route_version == 0 {
        1
    } else {
        facts.route_version
    }) + 1;
    let result_ordered = OrderedJson::object(vec![
        text_pair("id", id),
        (
            "version".to_owned(),
            OrderedJson::Number(result_version as f64),
        ),
    ]);
    let result_text = result_ordered
        .encode()
        .map_err(|_| PersistenceError::new("FLOW_ASSIGN_HASH_INVALID"))?;
    let outbox_text = OrderedJson::object(vec![
        ("ok".to_owned(), OrderedJson::Bool(true)),
        ("rows".to_owned(), OrderedJson::Number(0.0)),
        ("result".to_owned(), result_ordered),
    ])
    .encode()
    .map_err(|_| PersistenceError::new("FLOW_ASSIGN_HASH_INVALID"))?;
    let request_hash = assign_request_hash(facts.actor, kind, id, input)?;
    let authority_text = receipt_authority_text(facts)?;
    let ledger_version = facts.record_version.max(1);
    let ledger = vec![
        stmt(
            workflow_wave3::COMMAND_RECEIPT,
            vec![
                serde_json::json!(facts.key),
                serde_json::json!(FLOW_ASSIGN_OPERATION),
                serde_json::json!(facts.actor.user_id),
                serde_json::json!(request_hash),
                serde_json::json!(id),
                serde_json::json!(result_text),
                serde_json::json!(facts.now),
                serde_json::json!(authority_text),
            ],
        ),
        stmt(
            workflow_wave3::COMMAND_AUTHORITY,
            vec![
                serde_json::json!(facts.actor.assignment_id),
                serde_json::json!(facts.key),
            ],
        ),
        stmt(
            workflow_wave3::COMMAND_AUDIT,
            vec![
                serde_json::json!(format!("wf-native-audit-{}", facts.key)),
                serde_json::json!(facts.key),
                serde_json::json!(facts.actor.user_id),
                serde_json::json!(facts.actor.assignment_id),
                serde_json::json!(FLOW_ASSIGN_OPERATION),
                serde_json::json!("flow"),
                serde_json::json!(id),
                serde_json::json!(ledger_version),
                serde_json::json!(FLOW_ASSIGN_OPERATION),
                serde_json::json!(facts.now),
                serde_json::json!(facts.key),
            ],
        ),
        stmt(
            workflow_wave3::COMMAND_OUTBOX,
            vec![
                serde_json::json!(format!("wf-native-outbox-{}", facts.key)),
                serde_json::json!(facts.key),
                serde_json::json!(FLOW_ASSIGN_OPERATION),
                serde_json::json!("flow"),
                serde_json::json!(id),
                serde_json::json!(ledger_version),
                serde_json::json!(outbox_text),
                serde_json::json!(facts.now),
            ],
        ),
    ];
    Ok(AssignOutcome::Execute(AssignPlan {
        guards: staged_guards,
        writes,
        ledger,
        result: serde_json::json!({"id": id, "version": result_version}),
        record_version: facts.record_version,
    }))
}

/// Kind-string entry to [`plan_assign`]: an unknown kind refuses
/// `422 VALIDATION_FAILED` before every other check (retained route
/// parse), exactly like [`parse_flow_kind`].
pub fn plan_assign_request(
    kind: &str,
    id: &str,
    facts: &AssignPlanFacts<'_>,
) -> Result<AssignOutcome, Error> {
    let kind = parse_flow_kind(kind).map_err(Error::Business)?;
    plan_assign(kind, id, facts)
}

/// Composition-bound owner ports for the generic assign. Guard and
/// notification methods return statement specs in workflow wave3 kinds
/// (the executor plans every spec through `workflow_wave3::plan` before
/// execution). Defaults fail loud so an unbound executor refuses rather
/// than silently dropping a retained guard; the two reads with
/// workflow-mirrorable SQL execute their owners' registered forms.
pub trait FlowAssignPorts: Send + Sync {
    fn assert_production_module<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
        _owner: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(Error::Business(port_unbound())) })
    }
    fn production_feature_guards<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _key: &'a str,
        _company_id: &'a str,
        _owner: &'a str,
    ) -> PgWorkFuture<'a, Vec<NativeStatement>, BusinessError> {
        Box::pin(async move { Err(Error::Business(port_unbound())) })
    }
    /// Retained commit work-context/IAM/assignment guards, staged ahead
    /// of every assign guard inside the commit family.
    fn context_guards<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a FlowResolutionActor,
        _key: &'a str,
    ) -> PgWorkFuture<'a, Vec<NativeStatement>, BusinessError> {
        Box::pin(async move { Err(Error::Business(port_unbound())) })
    }
    /// Retained `authorityGuard(key, actor)` (`company-authority`).
    fn authority_guard<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a FlowResolutionActor,
        _key: &'a str,
        _now: i64,
    ) -> PgWorkFuture<'a, Vec<NativeStatement>, BusinessError> {
        Box::pin(async move { Err(Error::Business(port_unbound())) })
    }
    /// Retained `expenseAuthoritySnapshot(companyId).guard(key,
    /// "flow-authority")`: the port takes the snapshot read, then
    /// stages its guard for the commit batch.
    fn expense_authority_guard<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
        _key: &'a str,
    ) -> PgWorkFuture<'a, Vec<NativeStatement>, BusinessError> {
        Box::pin(async move { Err(Error::Business(port_unbound())) })
    }
    /// Retained `notification(scope, userId, kind, id, recordVersion,
    /// message)`: stages the assignee notification write.
    #[allow(clippy::too_many_arguments)]
    fn notification_statement<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _scope: &'a FlowAssignScope,
        _user_id: &'a str,
        _kind: FlowKind,
        _id: &'a str,
        _record_version: i64,
        _message: &'a str,
        _notification_id: &'a str,
        _now: i64,
    ) -> PgWorkFuture<'a, Vec<NativeStatement>, BusinessError> {
        Box::pin(async move { Err(Error::Business(port_unbound())) })
    }
    /// Encoded retained `actor.iam` JSON text for the receipt authority
    /// object; `None` omits the key (JSON.stringify drops undefined).
    fn receipt_iam(&self, _actor: &FlowResolutionActor) -> Option<String> {
        None
    }
    /// Commerce `commerce_rd_flow_parent` read (`SQL_FLOW_PARENT`,
    /// `native_commerce_read_sql.rs`), renumbered to `$n` binds.
    fn parent_order_id<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        journal_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<String>, BusinessError> {
        Box::pin(async move {
            const SQL: &str = "SELECT f.order_id FROM commerce_fulfillments f JOIN \
             (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\
             \"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\
             \"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"created_at\",\
             \"updated_at\" FROM finance_journals) j ON j.id=f.journal_id \
             WHERE j.id=$1 AND j.company_id=$2";
            sqlx::query_scalar::<_, String>(SQL)
                .bind(journal_id)
                .bind(company_id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| {
                    Error::Business(BusinessError::new(
                        FailureKind::Unavailable,
                        "FLOW_ASSIGN_PARENT_READ_FAILED",
                        "The journal parent order could not be read.",
                    ))
                })
        })
    }
    /// People Payroll `people_payroll_rd_flow_routing_person_legal_name`
    /// read (`SQL_FLOW_ROUTING_PERSON_LEGAL_NAME`), renumbered to `$n`.
    fn administrator_name<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        user_id: &'a str,
    ) -> PgWorkFuture<'a, Option<String>, BusinessError> {
        Box::pin(async move {
            sqlx::query_scalar::<_, Option<String>>(
                "SELECT legal_name FROM hr_people WHERE company_id=$1 AND user_id=$2 AND merged_into_id IS NULL",
            )
            .bind(company_id)
            .bind(user_id)
            .fetch_optional(&mut *connection)
            .await
            .map(|row| row.flatten())
            .map_err(|_| {
                Error::Business(BusinessError::new(
                    FailureKind::Unavailable,
                    "FLOW_ASSIGN_ADMINISTRATOR_READ_FAILED",
                    "The administrator name could not be read.",
                ))
            })
        })
    }
}

impl FlowAssignPorts for () {}

/// View read the assign executor resolves through: the combined
/// resolver's guard-inclusive view parts (enriched fact, retained
/// steps, scalar view facts), matching `resolve_flow_view`.
pub trait FlowAssignViewPort: Send + Sync {
    fn assign_view<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, (EnrichedFlowFact, Vec<OrderFlowStepFact>, FlowViewFacts), BusinessError>;
}

impl<
    I: InventoryFlowPurchaseGuard,
    W: WorkforceFlowPurchaseGuard,
    J: JournalFlowGuard,
    G: CommerceFlowPurchaseGuard,
    F: CommerceOrderFlowFactsPort,
    V: InvoiceFlowGuard,
    S: InvoiceFlowFactsPort,
    E: ExpenseFlowGuard,
    FE: ExpenseFlowFactsPort,
    RF: RequestFlowFactsPort,
    A: MarkedCountAuthorityPort,
> FlowAssignViewPort for PgCombinedFlowResolver<I, W, J, G, F, V, S, E, FE, RF, A>
{
    fn assign_view<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, (EnrichedFlowFact, Vec<OrderFlowStepFact>, FlowViewFacts), BusinessError>
    {
        Box::pin(async move {
            self.resolve_view_parts(connection, actor, kind, id, now)
                .await
        })
    }
}

/// Render owner `?` placeholders into sqlx's positional `$n` form
/// (same rendering as `adapters::native_command`).
fn render(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut n = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            n += 1;
            out.push('$');
            out.push_str(&n.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

fn bind(
    query: sqlx::query::Query<'_, sqlx::Postgres, sqlx::postgres::PgArguments>,
    value: Value,
) -> Result<sqlx::query::Query<'_, sqlx::Postgres, sqlx::postgres::PgArguments>, Error> {
    use crate::adapters::native_command::{ExactArray, ExactNumber, exact_array, exact_number};
    match value {
        Value::Null => Ok(query.bind(Option::<&str>::None)),
        Value::Bool(flag) => Ok(query.bind(flag)),
        Value::Number(number) => match exact_number(&number) {
            Ok(ExactNumber::Int(integer)) => Ok(query.bind(integer)),
            Ok(ExactNumber::Float(float)) => Ok(query.bind(float)),
            Err(error) => Err(error),
        },
        Value::String(text) => Ok(query.bind(text)),
        Value::Array(items) => match exact_array(&items) {
            Ok(ExactArray::Texts(values)) => Ok(query.bind(values)),
            Ok(ExactArray::Ints(values)) => Ok(query.bind(values)),
            Ok(ExactArray::Floats(values)) => Ok(query.bind(values)),
            Err(error) => Err(error),
        },
        Value::Object(_) => Ok(query.bind(value.to_string())),
    }
}

fn plan_rendered(kind: &str, values: Vec<Value>) -> Result<(String, Vec<Value>), Error> {
    let planned = workflow_wave3::plan(kind, values).map_err(Error::Business)?;
    Ok((render(&planned.sql), planned.values))
}

async fn execute_statement(
    connection: &mut PgConnection,
    statement: &NativeStatement,
) -> Result<u64, Error> {
    let (sql, values) = plan_rendered(&statement.kind, statement.values.clone())?;
    let mut query = sqlx::query(AssertSqlSafe(sql.as_str()));
    for value in &values {
        query = bind(query, value.clone())?;
    }
    Ok(query.execute(&mut *connection).await?.rows_affected())
}

/// Retained commit `finally` assertion cleanup; failures are swallowed
/// exactly like the retained best-effort clear.
async fn clear_assertions(connection: &mut PgConnection, key: &str) {
    if let Ok((sql, values)) = plan_rendered(
        workflow_wave3::WF_NATIVE_COMMAND_ASSERTION_CLEAR,
        vec![serde_json::json!(key)],
    ) {
        let mut query = sqlx::query(AssertSqlSafe(sql.as_str()));
        for value in &values {
            match bind(query, value.clone()) {
                Ok(bound) => query = bound,
                Err(_) => return,
            }
        }
        let _ = query.execute(&mut *connection).await;
    }
}

fn text_of(row: &sqlx::postgres::PgRow, name: &str) -> String {
    row.try_get::<String, _>(name).unwrap_or_default()
}

struct FlowAssignRecord {
    scope: FlowAssignScope,
    order_purchase: bool,
}

/// Retained `flowRecord` read (`workflowRecord` per-kind table) reduced
/// to the assign scope plus the order purchase verdict. A missing row
/// refuses `404 FLOW_NOT_FOUND` exactly like the retained reader.
async fn read_assign_record(
    connection: &mut PgConnection,
    company_id: &str,
    kind: FlowKind,
    id: &str,
) -> Result<FlowAssignRecord, Error> {
    let table = match kind {
        FlowKind::Expense => "finance_expenses",
        FlowKind::Leave => "leave_requests",
        FlowKind::StaffTask => "staff_tasks",
        FlowKind::Request => "employee_requests",
        FlowKind::StockCount => "inventory_counts",
        FlowKind::Transfer => "inventory_transfers",
        FlowKind::Order => "commerce_orders",
        FlowKind::Invoice => "finance_invoices",
        FlowKind::Journal => "finance_journals",
        FlowKind::Payroll => "hr_payroll_runs",
        FlowKind::Record => "workspace_records",
    };
    let document_sql = format!("SELECT * FROM {table} WHERE company_id=$1 AND id=$2");
    let Some(row) = sqlx::query(AssertSqlSafe(document_sql.as_str()))
        .bind(company_id)
        .bind(id)
        .fetch_optional(&mut *connection)
        .await?
    else {
        return Err(flow_not_found().into());
    };
    let optional_text = |name: &str| {
        row.try_get::<Option<String>, _>(name)
            .ok()
            .flatten()
            .filter(|value| !value.is_empty())
    };
    Ok(FlowAssignRecord {
        scope: FlowAssignScope {
            company_id: text_of(&row, "company_id"),
            branch_id: optional_text("branch_id"),
            department_id: optional_text("department_id"),
        },
        order_purchase: kind == FlowKind::Order
            && row
                .try_get::<Option<String>, _>("kind")
                .ok()
                .flatten()
                .as_deref()
                == Some("purchase"),
    })
}

async fn read_existing_steps_json(
    connection: &mut PgConnection,
    company_id: &str,
    kind: FlowKind,
    id: &str,
) -> Result<Option<String>, Error> {
    let (sql, values) = plan_rendered(
        workflow_wave3::WF_NATIVE_FLOW_ROUTES_STEPS_JSON,
        vec![
            serde_json::json!(company_id),
            serde_json::json!(kind.as_str()),
            serde_json::json!(id),
        ],
    )?;
    let mut query = sqlx::query(AssertSqlSafe(sql.as_str()));
    for value in &values {
        query = bind(query, value.clone())?;
    }
    match query.fetch_optional(&mut *connection).await? {
        Some(row) => Ok(Some(
            row.try_get::<String, _>("steps_json")
                .map_err(PgTransactionError::from)?,
        )),
        None => Ok(None),
    }
}

/// Retained production module owner per kind (`assignFlowPrimary`
/// production branch); `order` splits on the purchase verdict.
fn production_owner(kind: FlowKind, order_purchase: bool) -> &'static str {
    match kind {
        FlowKind::Expense | FlowKind::Leave | FlowKind::Payroll => "people_payroll",
        FlowKind::StaffTask | FlowKind::Request => "operations",
        FlowKind::StockCount | FlowKind::Transfer => "inventory",
        FlowKind::Invoice | FlowKind::Journal => "finance",
        FlowKind::Order => {
            if order_purchase {
                "procurement"
            } else {
                "sales"
            }
        }
        FlowKind::Record => "",
    }
}

/// Generic retained `assignFlowPrimary` on the caller's transaction:
/// production gate → replay → company authority → expense snapshot →
/// view resolve → record scope → existing route → journal parent →
/// administrator name → pure plan → port feature/authority/expense
/// guards + notification → commit family (context guards, guards,
/// writes, ledger) → assertion clear.
/// Returns the receipt result `{id, version}` (or the replayed prior).
#[allow(clippy::too_many_arguments)]
pub async fn assign_flow_primary<V: FlowAssignViewPort, P: FlowAssignPorts>(
    connection: &mut PgConnection,
    view_port: &V,
    ports: &P,
    actor: &FlowResolutionActor,
    kind_str: &str,
    id: &str,
    input: &AssignFlowInput,
    key: &str,
    now: TimestampMillis,
    production: bool,
    event_id: &str,
    notification_id: &str,
) -> Result<Value, Error> {
    let kind = parse_flow_kind(kind_str).map_err(Error::Business)?;
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("WORKFLOW_OWNER_TRANSACTION_REQUIRED").into());
    }
    let now_ms = now.get();
    let mut record_cache: Option<FlowAssignRecord> = None;
    let gate = if production && kind == FlowKind::Record {
        AssignProductionGate::RecordBlocked
    } else if production {
        let (owner, record) = if kind == FlowKind::Order {
            let record = read_assign_record(connection, &actor.company_id, kind, id).await?;
            let owner = production_owner(kind, record.order_purchase);
            (owner, Some(record))
        } else {
            (production_owner(kind, false), None)
        };
        ports
            .assert_production_module(connection, &actor.company_id, owner)
            .await?;
        record_cache = record;
        AssignProductionGate::Owner(owner)
    } else {
        AssignProductionGate::Off
    };
    if gate == AssignProductionGate::RecordBlocked {
        return Err(feature_soon().into());
    }
    // Retained replay: an exact receipt returns before authority or
    // resolve; a mismatched key refuses IDEMPOTENCY_CONFLICT.
    let receipt = sqlx::query(
        "SELECT request_hash,result_json,operation,actor_id,record_id,authority_json FROM command_receipts WHERE command_id=$1",
    )
    .bind(key)
    .fetch_optional(&mut *connection)
    .await?;
    if let Some(row) = receipt {
        let stored_hash: String = row.try_get("request_hash")?;
        let stored_operation: Option<String> = row.try_get("operation")?;
        let stored_actor: Option<String> = row.try_get("actor_id")?;
        let stored_record: Option<String> = row.try_get("record_id")?;
        let stored_authority: Option<String> = row.try_get("authority_json")?;
        if stored_hash != assign_request_hash(actor, kind, id, input)?
            || !receipt_scope_matches(
                stored_operation.as_deref(),
                stored_actor.as_deref(),
                stored_record.as_deref(),
                stored_authority.as_deref(),
                actor,
                id,
            )
        {
            return Err(idempotency_conflict().into());
        }
        let result_text: Option<String> = row.try_get("result_json")?;
        let result_text = result_text
            .ok_or_else(|| PersistenceError::new("FLOW_ASSIGN_RECEIPT_INVALID"))?;
        return Ok(serde_json::from_str(&result_text)
            .map_err(|_| PersistenceError::new("FLOW_ASSIGN_RECEIPT_INVALID"))?);
    }
    let company_authority = PgCompanyAuthority
        .company_authority(connection, actor, now)
        .await?;
    let (_fact, steps, view_facts) = view_port
        .assign_view(connection, actor, kind, id, now)
        .await?;
    let record = match record_cache.take() {
        Some(record) => record,
        None => read_assign_record(connection, &actor.company_id, kind, id).await?,
    };
    let existing_steps_json =
        read_existing_steps_json(connection, &actor.company_id, kind, id).await?;
    let mut parent_order_id: Option<String> = None;
    let mut parent_steps: Vec<OrderFlowStepFact> = Vec::new();
    let mut parent_facts: Option<FlowViewFacts> = None;
    let parent_order = if kind == FlowKind::Journal {
        ports
            .parent_order_id(connection, id, &actor.company_id)
            .await?
    } else {
        None
    };
    if let Some(order_id) = parent_order {
        let (_parent_fact, resolved_steps, resolved_view) = view_port
            .assign_view(connection, actor, FlowKind::Order, &order_id, now)
            .await?;
        parent_steps = resolved_steps;
        parent_facts = Some(resolved_view);
        parent_order_id = Some(order_id);
    }
    let administrator_name = ports
        .administrator_name(connection, &actor.company_id, &actor.user_id)
        .await?;
    let iam_json = ports.receipt_iam(actor);
    let parent_view = match (&parent_order_id, &parent_facts) {
        (Some(order_id), Some(resolved)) => Some(AssignParentView {
            order_id,
            steps: &parent_steps,
            route_version: resolved.route_version,
            defaults_revision: resolved.defaults_revision,
        }),
        _ => None,
    };
    let facts = AssignPlanFacts {
        actor,
        input,
        key,
        now: now_ms,
        event_id,
        production: gate,
        prior: None,
        company_authority,
        iam_json: iam_json.as_deref(),
        scope: &record.scope,
        steps: &steps,
        route_version: view_facts.route_version,
        record_version: view_facts.record_version,
        defaults_revision: view_facts.defaults_revision,
        existing_steps_json: existing_steps_json.as_deref(),
        parent: parent_view,
        administrator_name: administrator_name.as_deref(),
        feature_guards: Vec::new(),
        authority_guards: Vec::new(),
        expense_guards: Vec::new(),
        notification_statements: Vec::new(),
    };
    let mut plan = match plan_assign(kind, id, &facts)? {
        AssignOutcome::Execute(plan) => plan,
        AssignOutcome::Replay(prior) => return Ok(prior),
    };
    let feature_guards = match gate {
        AssignProductionGate::Owner(owner) => {
            ports
                .production_feature_guards(connection, key, &actor.company_id, owner)
                .await?
        }
        _ => Vec::new(),
    };
    let authority_guards = ports
        .authority_guard(connection, actor, key, now_ms)
        .await?;
    let expense_guards = ports
        .expense_authority_guard(connection, &actor.company_id, key)
        .await?;
    for (offset, statement) in feature_guards
        .into_iter()
        .chain(authority_guards)
        .chain(expense_guards)
        .enumerate()
    {
        plan.guards.insert(offset, statement);
    }
    let notification_statements = match steps
        .iter()
        .find(|step| step.key == input.step_key)
        .and_then(|step| {
            step.candidates
                .iter()
                .find(|candidate| candidate.user_id == input.user_id)
                .map(|person| (step, person))
        }) {
        Some((step, person)) => {
            let message = format!("{}: assigned to you", step.action);
            ports
                .notification_statement(
                    connection,
                    &record.scope,
                    &person.user_id,
                    kind,
                    id,
                    view_facts.record_version,
                    &message,
                    notification_id,
                    now_ms,
                )
                .await?
        }
        None => Vec::new(),
    };
    plan.writes.extend(notification_statements);
    let context_guards = ports.context_guards(connection, actor, key).await?;
    let mut family_result: Result<(), Error> = Ok(());
    for statement in context_guards
        .iter()
        .chain(plan.guards.iter())
        .chain(plan.writes.iter())
        .chain(plan.ledger.iter())
    {
        if let Err(error) = execute_statement(&mut *connection, statement).await {
            family_result = Err(error);
            break;
        }
    }
    clear_assertions(&mut *connection, key).await;
    family_result?;
    Ok(plan.result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::flow_resolution::FlowCandidateFact;
    use serde_json::json;

    const NOW: i64 = 1_700_000_000_000;

    fn actor() -> FlowResolutionActor {
        FlowResolutionActor {
            user_id: "admin-1".into(),
            company_id: "company-1".into(),
            assignment_id: "assignment-1".into(),
            role: "holding_owner".into(),
            branch_id: None,
            department_id: None,
            has_inventory_read: false,
            has_commerce_read: false,
            has_leave_evidence_read: false,
            has_authority_context: true,
            session_id: Some("sess-1".into()),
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

    fn input() -> AssignFlowInput {
        AssignFlowInput {
            step_key: "submitted".into(),
            user_id: "u2".into(),
            expected_version: 2,
            record_version: 3,
            reason: "Approver left".into(),
            save_default: false,
        }
    }

    fn candidate(user_id: &str, name: &str) -> FlowCandidateFact {
        FlowCandidateFact {
            user_id: user_id.into(),
            name: name.into(),
            team_id: None,
            team_name: "Team".into(),
        }
    }

    fn step(
        key: &str,
        status: &str,
        primary: Option<&str>,
        candidates: Vec<FlowCandidateFact>,
    ) -> OrderFlowStepFact {
        OrderFlowStepFact {
            key: key.into(),
            primary_user_id: primary.map(str::to_owned),
            primary_name: primary.map(|_| "Primary Name".to_owned()),
            blocker: None,
            action: format!("Act {key}"),
            role: "sales_manager".into(),
            allowed_roles: vec!["sales_manager".into()],
            team_name: "Sales".into(),
            candidates,
            status: status.into(),
        }
    }

    fn steps() -> Vec<OrderFlowStepFact> {
        vec![
            step(
                "draft",
                "recorded",
                Some("u1"),
                vec![candidate("u1", "Person One")],
            ),
            step(
                "submitted",
                "current",
                Some("u1"),
                vec![candidate("u1", "Person One"), candidate("u2", "Person Two")],
            ),
            step(
                "confirmed",
                "upcoming",
                None,
                vec![candidate("u3", "Person Three")],
            ),
        ]
    }

    fn scope() -> FlowAssignScope {
        FlowAssignScope {
            company_id: "company-1".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
        }
    }

    fn make_facts<'a>(
        actor: &'a FlowResolutionActor,
        input: &'a AssignFlowInput,
        scope: &'a FlowAssignScope,
        steps: &'a [OrderFlowStepFact],
    ) -> AssignPlanFacts<'a> {
        AssignPlanFacts {
            actor,
            input,
            key: "assign-key-0001",
            now: NOW,
            event_id: "event-1",
            production: AssignProductionGate::Off,
            prior: None,
            company_authority: true,
            iam_json: None,
            scope,
            steps,
            route_version: 2,
            record_version: 3,
            defaults_revision: 5,
            existing_steps_json: None,
            parent: None,
            administrator_name: Some("Admin One"),
            feature_guards: Vec::new(),
            authority_guards: Vec::new(),
            expense_guards: Vec::new(),
            notification_statements: Vec::new(),
        }
    }

    fn business(result: Result<AssignOutcome, Error>) -> BusinessError {
        match result {
            Err(Error::Business(error)) => error,
            Err(Error::Persistence(error)) => panic!("unexpected persistence error: {error:?}"),
            Ok(_) => panic!("expected business refusal"),
        }
    }

    fn execute(result: Result<AssignOutcome, Error>) -> AssignPlan {
        match result {
            Ok(AssignOutcome::Execute(plan)) => plan,
            Ok(AssignOutcome::Replay(value)) => panic!("unexpected replay: {value}"),
            Err(error) => panic!("unexpected error: {error:?}"),
        }
    }

    fn kinds(statements: &[NativeStatement]) -> Vec<&str> {
        statements
            .iter()
            .map(|statement| statement.kind.as_str())
            .collect()
    }

    #[test]
    fn happy_plan_merges_saved_and_stages_family_in_retained_order() {
        let actor = actor();
        let input = input();
        let scope = scope();
        let steps = steps();
        let mut facts = make_facts(&actor, &input, &scope, &steps);
        facts.existing_steps_json = Some(
            r#"{"draft":{"primaryUserId":"u1","teamName":"Sales","defaultRevision":9},"submitted":{"primaryUserId":"u1","teamName":"Sales","defaultRevision":9}}"#,
        );
        facts.authority_guards = vec![stmt("port-authority", vec![json!("k")])];
        facts.expense_guards = vec![stmt("port-expense", vec![json!("k")])];
        facts.notification_statements = vec![stmt("port-notification", vec![json!("k")])];
        let plan = execute(plan_assign(FlowKind::Order, "ord-1", &facts));
        assert_eq!(plan.result, json!({"id": "ord-1", "version": 3}));
        assert_eq!(
            kinds(&plan.guards),
            vec![
                "port-authority",
                "port-expense",
                workflow_wave3::WF_NATIVE_GUARD_FLOW_ROUTE,
                workflow_wave3::WF_NATIVE_GUARD_FLOW_DOCUMENT,
            ]
        );
        assert_eq!(
            plan.guards[2].values,
            vec![
                json!("assign-key-0001"),
                json!("flow-version-order"),
                json!("company-1"),
                json!("order"),
                json!("ord-1"),
                json!(2),
            ]
        );
        assert_eq!(
            kinds(&plan.writes),
            vec![
                workflow_wave3::WF_FLOW_STAGEASSIGNFLOWPRIMARYEFFECT2,
                workflow_wave3::WF_FLOW_STAGEASSIGNFLOWPRIMARYEFFECT4,
                "port-notification",
            ]
        );
        let saved: Value =
            serde_json::from_str(plan.writes[0].values[0].as_str().unwrap()).unwrap();
        assert_eq!(saved["submitted"]["primaryUserId"], json!("u2"));
        assert_eq!(saved["submitted"]["defaultRevision"], json!(9));
        assert_eq!(saved["draft"]["primaryUserId"], json!("u1"));
        assert_eq!(
            plan.writes[1].values,
            vec![
                json!("event-1"),
                json!("assign-key-0001"),
                json!("company-1"),
                json!("order"),
                json!("ord-1"),
                json!("submitted"),
                json!("admin-1"),
                json!("Admin One"),
                json!("Approver left → Person Two"),
                json!(3),
                json!(NOW),
            ]
        );
        assert_eq!(
            kinds(&plan.ledger),
            vec![
                workflow_wave3::COMMAND_RECEIPT,
                workflow_wave3::COMMAND_AUTHORITY,
                workflow_wave3::COMMAND_AUDIT,
                workflow_wave3::COMMAND_OUTBOX,
            ]
        );
        let receipt = &plan.ledger[0].values;
        assert_eq!(receipt[1], json!("flow.assign"));
        assert_eq!(receipt[5], json!(r#"{"id":"ord-1","version":3}"#));
        let preimage = r#"{"actor":"admin-1","assignment":"assignment-1","role":"holding_owner","authority":{"sessionId":"sess-1","revision":7,"assignmentVersion":3},"company":"company-1","operation":"flow.assign","recordId":"ord-1","input":{"kind":"order","stepKey":"submitted","userId":"u2","expectedVersion":2,"recordVersion":3,"reason":"Approver left","saveDefault":false}}"#;
        assert_eq!(
            receipt[3],
            json!(hex::encode(Sha256::digest(preimage.as_bytes())))
        );
        let authority: Value = serde_json::from_str(receipt[7].as_str().unwrap()).unwrap();
        assert_eq!(authority["branchId"], json!("branch-1"));
        assert_eq!(authority["departmentId"], json!("dept-1"));
        assert_eq!(plan.ledger[2].values[7], json!(3));
        assert_eq!(
            plan.ledger[3].values[6],
            json!(r#"{"ok":true,"rows":0,"result":{"id":"ord-1","version":3}}"#)
        );
    }

    #[test]
    fn feature_guards_lead_staged_guard_family() {
        let actor = actor();
        let input = input();
        let scope = scope();
        let steps = steps();
        let mut facts = make_facts(&actor, &input, &scope, &steps);
        facts.feature_guards = vec![stmt("port-feature", vec![json!("k")])];
        facts.authority_guards = vec![stmt("port-authority", vec![json!("k")])];
        facts.expense_guards = vec![stmt("port-expense", vec![json!("k")])];
        let plan = execute(plan_assign(FlowKind::Order, "ord-1", &facts));
        assert_eq!(
            kinds(&plan.guards),
            vec![
                "port-feature",
                "port-authority",
                "port-expense",
                workflow_wave3::WF_NATIVE_GUARD_FLOW_ROUTE,
                workflow_wave3::WF_NATIVE_GUARD_FLOW_DOCUMENT,
            ]
        );
    }

    #[test]
    fn happy_version_zero_inserts_route_and_saves_default() {
        let actor = actor();
        let mut input = input();
        input.expected_version = 0;
        input.save_default = true;
        let scope = scope();
        let steps = steps();
        let mut facts = make_facts(&actor, &input, &scope, &steps);
        facts.route_version = 0;
        let plan = execute(plan_assign(FlowKind::Order, "ord-1", &facts));
        assert_eq!(plan.result, json!({"id": "ord-1", "version": 2}));
        assert_eq!(
            kinds(&plan.guards),
            vec![
                workflow_wave3::WF_NATIVE_GUARD_FLOW_DEFAULTS,
                workflow_wave3::WF_NATIVE_GUARD_FLOW_DOCUMENT,
            ]
        );
        assert_eq!(
            plan.guards[0].values[1],
            json!("flow-defaults-version-order")
        );
        assert_eq!(
            kinds(&plan.writes),
            vec![
                workflow_wave3::WF_FLOW_STAGEROUTESTATEMENTSEFFECT,
                workflow_wave3::WF_FLOW_STAGEASSIGNFLOWPRIMARYEFFECT2,
                workflow_wave3::WF_FLOW_STAGEASSIGNFLOWPRIMARYEFFECT3,
                workflow_wave3::WF_FLOW_STAGEASSIGNFLOWPRIMARYEFFECT4,
            ]
        );
        let inserted: Value =
            serde_json::from_str(plan.writes[0].values[4].as_str().unwrap()).unwrap();
        assert_eq!(inserted["draft"]["defaultRevision"], json!(5));
        assert_eq!(inserted["draft"]["primaryUserId"], json!("u1"));
        let saved: Value =
            serde_json::from_str(plan.writes[1].values[0].as_str().unwrap()).unwrap();
        assert_eq!(saved["submitted"]["primaryUserId"], json!("u2"));
        assert_eq!(saved["submitted"]["defaultRevision"], json!(0));
        assert_eq!(
            plan.writes[2].values,
            vec![
                json!("company-1"),
                json!("order"),
                json!("submitted"),
                json!("branch-1"),
                json!("dept-1"),
                json!("u2"),
                json!("admin-1"),
                json!("Approver left"),
                json!(NOW),
            ]
        );
    }

    #[test]
    fn denied_authority_replay_precedence_and_production_record() {
        let actor = actor();
        let input = input();
        let scope = scope();
        let steps = steps();
        let mut facts = make_facts(&actor, &input, &scope, &steps);
        facts.company_authority = false;
        let error = business(plan_assign(FlowKind::Order, "ord-1", &facts));
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "FLOW_ADMIN_REQUIRED");
        assert_eq!(
            error.message,
            "A company administrator must assign workflow responsibilities."
        );
        let prior = json!({"id": "ord-1", "version": 3});
        facts.prior = Some(&prior);
        match plan_assign(FlowKind::Order, "ord-1", &facts) {
            Ok(AssignOutcome::Replay(prior)) => {
                assert_eq!(prior, json!({"id": "ord-1", "version": 3}))
            }
            other => panic!("expected replay precedence, got {other:?}"),
        }
        facts.production = AssignProductionGate::RecordBlocked;
        let error = business(plan_assign(FlowKind::Record, "rec-1", &facts));
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "FEATURE_COMING_SOON");
        assert_eq!(
            error.message,
            "This workflow needs a separate pilot release"
        );
    }

    #[test]
    fn denied_version_lock_candidate_and_key_order() {
        let actor = actor();
        let scope = scope();
        let steps = steps();
        let mut stale = input();
        stale.expected_version = 9;
        let facts = make_facts(&actor, &stale, &scope, &steps);
        let error = business(plan_assign(FlowKind::Order, "ord-1", &facts));
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "VERSION_CONFLICT");
        assert_eq!(
            error.message,
            "The workflow changed. Refresh before assigning."
        );

        let mut stale_record = input();
        stale_record.record_version = 9;
        let facts = make_facts(&actor, &stale_record, &scope, &steps);
        assert_eq!(
            business(plan_assign(FlowKind::Order, "ord-1", &facts)).code,
            "VERSION_CONFLICT"
        );

        let mut historical = input();
        historical.step_key = "draft".into();
        let facts = make_facts(&actor, &historical, &scope, &steps);
        let error = business(plan_assign(FlowKind::Order, "ord-1", &facts));
        assert_eq!(error.code, "FLOW_STEP_LOCKED");
        assert_eq!(error.message, "Historical steps cannot be reassigned.");

        let mut unknown_step = input();
        unknown_step.step_key = "nope".into();
        let facts = make_facts(&actor, &unknown_step, &scope, &steps);
        assert_eq!(
            business(plan_assign(FlowKind::Order, "ord-1", &facts)).code,
            "FLOW_STEP_LOCKED"
        );

        let mut ineligible = input();
        ineligible.user_id = "ghost".into();
        let facts = make_facts(&actor, &ineligible, &scope, &steps);
        let error = business(plan_assign(FlowKind::Order, "ord-1", &facts));
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "FLOW_STAFF_INELIGIBLE");
        assert_eq!(
            error.message,
            "Choose an active eligible staff member for this step."
        );

        let good = input();
        let mut facts = make_facts(&actor, &good, &scope, &steps);
        facts.key = "short";
        let error = business(plan_assign(FlowKind::Order, "ord-1", &facts));
        assert_eq!(error.code, "COMMAND_KEY_REQUIRED");
        facts.route_version = 9;
        assert_eq!(
            business(plan_assign(FlowKind::Order, "ord-1", &facts)).code,
            "VERSION_CONFLICT"
        );
    }

    #[test]
    fn active_approval_reassignment_rejects_unauthorized_and_ineligible() {
        let actor = actor();
        let scope = scope();
        let mut approval = step(
            "approval_0",
            "current",
            Some("u1"),
            vec![candidate("u1", "Person One")],
        );
        approval.role = "personal_approver".into();
        approval.allowed_roles = Vec::new();
        let steps = vec![
            step(
                "draft",
                "recorded",
                Some("u1"),
                vec![candidate("u1", "Person One")],
            ),
            approval,
            step(
                "approval_1",
                "upcoming",
                Some("u2"),
                vec![candidate("u2", "Person Two")],
            ),
        ];
        let mut ineligible = input();
        ineligible.step_key = "approval_0".into();
        ineligible.user_id = "u2".into();
        let facts = make_facts(&actor, &ineligible, &scope, &steps);
        let error = business(plan_assign(FlowKind::Leave, "leave-1", &facts));
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "FLOW_STAFF_INELIGIBLE");

        let mut eligible = input();
        eligible.step_key = "approval_0".into();
        eligible.user_id = "u1".into();
        let mut facts = make_facts(&actor, &eligible, &scope, &steps);
        facts.company_authority = false;
        let error = business(plan_assign(FlowKind::Leave, "leave-1", &facts));
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "FLOW_ADMIN_REQUIRED");
    }

    #[test]
    fn journal_parent_eligibility_and_link() {
        let actor = actor();
        let input = input();
        let scope = scope();
        let steps = steps();
        let parent_steps = vec![step(
            "stock_gl",
            "current",
            Some("u9"),
            vec![candidate("u9", "Accountant")],
        )];
        let mut facts = make_facts(&actor, &input, &scope, &steps);
        facts.parent = Some(AssignParentView {
            order_id: "ord-9",
            steps: &parent_steps,
            route_version: 4,
            defaults_revision: 5,
        });
        let error = business(plan_assign(FlowKind::Journal, "jou-1", &facts));
        assert_eq!(error.code, "FLOW_STAFF_INELIGIBLE");
        assert_eq!(
            error.message,
            "The accountant must also be eligible for the source order."
        );

        let parent_steps = vec![step(
            "stock_gl",
            "current",
            Some("u9"),
            vec![candidate("u2", "Person Two")],
        )];
        let mut facts = make_facts(&actor, &input, &scope, &steps);
        facts.parent = Some(AssignParentView {
            order_id: "ord-9",
            steps: &parent_steps,
            route_version: 4,
            defaults_revision: 5,
        });
        let plan = execute(plan_assign(FlowKind::Journal, "jou-1", &facts));
        assert_eq!(
            kinds(&plan.writes)[0],
            workflow_wave3::WF_FLOW_STAGEASSIGNFLOWPRIMARYEFFECT
        );
        assert_eq!(
            plan.writes[0].values,
            vec![json!("u2"), json!("company-1"), json!("ord-9")]
        );
        assert!(kinds(&plan.guards).contains(&workflow_wave3::WF_NATIVE_GUARD_FLOW_ROUTE));
    }

    #[test]
    fn unknown_kind_refuses_before_all_other_checks() {
        let actor = actor();
        let input = input();
        let scope = scope();
        let steps = steps();
        let mut facts = make_facts(&actor, &input, &scope, &steps);
        facts.production = AssignProductionGate::RecordBlocked;
        for kind in ["landed_cost", "ORDER", "", "task"] {
            let error = business(plan_assign_request(kind, "x-1", &facts));
            assert_eq!(error.kind, FailureKind::InvalidInput, "{kind}");
            assert_eq!(error.code, "VALIDATION_FAILED", "{kind}");
        }
    }

    #[test]
    fn receipt_scope_binds_operation_actor_record_and_company() {
        let actor = actor();
        let authority =
            r#"{"role":"holding_owner","companyId":"company-1","branchId":"branch-1"}"#;
        assert!(receipt_scope_matches(
            Some(FLOW_ASSIGN_OPERATION),
            Some(actor.user_id.as_str()),
            Some("ord-1"),
            Some(authority),
            &actor,
            "ord-1",
        ));
        assert!(!receipt_scope_matches(
            Some(FLOW_ASSIGN_OPERATION),
            Some(actor.user_id.as_str()),
            Some("ord-1"),
            None,
            &actor,
            "ord-1",
        ));
        assert!(!receipt_scope_matches(
            Some("finance.payment.create"),
            Some(actor.user_id.as_str()),
            Some("ord-1"),
            Some(authority),
            &actor,
            "ord-1",
        ));
        assert!(!receipt_scope_matches(
            Some(FLOW_ASSIGN_OPERATION),
            Some("other-user"),
            Some("ord-1"),
            Some(authority),
            &actor,
            "ord-1",
        ));
        assert!(!receipt_scope_matches(
            Some(FLOW_ASSIGN_OPERATION),
            Some(actor.user_id.as_str()),
            Some("ord-2"),
            Some(authority),
            &actor,
            "ord-1",
        ));
        let mut other = actor.clone();
        other.company_id = "company-2".into();
        assert!(!receipt_scope_matches(
            Some(FLOW_ASSIGN_OPERATION),
            Some(actor.user_id.as_str()),
            Some("ord-1"),
            Some(authority),
            &other,
            "ord-1",
        ));
        assert!(!receipt_scope_matches(
            Some(FLOW_ASSIGN_OPERATION),
            Some(actor.user_id.as_str()),
            Some("ord-1"),
            Some("not-json"),
            &actor,
            "ord-1",
        ));
    }
}
