//! Native owner handlers for the authority catch-all writes:
//! `POST /authority/appointments` (`changeAppointment`) and
//! `POST /authority/flows` (`publishDepartmentFlow`).
//!
//! Successors of the retained TS `application/department-authority.ts`
//! `change`/`publish` over `adapters/department-authority.ts`: each command
//! replays by Idempotency-Key, re-checks appointment power / flow publisher
//! authority, CAS-checks the seat or flow version, then writes the
//! organization-owned authority rows and the workflow receipt/audit/outbox
//! in one transaction.
//!
//! Owner SQL executes here: seats/appointments/department heads/flow
//! versions are the Organization registry statements
//! (`authority_seat_upsert`, `authority_appointment_insert`,
//! `department_head_upsert`, `department_flow_version_insert` and the
//! `dept_auth_*` guards in `organization_owner_write.rs`), transcribed to
//! `$n` binds. Cross-owner facts keep their owning writers' exact texts:
//! the people-payroll lane-7 actor/appointee lookups, the people-payroll
//! power-kinds read, selector-person read and holder/publisher guard
//! conditions, the self-CEO engagement update, and the operations staff
//! roster used only to resolve `activeStaff` counts (exactly one row).
//! No lock beyond the receipt row lock, no inferred actor: every identity
//! fact arrives on [`AuthorityWriteActor`] from the verified session.
use crate::adapters::authority_flow_preview::{FlowSelector, SQL_STAFF_PEOPLE};
use crate::adapters::native_r3_authority::envelope;
use crate::application::organization_nodes::OrganizationCommandActor;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandEventScope, CommandField, CommandJson, WorkAuthority,
    command_fingerprint,
};
use serde_json::{Value, json};
use sqlx::Row;
use std::future::Future;
use std::pin::Pin;

// -- domain: validated inputs and the retained pure cores ---------------------

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Provide a complete authority request.",
    )
}

fn bounded_id(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?;
    (1..=180).contains(&text.chars().count()).then(|| text.to_owned())
}

fn nullable_id(object: &serde_json::Map<String, Value>, key: &str) -> Result<Option<String>, BusinessError> {
    match object.get(key) {
        Some(Value::Null) => Ok(None),
        Some(_) => bounded_id(object.get(key)).map(Some).ok_or_else(request_invalid),
        None => Err(request_invalid()),
    }
}

fn reason_text(object: &serde_json::Map<String, Value>) -> Result<String, BusinessError> {
    let text = object
        .get("reason")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| (3..=1000).contains(&text.chars().count()))
        .ok_or_else(request_invalid)?;
    Ok(text.to_owned())
}

fn expected_version(object: &serde_json::Map<String, Value>) -> Result<i64, BusinessError> {
    match object.get("expectedVersion") {
        Some(Value::Number(number)) => match number.as_i64() {
            Some(version) if version >= 0 => Ok(version),
            _ => Err(request_invalid()),
        },
        _ => Err(request_invalid()),
    }
}

/// Validated `appointmentInput` (unknown keys stripped, as retained).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppointmentInput {
    pub kind: String,
    pub department_id: Option<String>,
    pub position_id: Option<String>,
    pub person_id: Option<String>,
    pub expected_version: i64,
    pub effective_at: Option<i64>,
    pub reason: String,
}

pub fn parse_appointment(raw: &Value) -> Result<AppointmentInput, BusinessError> {
    let object = raw.as_object().ok_or_else(request_invalid)?;
    let kind = match object.get("kind").and_then(Value::as_str) {
        Some(kind @ ("ceo" | "hr" | "head")) => kind.to_owned(),
        _ => return Err(request_invalid()),
    };
    let department_id = match object.get("departmentId") {
        None | Some(Value::Null) => None,
        Some(_) => Some(bounded_id(object.get("departmentId")).ok_or_else(request_invalid)?),
    };
    let effective_at = match object.get("effectiveAt") {
        None | Some(Value::Null) => None,
        Some(Value::Number(number)) => match number.as_i64() {
            Some(at) if at > 0 => Some(at),
            _ => return Err(request_invalid()),
        },
        Some(_) => return Err(request_invalid()),
    };
    Ok(AppointmentInput {
        kind,
        department_id,
        position_id: nullable_id(object, "positionId")?,
        person_id: nullable_id(object, "personId")?,
        expected_version: expected_version(object)?,
        effective_at,
        reason: reason_text(object)?,
    })
}

impl AppointmentInput {
    fn json(&self) -> Value {
        let mut object = serde_json::Map::new();
        object.insert("kind".into(), json!(self.kind));
        object.insert("departmentId".into(), json!(self.department_id));
        object.insert("positionId".into(), json!(self.position_id));
        object.insert("personId".into(), json!(self.person_id));
        object.insert("expectedVersion".into(), json!(self.expected_version));
        if let Some(at) = self.effective_at {
            object.insert("effectiveAt".into(), json!(at));
        }
        object.insert("reason".into(), json!(self.reason));
        Value::Object(object)
    }
}

/// Validated `departmentFlowInput` (unknown keys stripped, as retained).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FlowInput {
    pub department_id: String,
    pub expected_version: i64,
    pub steps: Vec<FlowSelector>,
    pub reason: String,
}

pub fn parse_flow(raw: &Value) -> Result<FlowInput, BusinessError> {
    let object = raw.as_object().ok_or_else(request_invalid)?;
    let raw_steps = object
        .get("steps")
        .and_then(Value::as_array)
        .filter(|steps| (1..=20).contains(&steps.len()))
        .ok_or_else(request_invalid)?;
    let mut steps = Vec::with_capacity(raw_steps.len());
    for step in raw_steps {
        let entry = step.as_object().ok_or_else(request_invalid)?;
        let selector = match entry.get("kind").and_then(Value::as_str) {
            Some("person") => FlowSelector::Person(
                bounded_id(entry.get("personId")).ok_or_else(request_invalid)?,
            ),
            Some("position") => FlowSelector::Position(
                bounded_id(entry.get("positionId")).ok_or_else(request_invalid)?,
            ),
            _ => return Err(request_invalid()),
        };
        steps.push(selector);
    }
    Ok(FlowInput {
        department_id: bounded_id(object.get("departmentId")).ok_or_else(request_invalid)?,
        expected_version: expected_version(object)?,
        steps,
        reason: reason_text(object)?,
    })
}

impl FlowInput {
    fn json(&self) -> Value {
        json!({
            "departmentId": self.department_id,
            "expectedVersion": self.expected_version,
            "steps": self.steps.iter().map(|step| match step {
                FlowSelector::Person(person) => json!({"kind": "person", "personId": person}),
                FlowSelector::Position(position) => json!({"kind": "position", "positionId": position}),
            }).collect::<Vec<_>>(),
            "reason": self.reason,
        })
    }
}

/// Retained `appointmentScope`: department only for a head appointment.
pub fn appointment_scope(input: &AppointmentInput, company_id: &str) -> Result<String, BusinessError> {
    let scope = if input.kind == "head" {
        input.department_id.as_deref()
    } else {
        Some(company_id)
    };
    match scope {
        Some(scope) if input.kind == "head" || input.department_id.is_none() => {
            Ok(scope.to_owned())
        }
        _ => Err(BusinessError::new(
            FailureKind::InvalidInput,
            "APPOINTMENT_SCOPE",
            "Choose a department only for its head.",
        )),
    }
}

/// Retained `appointmentEffectiveAt`: now, or a recent supplied time.
pub fn appointment_effective_at(input: &AppointmentInput, now: i64) -> Result<i64, BusinessError> {
    let at = input.effective_at.unwrap_or(now);
    if at > now || at < now - 300_000 {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "EFFECTIVE_AT_INVALID",
            "Appointments take effect now; use a recent effective time.",
        ));
    }
    Ok(at)
}

/// Retained `authorityPower` pure core.
pub fn authority_power(
    owner: bool,
    person_id: Option<&str>,
    kinds: &[String],
    kind: &str,
) -> Option<&'static str> {
    if owner {
        return Some("owner");
    }
    let _ = person_id?;
    if kinds.iter().any(|value| value == "ceo") && kind != "ceo" {
        return Some("ceo");
    }
    if kinds.iter().any(|value| value == "hr") && kind == "head" {
        return Some("hr");
    }
    None
}

/// Retained `flowPublisher` pure core.
pub fn flow_publisher(
    person_id: Option<&str>,
    head_person_id: Option<&str>,
    ceo_person_id: Option<&str>,
    active: bool,
) -> Option<&'static str> {
    let person = person_id?;
    if !active {
        return None;
    }
    if head_person_id == Some(person) {
        return Some("head");
    }
    if head_person_id.is_none() && ceo_person_id == Some(person) {
        return Some("ceo");
    }
    None
}

/// Retained `uniqueFlowSelectors`.
pub fn unique_flow_selectors(
    steps: &[FlowSelector],
) -> Result<(), BusinessError> {
    let mut seen: Vec<String> = Vec::with_capacity(steps.len());
    for step in steps {
        let key = match step {
            FlowSelector::Person(person) => format!("person:{person}"),
            FlowSelector::Position(position) => format!("position:{position}"),
        };
        if seen.contains(&key) {
            return Err(BusinessError::new(
                FailureKind::InvalidInput,
                "DUPLICATE_APPROVER",
                "Choose each person or position once.",
            ));
        }
        seen.push(key);
    }
    Ok(())
}

fn link_required(multiple: bool) -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "STAFF_LINK_REQUIRED",
        if multiple {
            "Multiple active engagements need correction before this action."
        } else {
            "An active employee or contractor engagement and account are required in this company."
        },
    )
}

/// `activeStaff` resolution over the Company roster: exactly one row.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StaffCheck {
    Active,
    Missing,
    Multiple,
}

impl StaffCheck {
    fn of(count: usize) -> Self {
        match count {
            1 => Self::Active,
            0 => Self::Missing,
            _ => Self::Multiple,
        }
    }

    fn require(self) -> Result<(), BusinessError> {
        match self {
            Self::Active => Ok(()),
            Self::Missing => Err(link_required(false)),
            Self::Multiple => Err(link_required(true)),
        }
    }
}

// -- application: facts, decisions, handler -----------------------------------

/// Verified session facts. Composition builds this from the work context;
/// the organization crate never infers role, scope or Company from input.
pub type AuthorityWriteActor = OrganizationCommandActor;

/// Facts for `changeAppointment`, read on one snapshot.
#[derive(Clone, Debug)]
pub struct ChangeFacts {
    pub actor_person_id: Option<String>,
    pub power_kinds: Vec<String>,
    pub seat_version: i64,
    pub department_active: bool,
    pub position_valid: bool,
    pub appointee_user_id: Option<String>,
    pub appointee_staff: StaffCheck,
}

/// Facts for `publishDepartmentFlow`, read on one snapshot. The selector
/// vectors align with `FlowInput.steps` in order.
#[derive(Clone, Debug)]
pub struct PublishFacts {
    pub actor_person_id: Option<String>,
    pub head_person_id: Option<String>,
    pub ceo_person_id: Option<String>,
    pub actor_active: bool,
    pub department_active: bool,
    pub flow_version: i64,
    pub selector_users: Vec<Option<String>>,
    pub selector_staff: Vec<StaffCheck>,
    pub position_valid: Vec<bool>,
}

/// The validated `change` plan the commit executes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChangePlan {
    pub power: &'static str,
    pub self_ceo: bool,
    pub version: i64,
    pub effective_at: i64,
}

/// The validated `publish` plan the commit executes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublishPlan {
    pub authority: &'static str,
    pub version: i64,
}

/// Retained `change` decision order after replay: power, seat version,
/// head department, CEO position, position validity, appointee account.
pub fn decide_change(
    facts: &ChangeFacts,
    owner_identity: bool,
    input: &AppointmentInput,
    now: i64,
) -> Result<ChangePlan, BusinessError> {
    let power = authority_power(
        owner_identity,
        facts.actor_person_id.as_deref(),
        &facts.power_kinds,
        &input.kind,
    )
    .ok_or_else(|| {
        BusinessError::new(
            FailureKind::Forbidden,
            "APPOINTMENT_AUTHORITY",
            "The current owner, CEO or HR appointee must make this appointment.",
        )
    })?;
    if facts.seat_version != input.expected_version {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "VERSION_CONFLICT",
            "The appointment changed. Reload it before editing.",
        ));
    }
    if input.kind == "head" && !facts.department_active {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "DEPARTMENT_NOT_FOUND",
            "Active department not found.",
        ));
    }
    if input.kind == "ceo" && input.position_id.is_none() {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "CEO_POSITION_REQUIRED",
            "Choose the CEO position.",
        ));
    }
    if input.position_id.is_some() && !facts.position_valid {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "POSITION_INVALID",
            "Choose an active position in this company and department.",
        ));
    }
    let self_ceo = input.kind == "ceo"
        && power == "owner"
        && input.person_id.is_some()
        && facts.actor_person_id.is_some()
        && facts.actor_person_id == input.person_id;
    if input.person_id.is_some() {
        if facts.appointee_user_id.is_none() {
            return Err(BusinessError::new(
                FailureKind::InvalidInput,
                "APPOINTEE_UNAVAILABLE",
                "Choose an active staff member occupying that position.",
            ));
        }
        facts.appointee_staff.require()?;
    }
    Ok(ChangePlan {
        power,
        self_ceo,
        version: input.expected_version + 1,
        effective_at: appointment_effective_at(input, now)?,
    })
}

/// Retained `publish` decision order after replay: publisher, department,
/// flow version, duplicate selectors, per-step account/position checks.
pub fn decide_publish(
    facts: &PublishFacts,
    input: &FlowInput,
) -> Result<PublishPlan, BusinessError> {
    let authority = flow_publisher(
        facts.actor_person_id.as_deref(),
        facts.head_person_id.as_deref(),
        facts.ceo_person_id.as_deref(),
        facts.actor_active,
    )
    .ok_or_else(|| {
        BusinessError::new(
            FailureKind::Forbidden,
            "DEPARTMENT_HEAD_REQUIRED",
            "The appointed head, or CEO while the head seat is vacant, publishes this flow.",
        )
    })?;
    if !facts.department_active {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "DEPARTMENT_NOT_FOUND",
            "Active department not found.",
        ));
    }
    if facts.flow_version != input.expected_version {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "VERSION_CONFLICT",
            "The flow changed. Reload it before publishing.",
        ));
    }
    unique_flow_selectors(&input.steps)?;
    for (index, step) in input.steps.iter().enumerate() {
        match step {
            FlowSelector::Person(_) => {
                if facts.selector_users.get(index).and_then(|user| user.as_deref()).is_none() {
                    return Err(BusinessError::new(
                        FailureKind::InvalidInput,
                        "APPROVER_UNAVAILABLE",
                        "Choose a person with an active account.",
                    ));
                }
                facts
                    .selector_staff
                    .get(index)
                    .copied()
                    .unwrap_or(StaffCheck::Missing)
                    .require()?;
            }
            FlowSelector::Position(_) => {
                if !facts.position_valid.get(index).copied().unwrap_or(false) {
                    return Err(BusinessError::new(
                        FailureKind::InvalidInput,
                        "POSITION_INVALID",
                        "Choose an active position.",
                    ));
                }
            }
        }
    }
    Ok(PublishPlan {
        authority,
        version: input.expected_version + 1,
    })
}

pub type ChangeFuture<'a> =
    Pin<Box<dyn Future<Output = Result<ChangeFacts, BusinessError>> + Send + 'a>>;
pub type PublishFuture<'a> =
    Pin<Box<dyn Future<Output = Result<PublishFacts, BusinessError>> + Send + 'a>>;
pub type ReplayFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Option<Value>, BusinessError>> + Send + 'a>>;
pub type CommitFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Value, BusinessError>> + Send + 'a>>;

/// Owner store port. [`PgAuthorityWrites`] is the Postgres implementation;
/// tests inject bounded fakes recording which stage ran.
pub trait AuthorityWriteStore: Send + Sync {
    fn replay<'a>(
        &'a self,
        actor: &'a AuthorityWriteActor,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        input: &'a Value,
    ) -> ReplayFuture<'a>;
    fn read_change<'a>(
        &'a self,
        actor: &'a AuthorityWriteActor,
        input: &'a AppointmentInput,
        scope: &'a str,
        now: i64,
    ) -> ChangeFuture<'a>;
    fn read_publish<'a>(
        &'a self,
        actor: &'a AuthorityWriteActor,
        input: &'a FlowInput,
        now: i64,
    ) -> PublishFuture<'a>;
    fn commit_change<'a>(
        &'a self,
        actor: &'a AuthorityWriteActor,
        key: &'a str,
        input: &'a AppointmentInput,
        scope: &'a str,
        plan: &'a ChangePlan,
        now: i64,
    ) -> CommitFuture<'a>;
    fn commit_publish<'a>(
        &'a self,
        actor: &'a AuthorityWriteActor,
        key: &'a str,
        input: &'a FlowInput,
        plan: &'a PublishPlan,
        now: i64,
    ) -> CommitFuture<'a>;
}

fn valid_key(key: &str) -> Result<(), BusinessError> {
    let ok = (8..=180).contains(&key.chars().count())
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '.' | '-'));
    if ok {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::InvalidInput,
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key for this action.",
        ))
    }
}

fn owner_identity(actor: &AuthorityWriteActor) -> bool {
    let projected = actor.projection();
    projected.role == "holding_owner"
        && matches!(
            projected.assignment_scope_kind,
            crate::domain::organization_nodes::OrganizationScopeKind::Holding
        )
}

/// `POST /authority/appointments`: parse, replay, decide, commit, envelope.
pub async fn handle_change_appointment<S: AuthorityWriteStore + ?Sized>(
    store: &S,
    actor: &AuthorityWriteActor,
    raw: &Value,
    key: &str,
    now: i64,
) -> Result<Value, BusinessError> {
    valid_key(key)?;
    let input = parse_appointment(raw)?;
    let company = actor.projection().company_id;
    let scope = appointment_scope(&input, company.as_str())?;
    let record_id = format!("{}:{}", input.kind, scope);
    let input_json = input.json();
    if let Some(prior) = store
        .replay(actor, key, "authority.appointment.change", &record_id, &input_json)
        .await?
    {
        return Ok(envelope(prior));
    }
    let facts = store.read_change(actor, &input, &scope, now).await?;
    let plan = decide_change(&facts, owner_identity(actor), &input, now)?;
    let result = store
        .commit_change(actor, key, &input, &scope, &plan, now)
        .await?;
    Ok(envelope(result))
}

/// `POST /authority/flows`: parse, replay, decide, commit, envelope.
pub async fn handle_publish_flow<S: AuthorityWriteStore + ?Sized>(
    store: &S,
    actor: &AuthorityWriteActor,
    raw: &Value,
    key: &str,
    now: i64,
) -> Result<Value, BusinessError> {
    valid_key(key)?;
    let input = parse_flow(raw)?;
    let input_json = input.json();
    if let Some(prior) = store
        .replay(actor, key, "department.flow.publish", &input.department_id, &input_json)
        .await?
    {
        return Ok(envelope(prior));
    }
    let facts = store.read_publish(actor, &input, now).await?;
    let plan = decide_publish(&facts, &input)?;
    let result = store.commit_publish(actor, key, &input, &plan, now).await?;
    Ok(envelope(result))
}

// -- adapters: real SQLx over the owner registries ----------------------------

/// People-payroll lane-7 `SQL_AUTHORITY_ACTOR`, verbatim.
pub const SQL_ACTOR_PERSON: &str = "SELECT id FROM hr_people WHERE company_id=$1 AND iam_same_person(user_id,$2,company_id) AND status='active' AND merged_into_id IS NULL";
/// People-payroll lane-7 `SQL_AUTHORITY_APPOINTEE`, verbatim.
pub const SQL_APPOINTEE: &str = "SELECT p.user_id id FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id WHERE p.id=$1 AND p.company_id=$2 AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND ($3::text IS NULL OR e.position_id=$4 OR $5) AND ($6<>'head' OR e.department_id=$7)";
/// People-payroll power-kinds read (`people_payroll_rd_org_department_power_kinds`) with `$n` binds.
pub const SQL_POWER_KINDS: &str = "SELECT DISTINCT s.kind FROM authority_seats s JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=s.person_id AND e.company_id=s.company_id AND e.status='active' WHERE s.company_id=$1 AND s.scope_id=$2 AND s.person_id=$3 AND s.effective_at<=$4 AND s.kind IN ('ceo','hr')";
/// People-payroll selector-person read with `$n` binds.
pub const SQL_SELECTOR_USER: &str = "SELECT user_id FROM hr_people WHERE id=$1 AND company_id=$2 AND status='active' AND merged_into_id IS NULL";
/// `dept_auth_read_seat` registry text with `$n` binds.
pub const SQL_SEAT: &str = "SELECT * FROM authority_seats WHERE company_id=$1 AND kind=$2 AND scope_id=$3";
/// `dept_auth_read_department_active` registry text with `$n` binds.
pub const SQL_DEPARTMENT_ACTIVE: &str = "SELECT 1 FROM organization_nodes WHERE id=$1 AND company_id=$2 AND kind='department' AND status='active'";
/// `dept_auth_read_position_valid` registry text with `$n` binds.
pub const SQL_POSITION_VALID: &str = "SELECT id FROM organization_positions WHERE id=$1 AND company_id=$2 AND active=1 AND ($3<>'ceo' OR is_ceo=1) AND ($4<>'head' OR department_id=$5)";
/// `dept_auth_read_flow_version` registry text with `$n` binds.
pub const SQL_FLOW_VERSION: &str = "SELECT COALESCE(MAX(version),0) version FROM department_flow_versions WHERE company_id=$1 AND department_id=$2";
/// Organization `dept_auth_guard_owner_power` condition with `$n` binds.
pub const SQL_OWNER_POWER_GUARD: &str = "EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) assignments WHERE id=$1 AND user_id=$2 AND company_id=$3 AND role='holding_owner' AND scope_kind='holding' AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint))";
/// Organization `dept_auth_guard_appointment_version` condition with `$n` binds.
pub const SQL_APPOINTMENT_VERSION_GUARD: &str = "($1=0 AND NOT EXISTS(SELECT 1 FROM authority_seats WHERE company_id=$2 AND kind=$3 AND scope_id=$4)) OR EXISTS(SELECT 1 FROM authority_seats WHERE company_id=$5 AND kind=$6 AND scope_id=$7 AND version=$8)";
/// Organization `dept_auth_guard_flow_version` condition with `$n` binds.
pub const SQL_FLOW_VERSION_GUARD: &str = "(SELECT COALESCE(MAX(version),0) FROM department_flow_versions WHERE company_id=$1 AND department_id=$2)=$3";
/// People-payroll `pp_guard_org_authority_holder` condition with `$n` binds.
pub const SQL_HOLDER_GUARD: &str = "EXISTS(SELECT 1 FROM authority_seats s JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=$1 AND s.scope_id=$2 AND s.kind=$3 AND iam_same_person(p.user_id,$4,s.company_id) AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND p.status='active' AND p.merged_into_id IS NULL)";
/// People-payroll `pp_guard_org_flow_publisher` condition with `$n` binds.
pub const SQL_PUBLISHER_GUARD: &str = "EXISTS(SELECT 1 FROM authority_seats s JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=$1 AND s.kind=$2 AND s.scope_id=$3 AND iam_same_person(p.user_id,$4,s.company_id) AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";
/// `authority_seat_upsert` registry text with `$n` binds.
pub const SQL_SEAT_UPSERT: &str = "INSERT INTO authority_seats(company_id,kind,scope_id,version,position_id,person_id,effective_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(company_id,kind,scope_id) DO UPDATE SET version=excluded.version,position_id=excluded.position_id,person_id=excluded.person_id,effective_at=excluded.effective_at";
/// `authority_appointment_insert` registry text with `$n` binds.
pub const SQL_APPOINTMENT_INSERT: &str = "INSERT INTO authority_appointments(id,company_id,kind,scope_id,version,position_id,person_id,effective_at,appointed_by,reason,provenance,command_id,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,'explicit',$11,$12)";
/// `department_head_upsert` registry text with `$n` binds.
pub const SQL_HEAD_UPSERT: &str = "INSERT INTO department_heads(department_id,company_id,person_id,version,updated_by,updated_at) VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(department_id) DO UPDATE SET person_id=excluded.person_id,version=department_heads.version+1,updated_by=excluded.updated_by,updated_at=excluded.updated_at";
/// `department_flow_version_insert` registry text with `$n` binds.
pub const SQL_FLOW_INSERT: &str = "INSERT INTO department_flow_versions(id,company_id,department_id,version,steps_json,published_by,reason,command_id,created_at) VALUES($1,$2,$3,$4,CAST($5 AS text)::jsonb,$6,$7,$8,$9)";
/// People-payroll `pp_organization_self_ceo` statement with `$n` binds.
pub const SQL_SELF_CEO: &str = "UPDATE hr_engagements e SET position_id=p.id,level_id=p.level_id,manager_person_id=NULL,branch_id=NULL,department_id=NULL,job_title=p.title,version=e.version+1,updated_at=$1 FROM (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"title\",\"level_id\",\"reports_to_position_id\",\"is_ceo\",\"active\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"requirements\",\"roster_required\" FROM organization_positions) p WHERE p.id=$2 AND p.company_id=e.company_id AND e.company_id=$3 AND e.person_id=$4 AND e.status='active'";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ORGANIZATION_AUTHORITY_WRITE_UNAVAILABLE",
        "The native Organization authority write is unavailable.",
    )
}

fn authority_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORGANIZATION_AUTHORITY_CHANGED",
        "Your current organization authority is unavailable.",
    )
}

fn conflict(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, "IDEMPOTENCY_CONFLICT", message)
}

fn command_actor(actor: &AuthorityWriteActor) -> Result<CommandActor, BusinessError> {
    let command = &actor.command;
    Ok(CommandActor {
        user_id: command.user_id.clone(),
        assignment_id: command.assignment_id.clone(),
        role: command.role.clone(),
        company_id: command.company_id.clone(),
        branch_id: command
            .branch_id
            .as_ref()
            .map(|value| CommandField::Value(value.clone()))
            .unwrap_or(CommandField::Null),
        department_id: command
            .department_id
            .as_ref()
            .map(|value| CommandField::Value(value.clone()))
            .unwrap_or(CommandField::Null),
        authority: command
            .authority
            .as_ref()
            .map(|authority| {
                CommandField::Value(WorkAuthority {
                    session_id: authority.session_id.clone(),
                    revision: authority.revision,
                    assignment_version: authority.assignment_version,
                })
            })
            .unwrap_or(CommandField::Null),
        iam: CommandField::Value(CommandJson::parse(&command.iam_json)?),
        assignment_scope_kind: match command.assignment_scope_kind.as_str() {
            "branch" => "branch".into(),
            "department" => "department".into(),
            _ => "holding".into(),
        },
        assignment_scope_node_id: command.assignment_scope_node_id.clone(),
    })
}

fn fingerprint(
    actor: &AuthorityWriteActor,
    operation: &str,
    record_id: &str,
    input: &Value,
) -> Result<String, BusinessError> {
    command_fingerprint(
        &command_actor(actor)?,
        operation,
        record_id,
        &CommandJson::from_serializable(input)?,
    )
}

fn aggregate(operation: &str) -> String {
    operation.split('.').take(2).collect::<Vec<_>>().join("_")
}

fn receipt_bound(
    operation: &str,
    actor_id: &str,
    record_id: &str,
    authority_json: Option<&str>,
    user_id: &str,
    company_id: &str,
    want_operation: &str,
    want_record_id: &str,
) -> bool {
    let company_ok = authority_json
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|value| {
            value
                .get("companyId")
                .and_then(Value::as_str)
                .map(|company| company == company_id)
        })
        .unwrap_or(false);
    operation == want_operation
        && actor_id == user_id
        && record_id == want_record_id
        && company_ok
}

async fn receipt_row(
    connection: &mut sqlx::PgConnection,
    actor: &AuthorityWriteActor,
    key: &str,
    operation: &str,
    record_id: &str,
    hash: &str,
) -> Result<Option<Value>, BusinessError> {
    let row = sqlx::query(
        "SELECT operation,actor_id,record_id,authority_json,request_hash,result_json FROM command_receipts WHERE command_id=$1 FOR UPDATE",
    )
    .bind(key)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    let Some(row) = row else { return Ok(None) };
    let saved: String = row.try_get("request_hash").map_err(|_| unavailable())?;
    let saved_operation: String = row.try_get("operation").map_err(|_| unavailable())?;
    let saved_actor: String = row.try_get("actor_id").map_err(|_| unavailable())?;
    let saved_record: String = row.try_get("record_id").map_err(|_| unavailable())?;
    let saved_authority: Option<String> =
        row.try_get("authority_json").map_err(|_| unavailable())?;
    if saved != hash
        || !receipt_bound(
            &saved_operation,
            &saved_actor,
            &saved_record,
            saved_authority.as_deref(),
            actor.command.user_id.as_str(),
            actor.command.company_id.as_str(),
            operation,
            record_id,
        )
    {
        return Err(conflict("This command key belongs to a different request."));
    }
    let raw: Option<String> = row.try_get("result_json").map_err(|_| unavailable())?;
    raw.and_then(|value| serde_json::from_str(&value).ok())
        .map(Some)
        .ok_or_else(|| conflict("The retained result is unavailable."))
}

#[allow(clippy::too_many_arguments)]
async fn save_receipt(
    connection: &mut sqlx::PgConnection,
    actor: &AuthorityWriteActor,
    key: &str,
    operation: &str,
    record_id: &str,
    hash: &str,
    result: &Value,
    version: i64,
    scope: &CommandEventScope,
    now: i64,
) -> Result<(), BusinessError> {
    let command_actor = command_actor(actor)?;
    let authority = command_actor.receipt_authority()?;
    let inserted = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT (command_id) DO NOTHING",
    )
    .bind(key)
    .bind(operation)
    .bind(actor.command.user_id.as_str())
    .bind(hash)
    .bind(record_id)
    .bind(result.to_string())
    .bind(now)
    .bind(authority.as_str())
    .execute(&mut *connection)
    .await
    .map_err(|_| unavailable())?
    .rows_affected()
        == 1;
    if !inserted {
        return Err(conflict("This command key belongs to a different request."));
    }
    let aggregate = aggregate(operation);
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,(SELECT authority_json FROM command_receipts WHERE command_id=$2))",
    )
    .bind(format!("audit-{key}"))
    .bind(key)
    .bind(actor.command.user_id.as_str())
    .bind(actor.command.assignment_id.as_str())
    .bind(operation)
    .bind(&aggregate)
    .bind(record_id)
    .bind(version)
    .bind(now)
    .execute(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    let payload = command_actor.outbox_payload(record_id, version, None, scope)?;
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(format!("outbox-{key}"))
    .bind(key)
    .bind(operation)
    .bind(&aggregate)
    .bind(record_id)
    .bind(version)
    .bind(payload.as_str())
    .bind(now)
    .execute(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    Ok(())
}

async fn actor_person(
    connection: &mut sqlx::PgConnection,
    company: &str,
    user_id: &str,
) -> Result<Option<String>, BusinessError> {
    let row = sqlx::query(SQL_ACTOR_PERSON)
        .bind(company)
        .bind(user_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    match row {
        Some(row) => row
            .try_get::<String, _>("id")
            .map(Some)
            .map_err(|_| unavailable()),
        None => Ok(None),
    }
}

async fn seat_person(
    connection: &mut sqlx::PgConnection,
    company: &str,
    kind: &str,
    scope: &str,
) -> Result<Option<String>, BusinessError> {
    let row = sqlx::query(SQL_SEAT)
        .bind(company)
        .bind(kind)
        .bind(scope)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    match row {
        Some(row) => row
            .try_get::<Option<String>, _>("person_id")
            .map_err(|_| unavailable()),
        None => Ok(None),
    }
}

async fn roster_counts(
    connection: &mut sqlx::PgConnection,
    company: &str,
    now: i64,
) -> Result<Vec<String>, BusinessError> {
    let rows = sqlx::query(SQL_STAFF_PEOPLE)
        .bind(company)
        .bind(now)
        .bind(now)
        .bind(None::<&str>)
        .bind(None::<&str>)
        .bind(None::<&str>)
        .bind(None::<&str>)
        .bind(None::<&str>)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    rows.into_iter()
        .map(|row| {
            row.try_get::<String, _>("user_id")
                .map_err(|_| unavailable())
        })
        .collect()
}

fn staff_check(users: &[String], user_id: &str) -> StaffCheck {
    StaffCheck::of(users.iter().filter(|candidate| candidate.as_str() == user_id).count())
}

/// Postgres-backed owner store. Every method runs on its own unit; the
/// commit re-checks replay, both guards and the version CAS inside the
/// write transaction, so a stale snapshot cannot publish.
pub struct PgAuthorityWrites {
    pool: DatabasePool,
}

impl PgAuthorityWrites {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

}

impl AuthorityWriteStore for PgAuthorityWrites {
    fn replay<'a>(
        &'a self,
        actor: &'a AuthorityWriteActor,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        input: &'a Value,
    ) -> ReplayFuture<'a> {
        let actor = actor.clone();
        let key = key.to_owned();
        let operation = operation.to_owned();
        let record_id = record_id.to_owned();
        let input = input.clone();
        let hash = fingerprint(&actor, &operation, &record_id, &input);
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            let actor = actor.clone();
            let operation = operation.clone();
            let record_id = record_id.clone();
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let key = key.clone();
            let operation = operation.clone();
            let record_id = record_id.clone();
            let hash = hash.clone();
            Box::pin(async move {
                let hash = hash?;
                receipt_row(connection, &actor, &key, &operation, &record_id, &hash).await.map_err(PgTransactionError::Business)
            })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }

    fn read_change<'a>(
        &'a self,
        actor: &'a AuthorityWriteActor,
        input: &'a AppointmentInput,
        scope: &'a str,
        now: i64,
    ) -> ChangeFuture<'a> {
        let actor = actor.clone();
        let input = input.clone();
        let scope = scope.to_owned();
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let input = input.clone();
            let scope = scope.clone();
            Box::pin(async move {
                let projected = actor.projection();
                let company = projected.company_id.as_str().to_owned();
                let user_id = projected.user_id.as_str().to_owned();
                let actor_person_id = actor_person(connection, &company, &user_id).await?;
                let power_kinds = match actor_person_id.as_deref() {
                    Some(person) => {
                        let rows = sqlx::query(SQL_POWER_KINDS)
                            .bind(company.as_str())
                            .bind(company.as_str())
                            .bind(person)
                            .bind(now)
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        let mut kinds = Vec::with_capacity(rows.len());
                        for row in &rows {
                            kinds.push(
                                row.try_get::<String, _>("kind")
                                    .map_err(|_| unavailable())?,
                            );
                        }
                        kinds
                    }
                    None => Vec::new(),
                };
                let seat_version = {
                    let row = sqlx::query(SQL_SEAT)
                        .bind(company.as_str())
                        .bind(input.kind.as_str())
                        .bind(scope.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    match row {
                        Some(row) => row
                            .try_get::<i64, _>("version")
                            .map_err(|_| unavailable())?,
                        None => 0,
                    }
                };
                let department_active = if input.kind == "head" {
                    sqlx::query(SQL_DEPARTMENT_ACTIVE)
                        .bind(scope.as_str())
                        .bind(company.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?
                        .is_some()
                } else {
                    false
                };
                let position_valid = match input.position_id.as_deref() {
                    Some(position) => {
                        sqlx::query(SQL_POSITION_VALID)
                            .bind(position)
                            .bind(company.as_str())
                            .bind(input.kind.as_str())
                            .bind(input.kind.as_str())
                            .bind(scope.as_str())
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?
                            .is_some()
                    }
                    None => false,
                };
                let self_ceo_probe = input.kind == "ceo"
                    && owner_identity(&actor)
                    && input.person_id.is_some()
                    && actor_person_id.is_some()
                    && actor_person_id == input.person_id;
                let appointee_user_id = match input.person_id.as_deref() {
                    Some(person) => {
                        let position = input.position_id.as_deref();
                        let row = sqlx::query(SQL_APPOINTEE)
                            .bind(person)
                            .bind(company.as_str())
                            .bind(position)
                            .bind(position)
                            .bind(self_ceo_probe)
                            .bind(input.kind.as_str())
                            .bind(scope.as_str())
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        match row {
                            Some(row) => Some(
                                row.try_get::<String, _>("id")
                                    .map_err(|_| unavailable())?,
                            ),
                            None => None,
                        }
                    }
                    None => None,
                };
                let appointee_staff = match appointee_user_id.as_deref() {
                    Some(user) => {
                        let roster = roster_counts(connection, &company, now).await?;
                        staff_check(&roster, user)
                    }
                    None => StaffCheck::Missing,
                };
                Ok(ChangeFacts {
                    actor_person_id,
                    power_kinds,
                    seat_version,
                    department_active,
                    position_valid,
                    appointee_user_id,
                    appointee_staff,
                })
            })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }

    fn read_publish<'a>(
        &'a self,
        actor: &'a AuthorityWriteActor,
        input: &'a FlowInput,
        now: i64,
    ) -> PublishFuture<'a> {
        let actor = actor.clone();
        let input = input.clone();
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let input = input.clone();
            Box::pin(async move {
                let projected = actor.projection();
                let company = projected.company_id.as_str().to_owned();
                let user_id = projected.user_id.as_str().to_owned();
                let roster = roster_counts(connection, &company, now).await?;
                let actor_person_id = actor_person(connection, &company, &user_id).await?;
                let head_person_id =
                    seat_person(connection, &company, "head", &input.department_id).await?;
                let ceo_person_id =
                    seat_person(connection, &company, "ceo", &company).await?;
                let department_active = sqlx::query(SQL_DEPARTMENT_ACTIVE)
                    .bind(input.department_id.as_str())
                    .bind(company.as_str())
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?
                    .is_some();
                let flow_version = {
                    let row = sqlx::query(SQL_FLOW_VERSION)
                        .bind(company.as_str())
                        .bind(input.department_id.as_str())
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    row.try_get::<i64, _>("version")
                        .map_err(|_| unavailable())?
                };
                let mut selector_users = Vec::with_capacity(input.steps.len());
                let mut selector_staff = Vec::with_capacity(input.steps.len());
                let mut position_valid = Vec::with_capacity(input.steps.len());
                for step in &input.steps {
                    match step {
                        FlowSelector::Person(person) => {
                            let row = sqlx::query(SQL_SELECTOR_USER)
                                .bind(person.as_str())
                                .bind(company.as_str())
                                .fetch_optional(&mut *connection)
                                .await
                                .map_err(|_| unavailable())?;
                            let user = match row {
                                Some(row) => Some(
                                    row.try_get::<String, _>("user_id")
                                        .map_err(|_| unavailable())?,
                                ),
                                None => None,
                            };
                            selector_staff.push(match user.as_deref() {
                                Some(found) => staff_check(&roster, found),
                                None => StaffCheck::Missing,
                            });
                            selector_users.push(user);
                            position_valid.push(false);
                        }
                        FlowSelector::Position(position) => {
                            let valid = sqlx::query(SQL_POSITION_VALID)
                                .bind(position.as_str())
                                .bind(company.as_str())
                                .bind("flow")
                                .bind("flow")
                                .bind(input.department_id.as_str())
                                .fetch_optional(&mut *connection)
                                .await
                                .map_err(|_| unavailable())?
                                .is_some();
                            selector_users.push(None);
                            selector_staff.push(StaffCheck::Missing);
                            position_valid.push(valid);
                        }
                    }
                }
                Ok(PublishFacts {
                    actor_active: staff_check(&roster, &user_id) == StaffCheck::Active,
                    actor_person_id,
                    head_person_id,
                    ceo_person_id,
                    department_active,
                    flow_version,
                    selector_users,
                    selector_staff,
                    position_valid,
                })
            })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }

    fn commit_change<'a>(
        &'a self,
        actor: &'a AuthorityWriteActor,
        key: &'a str,
        input: &'a AppointmentInput,
        scope: &'a str,
        plan: &'a ChangePlan,
        now: i64,
    ) -> CommitFuture<'a> {
        let actor = actor.clone();
        let key = key.to_owned();
        let input = input.clone();
        let scope = scope.to_owned();
        let plan = plan.clone();
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let key = key.clone();
            let input = input.clone();
            let scope = scope.clone();
            let plan = plan.clone();
            Box::pin(async move {
                let projected = actor.projection();
                let company = projected.company_id.as_str().to_owned();
                let user_id = projected.user_id.as_str().to_owned();
                let assignment_id = projected.assignment_id.as_str().to_owned();
                let operation = "authority.appointment.change";
                let record_id = format!("{}:{}", input.kind, scope);
                let hash = fingerprint(&actor, operation, &record_id, &input.json())?;
                if let Some(prior) =
                    receipt_row(connection, &actor, &key, operation, &record_id, &hash).await?
                {
                    return Ok(prior);
                }
                let power_ok = if plan.power == "owner" {
                    let row = sqlx::query_with(sqlx::AssertSqlSafe(format!("SELECT {SQL_OWNER_POWER_GUARD} AS ok")), sqlx::postgres::PgArguments::default())
                        .bind(assignment_id.as_str())
                        .bind(user_id.as_str())
                        .bind(company.as_str())
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    row.try_get::<bool, _>("ok").map_err(|_| unavailable())?
                } else {
                    let row = sqlx::query_with(sqlx::AssertSqlSafe(format!("SELECT {SQL_HOLDER_GUARD} AS ok")), sqlx::postgres::PgArguments::default())
                        .bind(company.as_str())
                        .bind(company.as_str())
                        .bind(plan.power)
                        .bind(user_id.as_str())
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    row.try_get::<bool, _>("ok").map_err(|_| unavailable())?
                };
                if !power_ok {
                    return Err(PgTransactionError::Business(authority_changed()));
                }
                let version_ok = {
                    let row = sqlx::query_with(sqlx::AssertSqlSafe(format!(
                        "SELECT ({SQL_APPOINTMENT_VERSION_GUARD}) AS ok"
                    )), sqlx::postgres::PgArguments::default())
                    .bind(input.expected_version)
                    .bind(company.as_str())
                    .bind(input.kind.as_str())
                    .bind(scope.as_str())
                    .bind(company.as_str())
                    .bind(input.kind.as_str())
                    .bind(scope.as_str())
                    .bind(input.expected_version)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?;
                    row.try_get::<bool, _>("ok").map_err(|_| unavailable())?
                };
                if !version_ok {
                    return Err(PgTransactionError::Business(BusinessError::new(
                        FailureKind::Conflict,
                        "VERSION_CONFLICT",
                        "The appointment changed. Reload it before editing.",
                    )));
                }
                sqlx::query(SQL_SEAT_UPSERT)
                    .bind(company.as_str())
                    .bind(input.kind.as_str())
                    .bind(scope.as_str())
                    .bind(plan.version)
                    .bind(input.position_id.as_deref())
                    .bind(input.person_id.as_deref())
                    .bind(plan.effective_at)
                    .execute(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?;
                sqlx::query(SQL_APPOINTMENT_INSERT)
                    .bind(format!("appointment-{key}"))
                    .bind(company.as_str())
                    .bind(input.kind.as_str())
                    .bind(scope.as_str())
                    .bind(plan.version)
                    .bind(input.position_id.as_deref())
                    .bind(input.person_id.as_deref())
                    .bind(plan.effective_at)
                    .bind(user_id.as_str())
                    .bind(input.reason.as_str())
                    .bind(key.as_str())
                    .bind(now)
                    .execute(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?;
                if plan.self_ceo {
                    sqlx::query(SQL_SELF_CEO)
                        .bind(now)
                        .bind(input.position_id.as_deref())
                        .bind(company.as_str())
                        .bind(input.person_id.as_deref())
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                }
                if input.kind == "head" && input.person_id.is_some() {
                    sqlx::query(SQL_HEAD_UPSERT)
                        .bind(scope.as_str())
                        .bind(company.as_str())
                        .bind(input.person_id.as_deref())
                        .bind(plan.version)
                        .bind(user_id.as_str())
                        .bind(now)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                }
                let result = json!({
                    "kind": input.kind,
                    "scopeId": scope,
                    "version": plan.version,
                    "personId": input.person_id,
                    "positionId": input.position_id,
                });
                let event_scope = CommandEventScope {
                    company_id: projected.company_id.clone(),
                    branch_id: CommandField::Null,
                    department_id: if input.kind == "head" {
                        CommandField::Value(scope.clone())
                    } else {
                        CommandField::Null
                    },
                };
                save_receipt(
                    connection,
                    &actor,
                    &key,
                    operation,
                    &record_id,
                    &hash,
                    &result,
                    plan.version,
                    &event_scope,
                    now,
                )
                .await?;
                Ok(result)
            })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }

    fn commit_publish<'a>(
        &'a self,
        actor: &'a AuthorityWriteActor,
        key: &'a str,
        input: &'a FlowInput,
        plan: &'a PublishPlan,
        now: i64,
    ) -> CommitFuture<'a> {
        let actor = actor.clone();
        let key = key.to_owned();
        let input = input.clone();
        let plan = plan.clone();
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let key = key.clone();
            let input = input.clone();
            let plan = plan.clone();
            Box::pin(async move {
                let projected = actor.projection();
                let company = projected.company_id.as_str().to_owned();
                let user_id = projected.user_id.as_str().to_owned();
                let operation = "department.flow.publish";
                let record_id = input.department_id.clone();
                let hash = fingerprint(&actor, operation, &record_id, &input.json())?;
                if let Some(prior) =
                    receipt_row(connection, &actor, &key, operation, &record_id, &hash).await?
                {
                    return Ok(prior);
                }
                let publisher_scope = if plan.authority == "head" {
                    input.department_id.clone()
                } else {
                    company.clone()
                };
                let publisher_ok = {
                    let row = sqlx::query_with(sqlx::AssertSqlSafe(format!("SELECT {SQL_PUBLISHER_GUARD} AS ok")), sqlx::postgres::PgArguments::default())
                        .bind(company.as_str())
                        .bind(plan.authority)
                        .bind(publisher_scope.as_str())
                        .bind(user_id.as_str())
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    row.try_get::<bool, _>("ok").map_err(|_| unavailable())?
                };
                if !publisher_ok {
                    return Err(PgTransactionError::Business(authority_changed()));
                }
                let version_ok = {
                    let row = sqlx::query_with(sqlx::AssertSqlSafe(format!(
                        "SELECT {SQL_FLOW_VERSION_GUARD} AS ok"
                    )), sqlx::postgres::PgArguments::default())
                    .bind(company.as_str())
                    .bind(input.department_id.as_str())
                    .bind(input.expected_version)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?;
                    row.try_get::<bool, _>("ok").map_err(|_| unavailable())?
                };
                if !version_ok {
                    return Err(PgTransactionError::Business(BusinessError::new(
                        FailureKind::Conflict,
                        "VERSION_CONFLICT",
                        "The flow changed. Reload it before publishing.",
                    )));
                }
                let steps_json = Value::Array(
                    input
                        .steps
                        .iter()
                        .map(|step| match step {
                            FlowSelector::Person(person) => {
                                json!({"kind": "person", "personId": person})
                            }
                            FlowSelector::Position(position) => {
                                json!({"kind": "position", "positionId": position})
                            }
                        })
                        .collect(),
                )
                .to_string();
                sqlx::query(SQL_FLOW_INSERT)
                    .bind(format!("department-flow-{key}"))
                    .bind(company.as_str())
                    .bind(input.department_id.as_str())
                    .bind(plan.version)
                    .bind(steps_json.as_str())
                    .bind(user_id.as_str())
                    .bind(input.reason.as_str())
                    .bind(key.as_str())
                    .bind(now)
                    .execute(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?;
                let result = json!({
                    "departmentId": input.department_id,
                    "version": plan.version,
                    "steps": input.steps.iter().map(|step| match step {
                        FlowSelector::Person(person) => json!({"kind": "person", "personId": person}),
                        FlowSelector::Position(position) => json!({"kind": "position", "positionId": position}),
                    }).collect::<Vec<_>>(),
                });
                let event_scope = CommandEventScope {
                    company_id: projected.company_id.clone(),
                    branch_id: CommandField::Null,
                    department_id: CommandField::Value(input.department_id.clone()),
                };
                save_receipt(
                    connection,
                    &actor,
                    &key,
                    operation,
                    &record_id,
                    &hash,
                    &result,
                    plan.version,
                    &event_scope,
                    now,
                )
                .await?;
                Ok(result)
            })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, UserId};
    use std::sync::Mutex;

    fn actor() -> AuthorityWriteActor {
        OrganizationCommandActor {
            holding_id: HoldingId::new("holding-1").unwrap(),
            command: crate::application::organization_nodes::OrganizationCommand {
                user_id: UserId::new("user-1").unwrap(),
                assignment_id: AssignmentId::new("assignment-1").unwrap(),
                role: "holding_owner".into(),
                company_id: CompanyId::new("acme-co").unwrap(),
                branch_id: None,
                department_id: None,
                authority: None,
                iam_json: "{}".into(),
                assignment_scope_kind: "holding".into(),
                assignment_scope_node_id: None,
            },
            modules: Vec::new(),
            permissions: Vec::new(),
        }
    }

    fn appointment() -> AppointmentInput {
        parse_appointment(&json!({
            "kind": "head",
            "departmentId": "dept-1",
            "positionId": "pos-1",
            "personId": "person-1",
            "expectedVersion": 2,
            "reason": "Rotate the department head"
        }))
        .unwrap()
    }

    fn flow() -> FlowInput {
        parse_flow(&json!({
            "departmentId": "dept-1",
            "expectedVersion": 3,
            "steps": [{"kind": "person", "personId": "person-1"}],
            "reason": "Publish the acting route"
        }))
        .unwrap()
    }

    fn change_facts() -> ChangeFacts {
        ChangeFacts {
            actor_person_id: Some("person-owner".into()),
            power_kinds: Vec::new(),
            seat_version: 2,
            department_active: true,
            position_valid: true,
            appointee_user_id: Some("user-2".into()),
            appointee_staff: StaffCheck::Active,
        }
    }

    fn publish_facts() -> PublishFacts {
        PublishFacts {
            actor_person_id: Some("person-1".into()),
            head_person_id: Some("person-1".into()),
            ceo_person_id: None,
            actor_active: true,
            department_active: true,
            flow_version: 3,
            selector_users: vec![Some("user-2".into())],
            selector_staff: vec![StaffCheck::Active],
            position_valid: vec![false],
        }
    }

    #[test]
    fn parsers_mirror_the_retained_schemas() {
        let input = appointment();
        assert_eq!(input.kind, "head");
        assert_eq!(input.department_id.as_deref(), Some("dept-1"));
        assert_eq!(input.expected_version, 2);
        // Reason is trimmed before the length check.
        let trimmed = parse_appointment(&json!({
            "kind": "hr", "departmentId": null, "positionId": null, "personId": null,
            "expectedVersion": 0, "reason": "  Appoint HR lead  "
        }))
        .unwrap();
        assert_eq!(trimmed.reason, "Appoint HR lead");
        // Short reason, unknown kind, missing nullable key, bad version fail.
        for raw in [
            json!({"kind": "hr", "positionId": null, "personId": null, "expectedVersion": 0, "reason": "ab"}),
            json!({"kind": "boss", "positionId": null, "personId": null, "expectedVersion": 0, "reason": "Valid reason"}),
            json!({"kind": "hr", "personId": null, "expectedVersion": 0, "reason": "Valid reason"}),
            json!({"kind": "hr", "positionId": null, "personId": null, "expectedVersion": -1, "reason": "Valid reason"}),
        ] {
            assert!(parse_appointment(&raw).is_err(), "{raw}");
        }
        // Flow: empty steps and unknown selector kind fail.
        assert!(parse_flow(&json!({
            "departmentId": "dept-1", "expectedVersion": 0, "steps": [], "reason": "Valid reason"
        }))
        .is_err());
        assert!(parse_flow(&json!({
            "departmentId": "dept-1", "expectedVersion": 0,
            "steps": [{"kind": "team", "personId": "p1"}], "reason": "Valid reason"
        }))
        .is_err());
    }

    #[test]
    fn scope_effective_window_and_pure_cores() {
        let mut input = appointment();
        assert_eq!(appointment_scope(&input, "acme-co").unwrap(), "dept-1");
        input.department_id = None;
        assert_eq!(
            appointment_scope(&input, "acme-co").unwrap_err().code,
            "APPOINTMENT_SCOPE"
        );
        input.kind = "hr".into();
        input.department_id = Some("dept-1".into());
        assert_eq!(
            appointment_scope(&input, "acme-co").unwrap_err().code,
            "APPOINTMENT_SCOPE"
        );
        input.department_id = None;
        assert_eq!(appointment_scope(&input, "acme-co").unwrap(), "acme-co");
        // Effective-at window: now, or within five minutes past.
        let mut timed = appointment();
        assert_eq!(appointment_effective_at(&timed, 1_000_000).unwrap(), 1_000_000);
        timed.effective_at = Some(999_000);
        assert_eq!(appointment_effective_at(&timed, 1_000_000).unwrap(), 999_000);
        timed.effective_at = Some(100_000);
        assert_eq!(
            appointment_effective_at(&timed, 1_000_000).unwrap_err().code,
            "EFFECTIVE_AT_INVALID"
        );
        // Power and publisher cores.
        assert_eq!(authority_power(true, None, &[], "ceo"), Some("owner"));
        assert_eq!(
            authority_power(false, Some("p"), &["ceo".into()], "head"),
            Some("ceo")
        );
        assert_eq!(
            authority_power(false, Some("p"), &["ceo".into()], "ceo"),
            None
        );
        assert_eq!(
            authority_power(false, Some("p"), &["hr".into()], "head"),
            Some("hr")
        );
        assert_eq!(
            flow_publisher(Some("p"), Some("p"), None, true),
            Some("head")
        );
        assert_eq!(
            flow_publisher(Some("p"), None, Some("p"), true),
            Some("ceo")
        );
        assert_eq!(flow_publisher(Some("p"), Some("q"), Some("p"), true), None);
        assert_eq!(flow_publisher(Some("p"), Some("p"), None, false), None);
        // Duplicate selectors.
        let dup = vec![
            FlowSelector::Person("p1".into()),
            FlowSelector::Person("p1".into()),
        ];
        assert_eq!(
            unique_flow_selectors(&dup).unwrap_err().code,
            "DUPLICATE_APPROVER"
        );
    }

    #[test]
    fn decide_change_error_order() {
        let input = appointment();
        // No power.
        let mut facts = change_facts();
        facts.actor_person_id = Some("person-x".into());
        assert_eq!(
            decide_change(&facts, false, &input, 1_000).unwrap_err().code,
            "APPOINTMENT_AUTHORITY"
        );
        // Owner identity grants power without a person row.
        let plan = decide_change(&facts, true, &input, 1_000).unwrap();
        assert_eq!(plan.power, "owner");
        assert_eq!(plan.version, 3);
        // Version conflict.
        let mut facts = change_facts();
        facts.seat_version = 5;
        assert_eq!(
            decide_change(&facts, true, &input, 1_000).unwrap_err().code,
            "VERSION_CONFLICT"
        );
        // Head department missing.
        let mut facts = change_facts();
        facts.department_active = false;
        assert_eq!(
            decide_change(&facts, true, &input, 1_000).unwrap_err().code,
            "DEPARTMENT_NOT_FOUND"
        );
        // Invalid position.
        let mut facts = change_facts();
        facts.position_valid = false;
        assert_eq!(
            decide_change(&facts, true, &input, 1_000).unwrap_err().code,
            "POSITION_INVALID"
        );
        // Appointee without account, then without active engagement.
        let mut facts = change_facts();
        facts.appointee_user_id = None;
        assert_eq!(
            decide_change(&facts, true, &input, 1_000).unwrap_err().code,
            "APPOINTEE_UNAVAILABLE"
        );
        let mut facts = change_facts();
        facts.appointee_staff = StaffCheck::Multiple;
        let error = decide_change(&facts, true, &input, 1_000).unwrap_err();
        assert_eq!(error.code, "STAFF_LINK_REQUIRED");
        assert!(error.message.starts_with("Multiple active engagements"));
        // CEO appointment requires a position; self-CEO only for owner-self.
        let mut ceo = appointment();
        ceo.kind = "ceo".into();
        ceo.department_id = None;
        ceo.position_id = None;
        ceo.person_id = Some("person-owner".into());
        let mut facts = change_facts();
        facts.appointee_user_id = Some("user-1".into());
        assert_eq!(
            decide_change(&facts, true, &ceo, 1_000).unwrap_err().code,
            "CEO_POSITION_REQUIRED"
        );
        ceo.position_id = Some("pos-ceo".into());
        facts.position_valid = true;
        let plan = decide_change(&facts, true, &ceo, 1_000).unwrap();
        assert!(plan.self_ceo);
    }

    #[test]
    fn decide_publish_error_order() {
        let input = flow();
        let mut facts = publish_facts();
        facts.head_person_id = Some("person-other".into());
        facts.ceo_person_id = Some("person-other".into());
        assert_eq!(
            decide_publish(&facts, &input).unwrap_err().code,
            "DEPARTMENT_HEAD_REQUIRED"
        );
        let mut facts = publish_facts();
        facts.department_active = false;
        assert_eq!(
            decide_publish(&facts, &input).unwrap_err().code,
            "DEPARTMENT_NOT_FOUND"
        );
        let mut facts = publish_facts();
        facts.flow_version = 9;
        assert_eq!(
            decide_publish(&facts, &input).unwrap_err().code,
            "VERSION_CONFLICT"
        );
        let mut dup = flow();
        dup.steps = vec![
            FlowSelector::Person("p1".into()),
            FlowSelector::Person("p1".into()),
        ];
        let mut facts = publish_facts();
        facts.selector_users = vec![Some("u".into()), Some("u".into())];
        facts.selector_staff = vec![StaffCheck::Active, StaffCheck::Active];
        facts.position_valid = vec![false, false];
        assert_eq!(
            decide_publish(&facts, &dup).unwrap_err().code,
            "DUPLICATE_APPROVER"
        );
        // Person selector without account; position selector invalid.
        let mut facts = publish_facts();
        facts.selector_users = vec![None];
        assert_eq!(
            decide_publish(&facts, &input).unwrap_err().code,
            "APPROVER_UNAVAILABLE"
        );
        let mut by_position = flow();
        by_position.steps = vec![FlowSelector::Position("pos-1".into())];
        let mut facts = publish_facts();
        facts.selector_users = vec![None];
        facts.selector_staff = vec![StaffCheck::Missing];
        facts.position_valid = vec![false];
        assert_eq!(
            decide_publish(&facts, &by_position).unwrap_err().code,
            "POSITION_INVALID"
        );
        // Happy path: appointed head publishes.
        let plan = decide_publish(&publish_facts(), &input).unwrap();
        assert_eq!(plan.authority, "head");
        assert_eq!(plan.version, 4);
        // CEO publishes only while the head seat is vacant.
        let mut facts = publish_facts();
        facts.head_person_id = None;
        facts.ceo_person_id = Some("person-1".into());
        assert_eq!(decide_publish(&facts, &input).unwrap().authority, "ceo");
    }

    struct FakeStore {
        calls: Mutex<Vec<&'static str>>,
        replay_result: Option<Value>,
        change: ChangeFacts,
        publish: PublishFacts,
    }

    impl FakeStore {
        fn record(&self, stage: &'static str) {
            self.calls.lock().unwrap().push(stage);
        }
    }

    impl AuthorityWriteStore for FakeStore {
        fn replay<'a>(
            &'a self,
            _actor: &'a AuthorityWriteActor,
            _key: &'a str,
            _operation: &'a str,
            _record_id: &'a str,
            _input: &'a Value,
        ) -> ReplayFuture<'a> {
            self.record("replay");
            let result = self.replay_result.clone();
            Box::pin(async move { Ok(result) })
        }

        fn read_change<'a>(
            &'a self,
            _actor: &'a AuthorityWriteActor,
            _input: &'a AppointmentInput,
            _scope: &'a str,
            _now: i64,
        ) -> ChangeFuture<'a> {
            self.record("read_change");
            let facts = self.change.clone();
            Box::pin(async move { Ok(facts) })
        }

        fn read_publish<'a>(
            &'a self,
            _actor: &'a AuthorityWriteActor,
            _input: &'a FlowInput,
            _now: i64,
        ) -> PublishFuture<'a> {
            self.record("read_publish");
            let facts = self.publish.clone();
            Box::pin(async move { Ok(facts) })
        }

        fn commit_change<'a>(
            &'a self,
            _actor: &'a AuthorityWriteActor,
            _key: &'a str,
            input: &'a AppointmentInput,
            scope: &'a str,
            plan: &'a ChangePlan,
            _now: i64,
        ) -> CommitFuture<'a> {
            self.record("commit_change");
            let result = json!({
                "kind": input.kind, "scopeId": scope, "version": plan.version,
                "personId": input.person_id, "positionId": input.position_id,
            });
            Box::pin(async move { Ok(result) })
        }

        fn commit_publish<'a>(
            &'a self,
            _actor: &'a AuthorityWriteActor,
            _key: &'a str,
            input: &'a FlowInput,
            plan: &'a PublishPlan,
            _now: i64,
        ) -> CommitFuture<'a> {
            self.record("commit_publish");
            let department_id = input.department_id.clone();
            let version = plan.version;
            Box::pin(async move {
                Ok(json!({"departmentId": department_id, "version": version}))
            })
        }
    }

    #[tokio::test]
    async fn handlers_replay_then_decide_then_commit() {
        let actor = actor();
        let store = FakeStore {
            calls: Mutex::new(Vec::new()),
            replay_result: None,
            change: change_facts(),
            publish: publish_facts(),
        };
        let raw = json!({
            "kind": "head", "departmentId": "dept-1", "positionId": "pos-1",
            "personId": "person-1", "expectedVersion": 2,
            "reason": "Rotate the department head"
        });
        let value =
            handle_change_appointment(&store, &actor, &raw, "idem-key-0001", 1_700).await.unwrap();
        assert_eq!(value["data"]["version"], 3);
        assert_eq!(value["data"]["scopeId"], "dept-1");
        assert_eq!(
            store.calls.lock().unwrap().as_slice(),
            ["replay", "read_change", "commit_change"]
        );
        // Replay hit short-circuits facts and commit.
        let replaying = FakeStore {
            calls: Mutex::new(Vec::new()),
            replay_result: Some(json!({"kind": "head", "version": 3})),
            change: change_facts(),
            publish: publish_facts(),
        };
        let value =
            handle_change_appointment(&replaying, &actor, &raw, "idem-key-0001", 1_700).await.unwrap();
        assert_eq!(value["data"]["version"], 3);
        assert_eq!(replaying.calls.lock().unwrap().as_slice(), ["replay"]);
        // Flow publish happy path.
        let flow_raw = json!({
            "departmentId": "dept-1", "expectedVersion": 3,
            "steps": [{"kind": "person", "personId": "person-1"}],
            "reason": "Publish the acting route"
        });
        let value =
            handle_publish_flow(&store, &actor, &flow_raw, "idem-key-0002", 1_700).await.unwrap();
        assert_eq!(value["data"]["version"], 4);
        // Invalid keys fail before any stage.
        let before = store.calls.lock().unwrap().len();
        assert_eq!(
            handle_change_appointment(&store, &actor, &raw, "short", 1_700)
                .await
                .unwrap_err()
                .code,
            "COMMAND_KEY_REQUIRED"
        );
        assert_eq!(store.calls.lock().unwrap().len(), before);
    }

    #[test]
    fn receipt_binding_rejects_cross_user_company_operation() {
        let authority = r#"{"role":"holding_owner","assignmentId":"assignment-1","companyId":"acme-co"}"#;
        let bound = |operation: &str, actor: &str, record: &str, saved: Option<&str>| {
            receipt_bound(
                operation,
                actor,
                record,
                saved,
                "user-1",
                "acme-co",
                "authority.appointment.change",
                "head:dept-1",
            )
        };
        assert!(bound(
            "authority.appointment.change",
            "user-1",
            "head:dept-1",
            Some(authority)
        ));
        assert!(!bound(
            "authority.appointment.change",
            "user-2",
            "head:dept-1",
            Some(authority)
        ));
        assert!(!bound(
            "department.flow.publish",
            "user-1",
            "head:dept-1",
            Some(authority)
        ));
        assert!(!bound(
            "authority.appointment.change",
            "user-1",
            "head:dept-2",
            Some(authority)
        ));
        assert!(!bound(
            "authority.appointment.change",
            "user-1",
            "head:dept-1",
            Some(r#"{"companyId":"other-co"}"#)
        ));
        assert!(!bound(
            "authority.appointment.change",
            "user-1",
            "head:dept-1",
            None
        ));
    }

    #[test]
    fn owner_statements_are_company_keyed_sqlx_binds() {
        for statement in [
            SQL_SEAT,
            SQL_DEPARTMENT_ACTIVE,
            SQL_POSITION_VALID,
            SQL_FLOW_VERSION,
            SQL_APPOINTEE,
            SQL_SELECTOR_USER,
        ] {
            assert!(
                statement.trim_start().to_ascii_uppercase().starts_with("SELECT"),
                "read must be SELECT-only: {statement}"
            );
            assert!(!statement.contains('?'), "binds must be sqlx placeholders");
        }
        for statement in [
            SQL_SEAT_UPSERT,
            SQL_APPOINTMENT_INSERT,
            SQL_HEAD_UPSERT,
            SQL_FLOW_INSERT,
            SQL_SELF_CEO,
        ] {
            assert!(!statement.contains('?'), "binds must be sqlx placeholders");
        }
        assert!(SQL_SEAT_UPSERT.contains("authority_seats"));
        assert!(SQL_APPOINTMENT_INSERT.contains("'explicit'"));
        assert!(SQL_FLOW_INSERT.contains("CAST($5 AS text)::jsonb"));
        assert!(SQL_OWNER_POWER_GUARD.contains("holding_owner"));
        assert!(SQL_HOLDER_GUARD.contains("iam_same_person"));
        assert!(SQL_PUBLISHER_GUARD.contains("flow") || SQL_PUBLISHER_GUARD.contains("authority_seats"));
    }
}

