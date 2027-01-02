//! Native owner handler for `POST /authority/flows/preview`.
//!
//! Successor of the retained TS `previewDepartmentFlow`
//! (`adapters/department-authority-reads.ts` →
//! `application/department-authority.ts` `preview`/`publisher`/
//! `departmentRoute(proposed)`): a read-only simulation of a proposed
//! department flow. The actor may preview only when [`publisher`] holds;
//! the stored flow version must still equal `expectedVersion`. The
//! projection resolves every proposed step against the Company staff
//! roster, then re-runs the retained department route for each roster
//! member of the department with the proposed steps.
//!
//! Owner SQL executes here over one unit: the roster is the
//! `operations_rd_staff_people` registry statement (operations-owned
//! text, `$n` bind form, department/level filters NULL), the actor
//! person is the people-payroll lane-7 `SQL_AUTHORITY_ACTOR` lookup,
//! and seat/flow-version/policy are the Organization registry kinds
//! `dept_auth_read_seat`, `dept_auth_read_flow_version` and
//! `dept_auth_read_policy` (`organization_owner_write.rs`). The TS
//! publisher `activeStaff` check and the per-requester `activeStaff`
//! resolution derive from the same-tx roster (exactly one row per
//! user), so every fact is one consistent snapshot. No lock, command,
//! receipt or write is taken: preview never required an
//! `Idempotency-Key` and never mutates.
use crate::authority::r3_authority_adapter::envelope;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value, json};
use sqlx::{Column, Row};
use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;
use std::time::{SystemTime, UNIX_EPOCH};

/// One proposed flow selector (`departmentFlowInput.steps` entry).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FlowSelector {
    Person(String),
    Position(String),
}

impl FlowSelector {
    fn matches(&self, person: &PersonFact) -> bool {
        match self {
            Self::Person(person_id) => person.person_id == *person_id,
            Self::Position(position_id) => person.position_id.as_deref() == Some(position_id),
        }
    }

    fn json(&self) -> Value {
        match self {
            Self::Person(person_id) => json!({"kind": "person", "personId": person_id}),
            Self::Position(position_id) => {
                json!({"kind": "position", "positionId": position_id})
            }
        }
    }
}

/// Validated `departmentFlowInput`. `reason` is validated exactly as
/// the retained schema requires and then unused, as in TS preview.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FlowPreviewInput {
    pub department_id: String,
    pub expected_version: i64,
    pub steps: Vec<FlowSelector>,
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Provide a complete department flow preview request.",
    )
}

fn bounded_id(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?;
    let length = text.chars().count();
    (1..=180).contains(&length).then(|| text.to_owned())
}

/// Replicates the retained `departmentFlowInput` Zod schema, including
/// unknown-key stripping (the schema is not `.strict()`).
pub fn parse_flow_preview(raw: &Value) -> Result<FlowPreviewInput, BusinessError> {
    let object = raw.as_object().ok_or_else(request_invalid)?;
    let department_id = bounded_id(object.get("departmentId")).ok_or_else(request_invalid)?;
    let expected_version = match object.get("expectedVersion") {
        Some(Value::Number(number)) => match number.as_i64() {
            Some(version) if version >= 0 => version,
            _ => return Err(request_invalid()),
        },
        _ => return Err(request_invalid()),
    };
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
    let reason = object
        .get("reason")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| (3..=1000).contains(&text.chars().count()))
        .ok_or_else(request_invalid)?;
    let _ = reason;
    Ok(FlowPreviewInput {
        department_id,
        expected_version,
        steps,
    })
}

/// Verified WorkContext facts the preview decides on. Composition
/// supplies them from the session; no role/scope is inferred here.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FlowPreviewActor {
    pub company_id: String,
    pub user_id: String,
}

/// One consistent read of every fact the projection consumes.
#[derive(Clone, Debug)]
pub struct FlowPreviewFacts {
    /// `operations_rd_staff_people` rows (Company staff roster).
    pub roster: Vec<Value>,
    /// `SQL_AUTHORITY_ACTOR` person id for the actor, if any.
    pub actor_person_id: Option<String>,
    /// `dept_auth_read_seat` head person for the department, if any.
    pub head_person_id: Option<String>,
    /// `dept_auth_read_seat` CEO person for the Company, if any.
    pub ceo_person_id: Option<String>,
    /// `dept_auth_read_flow_version` current published version.
    pub flow_version: i64,
    /// `dept_auth_read_policy` `steps_json`, or `[]` when unpublished.
    pub previous_steps: Value,
}

pub type FlowPreviewFuture<'a> =
    Pin<Box<dyn Future<Output = Result<FlowPreviewFacts, BusinessError>> + Send + 'a>>;

/// Owner reader. [`PgAuthorityFlowPreviewRead`] is the Postgres
/// implementation; tests may inject any bounded implementation.
pub trait AuthorityFlowPreviewRead: Send + Sync {
    fn read<'a>(
        &'a self,
        company: &'a str,
        department: &'a str,
        user_id: &'a str,
    ) -> FlowPreviewFuture<'a>;
}

/// Roster row narrowed to the columns the retained preview consumes
/// (engagement identity/version and level name/rank ride along in the
/// roster rows unused, as the retained preview never reads them).
#[derive(Clone, Debug)]
struct PersonFact {
    user_id: String,
    person_id: String,
    legal_name: String,
    department_id: Option<String>,
    position_id: Option<String>,
    level_number: Option<i64>,
    manager_person_id: Option<String>,
}

fn person_fact(row: &Value) -> Option<PersonFact> {
    Some(PersonFact {
        user_id: row.get("user_id")?.as_str()?.to_owned(),
        person_id: row.get("person_id")?.as_str()?.to_owned(),
        legal_name: row.get("legal_name").and_then(Value::as_str).unwrap_or("").to_owned(),
        department_id: row.get("department_id").and_then(Value::as_str).map(str::to_owned),
        position_id: row.get("position_id").and_then(Value::as_str).map(str::to_owned),
        level_number: row.get("level_number").and_then(Value::as_i64),
        manager_person_id: row.get("manager_person_id").and_then(Value::as_str).map(str::to_owned),
    })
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

/// Retained `authorityReportingChain`: manager chain, nearest first.
/// Returns the blocker message for retained cycle/unavailable errors.
fn reporting_chain<'a>(
    people: &'a [PersonFact],
    person_id: &str,
) -> Result<Vec<&'a PersonFact>, String> {
    let mut chain = Vec::new();
    let mut seen: HashSet<String> = HashSet::from([person_id.to_owned()]);
    let mut next = people
        .iter()
        .find(|person| person.person_id == person_id)
        .and_then(|person| person.manager_person_id.clone());
    while let Some(manager_id) = next {
        if !seen.insert(manager_id.clone()) {
            return Err("A reporting cycle must be corrected before submission.".to_owned());
        }
        let matches: Vec<_> = people
            .iter()
            .filter(|person| person.person_id == manager_id)
            .collect();
        if matches.len() != 1 {
            return Err("The reporting manager needs one active engagement and account.".to_owned());
        }
        chain.push(matches[0]);
        next = matches[0].manager_person_id.clone();
        if chain.len() > 100 {
            return Err("A reporting cycle must be corrected before submission.".to_owned());
        }
    }
    Ok(chain)
}

/// Retained `departmentRoute(user, [], proposed)` reduced to the facts
/// the preview simulation exposes: resolved reviewer user ids, or the
/// retained blocker text. Retained `activeStaff` failure (missing or
/// ambiguous requester) propagates, exactly as the TS lookup throws
/// before the route `try` block.
fn route_with_proposed(
    people: &[PersonFact],
    facts: &FlowPreviewFacts,
    requester_user_id: &str,
    proposed: &[FlowSelector],
) -> Result<(Vec<String>, Option<String>), BusinessError> {
    let requesters: Vec<_> = people
        .iter()
        .filter(|person| person.user_id == requester_user_id)
        .collect();
    let requester = match requesters.as_slice() {
        [only] => *only,
        rows => return Err(link_required(rows.len() > 1)),
    };
    let Some(department_id) = requester.department_id.clone() else {
        return Ok((Vec::new(), Some("Assign the requester to a department.".to_owned())));
    };
    let _ = &department_id;
    let mut forbidden: HashSet<String> = HashSet::from([requester_user_id.to_owned()]);
    let mut reviewers = Vec::new();
    for (ordinal, selector) in proposed.iter().enumerate() {
        let matches: Vec<_> = people.iter().filter(|person| selector.matches(person)).collect();
        if matches.len() != 1 {
            return Ok((
                Vec::new(),
                Some(format!(
                    "Step {} needs exactly one active position holder and account.",
                    ordinal + 1
                )),
            ));
        }
        let mut chosen = matches[0];
        if forbidden.contains(&chosen.user_id) || chosen.person_id == requester.person_id {
            let chain = match reporting_chain(people, &chosen.person_id) {
                Ok(chain) => chain,
                Err(blocker) => return Ok((Vec::new(), Some(blocker))),
            };
            let above = chain.iter().find(|candidate| {
                candidate.level_number.is_some()
                && chosen.level_number.is_some()
                && candidate.level_number < chosen.level_number
                && !forbidden.contains(&candidate.user_id)
            });
            match above {
                Some(manager) => chosen = manager,
                None => {
                    let ceo = facts.ceo_person_id.as_deref().and_then(|ceo_person| {
                        people.iter().find(|person| {
                            person.person_id == ceo_person && !forbidden.contains(&person.user_id)
                        })
                    });
                    match ceo {
                        Some(person) => chosen = person,
                        None => {
                            return Ok((
                                Vec::new(),
                                Some(
                                    "Appoint a higher reporting manager or independent CEO for this request."
                                        .to_owned(),
                                ),
                            ));
                        }
                    }
                }
            }
        }
        if forbidden.contains(&chosen.user_id) {
            return Ok((
                Vec::new(),
                Some("The requester or preparer cannot approve this request.".to_owned()),
            ));
        }
        forbidden.insert(chosen.user_id.clone());
        reviewers.push(chosen.user_id.clone());
    }
    Ok((reviewers, None))
}

/// Field-for-field successor of the retained `preview()` projection.
/// The publisher gate precedes the version gate, as in TS.
pub fn project_flow_preview(
    facts: FlowPreviewFacts,
    actor: &FlowPreviewActor,
    input: &FlowPreviewInput,
) -> Result<Value, BusinessError> {
    let people: Vec<PersonFact> = facts.roster.iter().filter_map(person_fact).collect();
    let active = people.iter().filter(|person| person.user_id == actor.user_id).count() == 1;
    let person = facts.actor_person_id.as_deref();
    let is_publisher = person.is_some()
        && active
        && (facts.head_person_id.as_deref() == person
            || (facts.head_person_id.is_none() && facts.ceo_person_id.as_deref() == person));
    if !is_publisher {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "DEPARTMENT_HEAD_REQUIRED",
            "The appointed head, or CEO while vacant, publishes this flow.",
        ));
    }
    if facts.flow_version != input.expected_version {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "VERSION_CONFLICT",
            "The flow changed. Reload before reviewing.",
        ));
    }
    let mut steps = Vec::new();
    let mut blockers = Vec::new();
    for (index, selector) in input.steps.iter().enumerate() {
        let matches: Vec<_> = people.iter().filter(|person| selector.matches(person)).collect();
        if matches.len() != 1 {
            blockers.push(format!(
                "Step {} requires one active holder with an account.",
                index + 1
            ));
            continue;
        }
        steps.push(json!({"name": matches[0].legal_name, "selector": selector.json()}));
    }
    let mut simulations = Vec::new();
    for requester in people
        .iter()
        .filter(|person| person.department_id.as_deref() == Some(input.department_id.as_str()))
    {
        let (reviewer_ids, blocker) =
            route_with_proposed(&people, &facts, &requester.user_id, &input.steps)?;
        let reviewers: Vec<Value> = reviewer_ids
            .iter()
            .map(|user_id| {
                let name = people
                    .iter()
                    .find(|person| &person.user_id == user_id)
                    .map(|person| person.legal_name.as_str())
                    .unwrap_or("Recorded reviewer");
                json!(name)
            })
            .collect();
        simulations.push(json!({
            "requester": requester.legal_name,
            "reviewers": reviewers,
            "blocker": blocker,
        }));
    }
    Ok(json!({
        "steps": steps,
        "blockers": blockers,
        "simulations": simulations,
        "previousVersion": input.expected_version,
        "newVersion": input.expected_version.saturating_add(1),
        "previousSteps": facts.previous_steps,
        "effect": "New requests only. Self-review escalation is resolved again for each requester on submission.",
    }))
}

/// Validate, read once, and project. Mirrors `handle_overview`: the
/// Company fence fails before any read; the data envelope is exact
/// (preview payloads carry no destination fields).
pub async fn handle_flow_preview<R: AuthorityFlowPreviewRead + ?Sized>(
    reader: &R,
    actor: &FlowPreviewActor,
    raw: &Value,
) -> Result<Value, BusinessError> {
    if actor.company_id.is_empty() || actor.company_id.chars().count() > 200 {
        return Err(BusinessError::invalid(
            "ORGANIZATION_AUTHORITY_READ_INVALID",
            "Use one bounded Organization authority read.",
        ));
    }
    let input = parse_flow_preview(raw)?;
    let facts = reader
        .read(&actor.company_id, &input.department_id, &actor.user_id)
        .await?;
    Ok(envelope(project_flow_preview(facts, actor, &input)?))
}

// -- adapters: real SQLx over the registry statements ------------------------

/// `operations_rd_staff_people` registry text (operations owner) with
/// `?` binds rewritten to `$1..$8`; bound as
/// `[company, now, now, department NULL, department NULL, level NULL,
/// level NULL, level NULL]`, exactly the retained unfiltered roster.
pub const SQL_STAFF_PEOPLE: &str = r#"SELECT p.id person_id,p.user_id,p.legal_name,e.id engagement_id,e.version engagement_version,
  e.company_id,e.branch_id,e.department_id,e.worker_type,e.start_date,e.end_date,e.manager_person_id,e.level_id,l.name level_name,l.rank level_rank,l.level_number,e.position_id,pos.is_ceo,pos.roster_required,e.self_service_top_level
  FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id
  LEFT JOIN (SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id
  LEFT JOIN (SELECT "id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required" FROM organization_positions) pos ON pos.id=e.position_id AND pos.company_id=e.company_id AND pos.active=1
  WHERE p.company_id=$1 AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL
  AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))
  AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a WHERE a.user_id=p.user_id AND a.company_id=p.company_id
    AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_from<=$2 AND a.valid_until>$3) AND ($4::text IS NULL OR e.department_id=$5) AND ($6::text IS NULL OR ($7='unset' AND e.level_id IS NULL) OR e.level_id=$8) ORDER BY p.legal_name,e.start_date DESC,e.id"#;
/// People-payroll lane-7 `SQL_AUTHORITY_ACTOR` lookup, verbatim.
pub const SQL_ACTOR_PERSON: &str = "SELECT id FROM hr_people WHERE company_id=$1 AND iam_same_person(user_id,$2,company_id) AND status='active' AND merged_into_id IS NULL";
/// `dept_auth_read_seat` registry text with `$n` binds.
pub const SQL_SEAT: &str = "SELECT * FROM authority_seats WHERE company_id=$1 AND kind=$2 AND scope_id=$3";
/// `dept_auth_read_flow_version` registry text with `$n` binds.
pub const SQL_FLOW_VERSION: &str = "SELECT COALESCE(MAX(version),0) version FROM department_flow_versions WHERE company_id=$1 AND department_id=$2";
/// `dept_auth_read_policy` registry text with `$n` binds.
pub const SQL_POLICY: &str = "SELECT id,version,steps_json FROM department_flow_versions WHERE company_id=$1 AND department_id=$2 ORDER BY version DESC LIMIT 1";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ORGANIZATION_AUTHORITY_READ_UNAVAILABLE",
        "The native Organization authority read is unavailable.",
    )
}

fn column_value(row: &sqlx::postgres::PgRow, name: &str) -> Result<Value, BusinessError> {
    if let Ok(Some(value)) = row.try_get::<Option<String>, _>(name) {
        return Ok(Value::String(value));
    }
    if let Ok(Some(value)) = row.try_get::<Option<i64>, _>(name) {
        return Ok(json!(value));
    }
    if let Ok(Some(value)) = row.try_get::<Option<bool>, _>(name) {
        return Ok(json!(value));
    }
    if let Ok(Some(value)) = row.try_get::<Option<f64>, _>(name) {
        return Ok(json!(value));
    }
    if let Ok(Some(value)) = row.try_get::<Option<Value>, _>(name) {
        return Ok(value);
    }
    Ok(Value::Null)
}

fn rows_value(rows: Vec<sqlx::postgres::PgRow>) -> Result<Vec<Value>, BusinessError> {
    rows.into_iter()
        .map(|row| {
            let mut object = Map::new();
            for column in row.columns() {
                object.insert(column.name().to_owned(), column_value(&row, column.name())?);
            }
            Ok(Value::Object(object))
        })
        .collect()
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

/// Postgres-backed owner reader. All five reads share one unit so the
/// publisher gate, version gate and simulations see one snapshot.
pub struct PgAuthorityFlowPreviewRead {
    pool: DatabasePool,
}

impl PgAuthorityFlowPreviewRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl AuthorityFlowPreviewRead for PgAuthorityFlowPreviewRead {
    fn read<'a>(
        &'a self,
        company: &'a str,
        department: &'a str,
        user_id: &'a str,
    ) -> FlowPreviewFuture<'a> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = company.to_owned();
        let department = department.to_owned();
        let user_id = user_id.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let department = department.clone();
                let user_id = user_id.clone();
                Box::pin(async move {
                    let now = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|elapsed| elapsed.as_millis() as i64)
                        .unwrap_or(0);
                    let roster = rows_value(
                        sqlx::query(SQL_STAFF_PEOPLE)
                            .bind(company.as_str())
                            .bind(now)
                            .bind(now)
                            .bind(None::<&str>)
                            .bind(None::<&str>)
                            .bind(None::<&str>)
                            .bind(None::<&str>)
                            .bind(None::<&str>)
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?,
                    )?;
                    let actor_row = sqlx::query(SQL_ACTOR_PERSON)
                        .bind(company.as_str())
                        .bind(user_id.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let actor_person_id = match actor_row {
                        Some(row) => Some(
                            row.try_get::<String, _>("id")
                                .map_err(|_| unavailable())?,
                        ),
                        None => None,
                    };
                    let head_person_id =
                        seat_person(&mut *connection, &company, "head", &department).await?;
                    let ceo_person_id =
                        seat_person(&mut *connection, &company, "ceo", &company).await?;
                    let version_row = sqlx::query(SQL_FLOW_VERSION)
                        .bind(company.as_str())
                        .bind(department.as_str())
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let flow_version = version_row
                        .try_get::<i64, _>("version")
                        .map_err(|_| unavailable())?;
                    let policy_row = sqlx::query(SQL_POLICY)
                        .bind(company.as_str())
                        .bind(department.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let previous_steps = match policy_row {
                        Some(row) => row
                            .try_get::<Value, _>("steps_json")
                            .map_err(|_| unavailable())?,
                        None => json!([]),
                    };
                    Ok(FlowPreviewFacts {
                        roster,
                        actor_person_id,
                        head_person_id,
                        ceo_person_id,
                        flow_version,
                        previous_steps,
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
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(
        user_id: &str,
        person_id: &str,
        name: &str,
        department: Option<&str>,
        position: Option<&str>,
        level: i64,
        manager: Option<&str>,
    ) -> Value {
        json!({
            "user_id": user_id,
            "person_id": person_id,
            "legal_name": name,
            "department_id": department,
            "position_id": position,
            "level_number": level,
            "manager_person_id": manager,
            "engagement_id": format!("e-{person_id}"),
            "engagement_version": 1,
        })
    }

    fn roster() -> Vec<Value> {
        vec![
            person("u-ceo", "p-ceo", "Cleo CEO", None, Some("pos-ceo"), 1, None),
            person("u-head", "p-head", "Hana Head", Some("d1"), Some("pos-head"), 2, Some("p-ceo")),
            person("u-alt", "p-alt", "Ana Alt", Some("d1"), Some("pos-alt"), 3, Some("p-head")),
            person("u-req", "p-req", "Ravi Requester", Some("d1"), Some("pos-req"), 4, Some("p-head")),
        ]
    }

    fn facts() -> FlowPreviewFacts {
        FlowPreviewFacts {
            roster: roster(),
            actor_person_id: Some("p-head".to_owned()),
            head_person_id: Some("p-head".to_owned()),
            ceo_person_id: Some("p-ceo".to_owned()),
            flow_version: 2,
            previous_steps: json!([{"kind": "person", "personId": "p-alt"}]),
        }
    }

    fn actor() -> FlowPreviewActor {
        FlowPreviewActor {
            company_id: "acme-co".to_owned(),
            user_id: "u-head".to_owned(),
        }
    }

    fn input() -> FlowPreviewInput {
        FlowPreviewInput {
            department_id: "d1".to_owned(),
            expected_version: 2,
            steps: vec![FlowSelector::Person("p-head".to_owned())],
        }
    }

    struct Reader {
        facts: FlowPreviewFacts,
    }

    impl AuthorityFlowPreviewRead for Reader {
        fn read<'a>(&'a self, _: &'a str, _: &'a str, _: &'a str) -> FlowPreviewFuture<'a> {
            let facts = self.facts.clone();
            Box::pin(async move { Ok(facts) })
        }
    }

    fn raw_input() -> Value {
        json!({
            "departmentId": "d1",
            "expectedVersion": 2,
            "steps": [{"kind": "person", "personId": "p-head"}],
            "reason": "Preview the flow",
        })
    }

    #[test]
    fn parse_accepts_valid_input_and_strips_unknown_keys() {
        let parsed = parse_flow_preview(&raw_input()).unwrap();
        assert_eq!(parsed, input());
        let mut raw = raw_input();
        raw["extra"] = json!(true);
        raw["steps"][0]["note"] = json!("stripped");
        assert_eq!(parse_flow_preview(&raw).unwrap(), input());
        raw["reason"] = json!("  padded reason  ");
        assert_eq!(parse_flow_preview(&raw).unwrap(), input());
    }

    #[test]
    fn parse_rejects_every_retained_schema_violation() {
        let mut cases = Vec::new();
        let mut raw = raw_input();
        raw["reason"] = json!("ab");
        cases.push(raw);
        let mut raw = raw_input();
        raw["steps"] = json!([]);
        cases.push(raw);
        let mut raw = raw_input();
        raw["steps"] = Value::Array(vec![json!({"kind": "person", "personId": "p-head"}); 21]);
        cases.push(raw);
        let mut raw = raw_input();
        raw["steps"][0]["kind"] = json!("team");
        cases.push(raw);
        let mut raw = raw_input();
        raw["steps"][0].as_object_mut().unwrap().remove("personId");
        cases.push(raw);
        let mut raw = raw_input();
        raw["expectedVersion"] = json!(-1);
        cases.push(raw);
        let mut raw = raw_input();
        raw["expectedVersion"] = json!(1.5);
        cases.push(raw);
        let mut raw = raw_input();
        raw["departmentId"] = json!("");
        cases.push(raw);
        cases.push(json!(["not", "an", "object"]));
        for case in cases {
            let error = parse_flow_preview(&case).unwrap_err();
            assert_eq!(error.code, "VALIDATION_FAILED");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
    }

    #[test]
    fn head_publisher_sees_steps_and_simulations() {
        let value = project_flow_preview(facts(), &actor(), &input()).unwrap();
        assert_eq!(value["steps"], json!([{"name": "Hana Head", "selector": {"kind": "person", "personId": "p-head"}}]));
        assert_eq!(value["blockers"], json!([]));
        assert_eq!(value["previousVersion"], json!(2));
        assert_eq!(value["newVersion"], json!(3));
        assert_eq!(value["previousSteps"], json!([{"kind": "person", "personId": "p-alt"}]));
        assert_eq!(
            value["effect"],
            json!("New requests only. Self-review escalation is resolved again for each requester on submission.")
        );
        let simulations = value["simulations"].as_array().unwrap();
        assert_eq!(simulations.len(), 3);
        assert_eq!(simulations[0]["requester"], json!("Hana Head"));
        assert_eq!(simulations[0]["reviewers"], json!(["Cleo CEO"]));
        assert_eq!(simulations[0]["blocker"], Value::Null);
        assert_eq!(simulations[1]["reviewers"], json!(["Hana Head"]));
        assert_eq!(simulations[2]["requester"], json!("Ravi Requester"));
        assert_eq!(simulations[2]["reviewers"], json!(["Hana Head"]));
    }

    #[test]
    fn unmatched_step_blocks_preview_and_every_simulation() {
        let mut preview = input();
        preview.steps = vec![FlowSelector::Position("pos-missing".to_owned())];
        let value = project_flow_preview(facts(), &actor(), &preview).unwrap();
        assert_eq!(value["steps"], json!([]));
        assert_eq!(value["blockers"], json!(["Step 1 requires one active holder with an account."]));
        for simulation in value["simulations"].as_array().unwrap() {
            assert_eq!(simulation["reviewers"], json!([]));
            assert_eq!(
                simulation["blocker"],
                json!("Step 1 needs exactly one active position holder and account.")
            );
        }
    }

    #[test]
    fn self_approval_escalates_to_reporting_manager() {
        let mut preview = input();
        preview.steps = vec![FlowSelector::Person("p-req".to_owned())];
        let value = project_flow_preview(facts(), &actor(), &preview).unwrap();
        let simulations = value["simulations"].as_array().unwrap();
        let ravi = simulations
            .iter()
            .find(|entry| entry["requester"] == json!("Ravi Requester"))
            .unwrap();
        assert_eq!(ravi["reviewers"], json!(["Hana Head"]));
        assert_eq!(ravi["blocker"], Value::Null);
    }

    #[test]
    fn ceo_publishes_while_head_seat_vacant() {
        let mut facts = facts();
        facts.head_person_id = None;
        facts.actor_person_id = Some("p-ceo".to_owned());
        let ceo_actor = FlowPreviewActor {
            company_id: "acme-co".to_owned(),
            user_id: "u-ceo".to_owned(),
        };
        assert!(project_flow_preview(facts, &ceo_actor, &input()).is_ok());
    }

    #[test]
    fn non_publisher_fails_before_version_gate() {
        let mut facts = facts();
        facts.actor_person_id = Some("p-req".to_owned());
        facts.flow_version = 99;
        let error = project_flow_preview(facts, &actor(), &input()).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "DEPARTMENT_HEAD_REQUIRED");
        assert_eq!(
            error.message,
            "The appointed head, or CEO while vacant, publishes this flow."
        );
    }

    #[test]
    fn stale_version_conflicts_after_publisher_gate() {
        let mut facts = facts();
        facts.flow_version = 3;
        let error = project_flow_preview(facts, &actor(), &input()).unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "VERSION_CONFLICT");
        assert_eq!(error.message, "The flow changed. Reload before reviewing.");
    }

    #[tokio::test]
    async fn handle_returns_exact_data_envelope() {
        let value = handle_flow_preview(&Reader { facts: facts() }, &actor(), &raw_input())
            .await
            .unwrap();
        assert_eq!(value["data"]["previousVersion"], json!(2));
        assert_eq!(value["data"]["newVersion"], json!(3));
        let unbounded = FlowPreviewActor {
            company_id: String::new(),
            user_id: "u-head".to_owned(),
        };
        let error = handle_flow_preview(&Reader { facts: facts() }, &unbounded, &raw_input())
            .await
            .unwrap_err();
        assert_eq!(error.code, "ORGANIZATION_AUTHORITY_READ_INVALID");
    }

    #[test]
    fn owner_statements_are_select_only_company_keyed_and_use_sqlx_binds() {
        for statement in [SQL_STAFF_PEOPLE, SQL_ACTOR_PERSON, SQL_SEAT, SQL_FLOW_VERSION, SQL_POLICY] {
            assert!(
                statement.trim_start().to_ascii_uppercase().starts_with("SELECT"),
                "owner read must be SELECT-only"
            );
            assert!(statement.contains("$1"), "must be Company-keyed");
            assert!(!statement.contains('?'), "binds must be sqlx placeholders");
        }
        assert!(SQL_STAFF_PEOPLE.contains("iam_assignment_active"));
        assert!(SQL_STAFF_PEOPLE.contains("ORDER BY p.legal_name"));
        assert!(SQL_ACTOR_PERSON.contains("iam_same_person"));
        assert!(SQL_SEAT.contains("authority_seats"));
        assert!(SQL_FLOW_VERSION.contains("COALESCE(MAX(version),0)"));
        assert!(SQL_POLICY.contains("ORDER BY version DESC LIMIT 1"));
    }
}






