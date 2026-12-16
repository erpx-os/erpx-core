//! PostgreSQL expense department/identity ports.
//!
//! Composition binds these to `ExpenseDepartmentPort` /
//! `ExpenseIdentityPort` (`expense_route.rs`) for the retained
//! expense-routing and Records `requestAccess` spending/resource
//! sub-ports. People Payroll depends on no owner crate, so the
//! Organization and Identity reads are executed here byte-exact
//! with provenance (the `flow_resolution_sql` convention):
//! - department route: the Organization `staff_department_route`
//!   algorithm (`organization/adapters/staff_department_route.rs`)
//!   over its inline policy/seat/legacy/CEO reads, with People
//!   roster facts from this crate's own `staff_facts::staff_people`;
//! - department-step eligibility: the Organization
//!   `department_step_eligible` core over the registry plans
//!   `dept_auth_read_seat` / `dept_auth_read_legacy_head`
//!   (byte-exact texts from `organization_owner_write.rs`);
//! - active department: registry plan `profile_active_department`
//!   (byte-exact);
//! - person identities: the Identity lane-11 `identity_ids` read
//!   (SQL builder + projection + bounds from
//!   `native_lane_11/postgres.rs` / `domain.rs`, byte-exact).
//! Long-term these should be replaced by direct composition binds
//! to the Organization/Identity ports; until a dep path exists,
//! this port keeps exactly one copy of each owner statement, cited
//! at its constant.
use crate::adapters::expense_route::{
    DepartmentRouteInput, ExpenseDepartmentPort, ExpenseIdentityPort, ExpensePortFuture,
    RouteStepFact,
};
use crate::adapters::spending_users::SpendingScope;
use crate::adapters::staff_facts::{StaffPersonFact, staff_people};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, UserId,
};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

fn unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

fn dept_err() -> PgTransactionError<BusinessError> {
    department_unavailable().into()
}

fn identity_err() -> PgTransactionError<BusinessError> {
    identity_unavailable().into()
}

fn department_unavailable() -> BusinessError {
    unavailable(
        "EXPENSE_DEPARTMENT_PORT_UNAVAILABLE",
        "The expense department route port is unavailable.",
    )
}

// ---------------------------------------------------------------------------
// Department route (Organization staff_department_route, ported)
// ---------------------------------------------------------------------------

/// Organization `staff_department_route` policy read (inline SQL in
/// `organization/adapters/staff_department_route.rs::read_policy`).
const SQL_DEPARTMENT_POLICY: &str = "SELECT id,version::bigint,steps_json FROM department_flow_versions \
     WHERE company_id=$1 AND department_id=$2 ORDER BY version DESC LIMIT 1";
/// Organization head-seat read (`read_head_seat`, ibid.).
const SQL_HEAD_SEAT: &str = "SELECT person_id FROM authority_seats \
     WHERE company_id=$1 AND kind='head' AND scope_id=$2";
/// Organization legacy-head read (`read_legacy_head`, ibid.).
const SQL_LEGACY_HEAD: &str = "SELECT person_id FROM department_heads \
     WHERE company_id=$1 AND department_id=$2";
/// Organization CEO-seat read (`read_ceo_person`, ibid.).
const SQL_CEO_SEAT: &str = "SELECT person_id FROM authority_seats \
     WHERE company_id=$1 AND kind='ceo' AND scope_id=$1";

#[derive(Clone, Debug, Eq, PartialEq)]
enum Selector {
    Person(String),
    Position(String),
}

impl Selector {
    fn matches(&self, person: &StaffPersonFact) -> bool {
        match self {
            Self::Person(person_id) => &person.person_id == person_id,
            Self::Position(position_id) => person.position_id.as_deref() == Some(position_id),
        }
    }

    fn snapshot(&self) -> Value {
        match self {
            Self::Person(person_id) => json!({"kind": "person", "personId": person_id}),
            Self::Position(position_id) => {
                json!({"kind": "position", "positionId": position_id})
            }
        }
    }
}

struct Policy {
    id: String,
    version: i64,
    steps: Vec<Selector>,
}

enum RouteFailure {
    Blocked(String),
    Sql,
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

fn parse_steps(value: Value) -> Option<Vec<Selector>> {
    let Value::Array(items) = value else {
        return None;
    };
    items
        .into_iter()
        .map(|item| {
            let Value::Object(object) = item else {
                return None;
            };
            let kind = object.get("kind")?.as_str()?;
            match kind {
                "person" => Some(Selector::Person(
                    object.get("personId")?.as_str()?.to_owned(),
                )),
                "position" => Some(Selector::Position(
                    object.get("positionId")?.as_str()?.to_owned(),
                )),
                _ => None,
            }
        })
        .collect()
}

async fn read_policy(
    c: &mut PgConnection,
    company: &str,
    department_id: &str,
) -> Result<Option<Policy>, RouteFailure> {
    let row: Option<(String, i64, sqlx::types::Json<Value>)> =
        sqlx::query_as(SQL_DEPARTMENT_POLICY)
            .bind(company)
            .bind(department_id)
            .fetch_optional(c)
            .await
            .map_err(|_| RouteFailure::Sql)?;
    match row {
        None => Ok(None),
        Some((id, version, sqlx::types::Json(steps))) => {
            let steps = parse_steps(steps).ok_or(RouteFailure::Sql)?;
            Ok(Some(Policy { id, version, steps }))
        }
    }
}

async fn read_head_seat(
    c: &mut PgConnection,
    company: &str,
    department_id: &str,
) -> Result<Option<Option<String>>, RouteFailure> {
    sqlx::query_scalar::<_, Option<String>>(SQL_HEAD_SEAT)
        .bind(company)
        .bind(department_id)
        .fetch_optional(c)
        .await
        .map_err(|_| RouteFailure::Sql)
}

async fn read_legacy_head(
    c: &mut PgConnection,
    company: &str,
    department_id: &str,
) -> Result<Option<String>, RouteFailure> {
    sqlx::query_scalar::<_, String>(SQL_LEGACY_HEAD)
        .bind(company)
        .bind(department_id)
        .fetch_optional(c)
        .await
        .map_err(|_| RouteFailure::Sql)
}

async fn read_ceo_person(
    c: &mut PgConnection,
    company: &str,
) -> Result<Option<String>, RouteFailure> {
    let seat: Option<Option<String>> = sqlx::query_scalar::<_, Option<String>>(SQL_CEO_SEAT)
        .bind(company)
        .fetch_optional(c)
        .await
        .map_err(|_| RouteFailure::Sql)?;
    Ok(seat.flatten())
}

fn reporting_chain<'a>(
    people: &'a [StaffPersonFact],
    person_id: &str,
) -> Result<Vec<&'a StaffPersonFact>, RouteFailure> {
    let mut chain = Vec::new();
    let mut seen = std::collections::HashSet::from([person_id.to_owned()]);
    let mut next = people
        .iter()
        .find(|person| person.person_id == person_id)
        .and_then(|person| person.manager_person_id.clone());
    while let Some(manager_id) = next {
        if !seen.insert(manager_id.clone()) {
            return Err(RouteFailure::Blocked(
                "A reporting cycle must be corrected before submission.".into(),
            ));
        }
        let matches: Vec<_> = people
            .iter()
            .filter(|person| person.person_id == manager_id)
            .collect();
        if matches.len() != 1 {
            return Err(RouteFailure::Blocked(
                "The reporting manager needs one active engagement and account.".into(),
            ));
        }
        chain.push(matches[0]);
        next = matches[0].manager_person_id.clone();
        if chain.len() > 100 {
            return Err(RouteFailure::Blocked(
                "The reporting chain is too deep to resolve safely.".into(),
            ));
        }
    }
    Ok(chain)
}

fn next_eligible<'a>(
    chain: &[&'a StaffPersonFact],
    chosen: &StaffPersonFact,
    forbidden: &std::collections::HashSet<String>,
) -> Option<&'a StaffPersonFact> {
    chain.iter().copied().find(|person| {
        person.level_number.is_some()
            && chosen.level_number.is_some()
            && person.level_number < chosen.level_number
            && !forbidden.contains(&person.user_id)
    })
}

async fn resolve_department_route(
    c: &mut PgConnection,
    company: &str,
    requester: &StaffPersonFact,
    department_id: &str,
    mut forbidden: std::collections::HashSet<String>,
    people: &[StaffPersonFact],
) -> Result<(Vec<RouteStepFact>, Option<String>), RouteFailure> {
    let policy = read_policy(c, company, department_id).await?;
    let recorded = read_head_seat(c, company, department_id).await?;
    let head_id = match recorded {
        Some(person_id) => person_id,
        None => read_legacy_head(c, company, department_id).await?,
    };
    let selectors = match &policy {
        Some(policy) => policy.steps.clone(),
        None => head_id.clone().map(Selector::Person).into_iter().collect(),
    };
    if selectors.is_empty() {
        return Err(RouteFailure::Blocked(
            "Appoint a department head or publish an acting flow.".into(),
        ));
    }
    let mut steps = Vec::new();
    for (ordinal, selector) in selectors.iter().enumerate() {
        let matches: Vec<_> = people
            .iter()
            .filter(|person| selector.matches(person))
            .collect();
        if matches.len() != 1 {
            return Err(RouteFailure::Blocked(format!(
                "Step {} needs exactly one active position holder and account.",
                ordinal + 1
            )));
        }
        let original = matches[0];
        let mut chosen = original;
        if forbidden.contains(&chosen.user_id) || chosen.person_id == requester.person_id {
            let chain = reporting_chain(people, &chosen.person_id)?;
            match next_eligible(&chain, chosen, &forbidden) {
                Some(manager) => chosen = manager,
                None => {
                    let ceo_person = match read_ceo_person(c, company).await? {
                        Some(person_id) => people.iter().find(|person| {
                            person.person_id == person_id && !forbidden.contains(&person.user_id)
                        }),
                        None => None,
                    };
                    match ceo_person {
                        Some(person) => chosen = person,
                        None => {
                            return Err(RouteFailure::Blocked(
                                "Appoint a higher reporting manager or independent CEO for this request."
                                    .into(),
                            ));
                        }
                    }
                }
            }
        }
        if forbidden.contains(&chosen.user_id) {
            return Err(RouteFailure::Blocked(
                "The requester or preparer cannot approve this request.".into(),
            ));
        }
        forbidden.insert(chosen.user_id.clone());
        let snapshot = json!({
            "departmentId": department_id,
            "departmentPolicyId": policy.as_ref().map(|policy| policy.id.clone()),
            "departmentPolicyVersion": policy.as_ref().map(|policy| policy.version).unwrap_or(0),
            "selector": selector.snapshot(),
            "selectedPersonId": chosen.person_id,
            "selectedPositionId": chosen.position_id,
            "originalPersonId": original.person_id,
        });
        steps.push(RouteStepFact {
            user_id: chosen.user_id.clone(),
            authority: "department".into(),
            candidate_user_ids: vec![chosen.user_id.clone()],
            required_role: None,
            stage: Some("department_approval".into()),
            snapshot: Some(snapshot),
        });
    }
    Ok((steps, None))
}

// ---------------------------------------------------------------------------
// Department-step eligibility (Organization core, ported)
// ---------------------------------------------------------------------------

/// Registry plan `dept_auth_read_seat` (Organization
/// `organization_owner_write.rs`), `?` renumbered to `$n`.
/// Binds: company, kind, department scope.
const SQL_DEPT_AUTH_READ_SEAT: &str =
    "SELECT * FROM authority_seats WHERE company_id=$1 AND kind=$2 AND scope_id=$3";
/// Registry plan `dept_auth_read_legacy_head` (ibid.), renumbered.
/// Binds: company, department.
const SQL_DEPT_AUTH_READ_LEGACY_HEAD: &str =
    "SELECT person_id FROM department_heads WHERE company_id=$1 AND department_id=$2";
/// Registry plan `profile_active_department` (ibid.), renumbered.
/// Binds: department, company.
const SQL_PROFILE_ACTIVE_DEPARTMENT: &str = "SELECT 1 FROM organization_nodes WHERE id=$1 AND company_id=$2 AND kind='department' AND status='active'";

fn truthy(snapshot: &Value, key: &str) -> bool {
    match snapshot.get(key) {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|value| value != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(_) => true,
    }
}

fn snapshot_text<'a>(snapshot: &'a Value, key: &str) -> Option<&'a str> {
    snapshot.get(key)?.as_str()
}

fn is_position_selector(snapshot: &Value) -> bool {
    matches!(snapshot.get("selector"), Some(Value::Object(_)))
        && snapshot
            .get("selector")
            .and_then(|selector| selector.get("kind"))
            .and_then(Value::as_str)
            == Some("position")
}

fn legacy_branch(snapshot: &Value) -> bool {
    !truthy(snapshot, "rerouted")
        && !truthy(snapshot, "departmentPolicyId")
        && snapshot_text(snapshot, "originalPersonId")
            == snapshot_text(snapshot, "selectedPersonId")
        && snapshot_text(snapshot, "selectedPersonId").is_some()
}

fn needs_head_read(snapshot: &Value) -> bool {
    !is_position_selector(snapshot) && legacy_branch(snapshot)
}

fn snapshot_department_id(snapshot: &Value) -> Option<String> {
    match snapshot.get("departmentId") {
        Some(Value::String(value)) => Some(value.clone()),
        Some(Value::Number(value)) => Some(value.to_string()),
        Some(Value::Bool(value)) => Some(value.to_string()),
        _ => None,
    }
}

fn resolve_active_person<'a>(
    people: &'a [StaffPersonFact],
    user_id: &str,
) -> Option<&'a StaffPersonFact> {
    let mut rows = people.iter().filter(|person| person.user_id == user_id);
    let first = rows.next()?;
    if rows.next().is_some() {
        return None;
    }
    Some(first)
}

fn department_step_still_eligible(
    person: Option<&StaffPersonFact>,
    snapshot: &Value,
    current_head_person_id: Option<&str>,
) -> bool {
    let Some(person) = person else {
        return false;
    };
    if snapshot_text(snapshot, "selectedPersonId") != Some(person.person_id.as_str()) {
        return false;
    }
    if is_position_selector(snapshot) {
        return match (
            person.position_id.as_deref(),
            snapshot
                .get("selector")
                .and_then(|selector| selector.get("positionId"))
                .and_then(Value::as_str),
        ) {
            (Some(actual), Some(wanted)) => actual == wanted,
            _ => false,
        };
    }
    if legacy_branch(snapshot) {
        return current_head_person_id == Some(person.person_id.as_str());
    }
    true
}

// ---------------------------------------------------------------------------
// Ports
// ---------------------------------------------------------------------------

/// PostgreSQL department port: Organization department route,
/// department-step eligibility and active-department reads on the
/// caller's connection (see module docs for provenance).
#[derive(Clone, Copy, Debug, Default)]
pub struct PgExpenseDepartmentPort;

impl ExpenseDepartmentPort for PgExpenseDepartmentPort {
    fn department_route<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        user_id: &'a str,
        excluded: &'a [String],
    ) -> ExpensePortFuture<'a, DepartmentRouteInput> {
        Box::pin(async move {
            let company = CompanyId::new(company_id)?;
            let requester_user = UserId::new(user_id)?;
            let people = staff_people(connection, company.as_str())
                .await
                .map_err(|_| dept_err())?;
            let requester_rows: Vec<_> = people
                .iter()
                .filter(|person| person.user_id == requester_user.as_str())
                .collect();
            let requester = match requester_rows.as_slice() {
                [requester] => *requester,
                rows => {
                    return Err(link_required(rows.len() > 1).into());
                }
            };
            let scope = SpendingScope {
                company_id: company.as_str().to_owned(),
                branch_id: requester.branch_id.clone(),
                department_id: requester.department_id.clone(),
            };
            let Some(department_id) = requester.department_id.clone() else {
                return Ok(DepartmentRouteInput {
                    scope,
                    steps: Vec::new(),
                    blocked_reason: Some("Assign the requester to a department.".into()),
                });
            };
            let forbidden = std::iter::once(user_id.to_owned())
                .chain(excluded.iter().cloned())
                .collect();
            match resolve_department_route(
                connection,
                company.as_str(),
                requester,
                &department_id,
                forbidden,
                &people,
            )
            .await
            {
                Ok((steps, blocked_reason)) => Ok(DepartmentRouteInput {
                    scope,
                    steps,
                    blocked_reason,
                }),
                Err(RouteFailure::Blocked(reason)) => Ok(DepartmentRouteInput {
                    scope,
                    steps: Vec::new(),
                    blocked_reason: Some(reason),
                }),
                Err(RouteFailure::Sql) => Err(department_unavailable().into()),
            }
        })
    }

    fn department_step_eligible<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        user_id: &'a str,
        snapshot: &'a Value,
    ) -> ExpensePortFuture<'a, bool> {
        Box::pin(async move {
            let (Ok(company), Ok(user)) = (CompanyId::new(company_id), UserId::new(user_id)) else {
                return Ok(false);
            };
            let people = staff_people(connection, company.as_str())
                .await
                .map_err(|_| dept_err())?;
            let person = resolve_active_person(&people, user.as_str());
            let mut head_id: Option<String> = None;
            if person.is_some()
                && needs_head_read(snapshot)
                && let Some(department) = snapshot_department_id(snapshot)
            {
                let seat = sqlx::query(SQL_DEPT_AUTH_READ_SEAT)
                    .bind(company.as_str())
                    .bind("head")
                    .bind(&department)
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(|_| dept_err())?;
                head_id = match seat {
                    Some(row) => row
                        .try_get::<Option<String>, _>("person_id")
                        .map_err(|_| dept_err())?,
                    None => sqlx::query_scalar::<_, Option<String>>(SQL_DEPT_AUTH_READ_LEGACY_HEAD)
                        .bind(company.as_str())
                        .bind(&department)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| dept_err())?
                        .flatten(),
                };
            }
            Ok(department_step_still_eligible(
                person,
                snapshot,
                head_id.as_deref(),
            ))
        })
    }

    fn active_department<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        department_id: &'a str,
    ) -> ExpensePortFuture<'a, bool> {
        Box::pin(async move {
            let Ok(company) = CompanyId::new(company_id) else {
                return Ok(false);
            };
            let row = sqlx::query_scalar::<_, i32>(SQL_PROFILE_ACTIVE_DEPARTMENT)
                .bind(department_id)
                .bind(company.as_str())
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| dept_err())?;
            Ok(row.is_some())
        })
    }
}

/// PostgreSQL identity port: lane-11 `identity_ids` read
/// (byte-exact SQL builder, bounds and projection; see module
/// docs). Empty id lists short-circuit with no read, exactly as
/// retained.
#[derive(Clone, Copy, Debug, Default)]
pub struct PgExpenseIdentityPort;

const IDENTITY_MAX_IDS: usize = 200;

fn identity_invalid() -> BusinessError {
    BusinessError::invalid(
        "EXPENSE_IDENTITY_PORT_INVALID",
        "Use one bounded person identity read.",
    )
}

fn identity_unavailable() -> BusinessError {
    unavailable(
        "EXPENSE_IDENTITY_PORT_UNAVAILABLE",
        "The expense person-identity port is unavailable.",
    )
}

fn valid_company(value: &str) -> bool {
    RecordId::new(value).is_ok()
        && !value.is_empty()
        && value.len() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

fn valid_id(value: &str) -> bool {
    RecordId::new(value).is_ok()
        && !value.is_empty()
        && value.len() <= 200
        && value
            .bytes()
            .all(|b| !b.is_ascii_control() && b != b'\'' && b != b'"')
}

fn numbered(start: usize, count: usize) -> String {
    (0..count)
        .map(|index| format!("${}", start + index))
        .collect::<Vec<_>>()
        .join(",")
}

fn identity_ids_sql(count: usize) -> String {
    format!(
        "SELECT DISTINCT linked.user_id FROM iam_members original \
         JOIN iam_members linked ON linked.company_id=original.company_id \
         AND linked.person_id=original.person_id \
         WHERE original.company_id=$1 AND original.user_id IN ({})",
        numbered(2, count)
    )
}

impl ExpenseIdentityPort for PgExpenseIdentityPort {
    fn identity_ids<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        ids: &'a [String],
    ) -> ExpensePortFuture<'a, Vec<String>> {
        Box::pin(async move {
            if ids.is_empty() {
                return Ok(Vec::new());
            }
            if !valid_company(company_id)
                || ids.len() > IDENTITY_MAX_IDS
                || ids.iter().any(|id| !valid_id(id))
            {
                return Err(identity_invalid().into());
            }
            let mut statement =
                sqlx::query(sqlx::AssertSqlSafe(identity_ids_sql(ids.len()))).bind(company_id);
            for id in ids {
                statement = statement.bind(id.as_str());
            }
            let rows = statement
                .fetch_all(&mut *connection)
                .await
                .map_err(|_| identity_err())?;
            let mut seen: Vec<String> = Vec::with_capacity(ids.len() + rows.len());
            for id in ids.iter().cloned().chain(
                rows.iter()
                    .filter_map(|row| row.try_get::<String, _>("user_id").ok()),
            ) {
                if !seen.contains(&id) {
                    seen.push(id);
                }
            }
            if ids.iter().any(|id| !seen.contains(id)) {
                return Err(identity_unavailable().into());
            }
            Ok(seen)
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
    use crate::adapters::expense_route::{
        ExpenseDepartmentPort as _, ExpenseIdentityPort as _, SavedStepFact,
        spending_step_candidates,
    };
    use crate::adapters::spending_users::SpendingScope;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use erpx_platform_shared_server::public::TimestampMillis;
    use sqlx::Connection;

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(root, MigrationTrack::HoldingWrite)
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
             ('*','plain-role','Plain',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','plain-role',1,'[]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
             INSERT INTO staff_levels(id,company_id,code,name,rank,active,version,created_at,updated_at,level_number) VALUES \
             ('l1','company','L1','Level 1',1,1,1,0,0,1),\
             ('l3','company','L3','Level 3',3,1,1,0,0,3),\
             ('l5','company','L5','Level 5',5,1,1,0,0,5);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-ceo','ceo-user','company','CEO','TH','active',1,'fixture',0,0),\
             ('p-head','head-user','company','Head','TH','active',1,'fixture',0,0),\
             ('p-req','requester-user','company','Requester','TH','active',1,'fixture',0,0),\
             ('p-mgr','mgr-user','company','Manager','TH','active',1,'fixture',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,level_id,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-ceo','p-ceo','company','branch-1','dept-a','employee','salaried','active','2000-01-01','2999-12-31',NULL,'l1','Staff','THB',1,'fixture',0,0),\
             ('e-head','p-head','company','branch-1','dept-a','employee','salaried','active','2000-01-01','2999-12-31','p-ceo','l1','Staff','THB',1,'fixture',0,0),\
             ('e-mgr','p-mgr','company','branch-1','dept-a','employee','salaried','active','2000-01-01','2999-12-31','p-ceo','l1','Staff','THB',1,'fixture',0,0),\
             ('e-req','p-req','company','branch-1','dept-a','employee','salaried','active','2000-01-01','2999-12-31','p-head','l5','Staff','THB',1,'fixture',0,0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-ceo','ceo-user','plain-role','[]','company','branch-1',0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-head','head-user','plain-role','[]','company','branch-1',0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-mgr','mgr-user','plain-role','[]','company','branch-1',0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-req','requester-user','plain-role','[]','company','branch-1',0,9000000000000,NULL,1,'branch','branch-1',NULL,'manual',NULL);\
             INSERT INTO authority_seats(company_id,kind,scope_id,person_id,effective_at) VALUES \
             ('company','head','dept-a','p-head',0),\
             ('company','ceo','company','p-ceo',0) ON CONFLICT (company_id,kind,scope_id) DO UPDATE SET person_id=EXCLUDED.person_id,effective_at=EXCLUDED.effective_at;\
             INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES \
             ('company','alias-user','local:alias-user','p-head','active','local',1),\
             ('company','head-user','local:head-user','p-head','active','local',1),\
             ('company','requester-user','local:requester-user','p-req','active','local',1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn department_and_identity_ports_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let mut dept = PgExpenseDepartmentPort;
            let mut identities = PgExpenseIdentityPort;

            // Active department fact (registered plan).
            assert!(
                dept.active_department(&mut tx, "company", "dept-a")
                    .await
                    .unwrap()
            );
            assert!(
                !dept
                    .active_department(&mut tx, "company", "dept-missing")
                    .await
                    .unwrap()
            );
            assert!(
                !dept
                    .active_department(&mut tx, "foreign-co", "dept-a")
                    .await
                    .unwrap()
            );

            // Legacy-branch snapshot: selected == original == current
            // head seat person.
            let legacy = json!({
                "departmentId": "dept-a",
                "selector": {"kind": "person", "personId": "p-head"},
                "selectedPersonId": "p-head",
                "originalPersonId": "p-head"
            });
            assert!(
                dept.department_step_eligible(&mut tx, "company", "head-user", &legacy)
                    .await
                    .unwrap()
            );
            assert!(
                !dept
                    .department_step_eligible(&mut tx, "company", "mgr-user", &legacy)
                    .await
                    .unwrap()
            );

            // Department route: head step from the seat, then spending
            // candidates accept the eligible head for a department step.
            let route = dept
                .department_route(&mut tx, "company", "requester-user", &[])
                .await
                .unwrap();
            assert_eq!(route.blocked_reason, None);
            assert_eq!(route.steps.len(), 1);
            assert_eq!(route.steps[0].user_id, "head-user");
            assert_eq!(route.scope.department_id.as_deref(), Some("dept-a"));
            let step = SavedStepFact {
                stage: Some("department_approval".into()),
                candidate_user_ids: vec!["head-user".into()],
                required_role: None,
                snapshot: route.steps[0].snapshot.clone(),
            };
            let candidates = spending_step_candidates(
                &mut tx,
                &mut dept,
                &mut identities,
                &SpendingScope {
                    company_id: "company".into(),
                    branch_id: Some("branch-1".into()),
                    department_id: Some("dept-a".into()),
                },
                "requester-user",
                &["creator-user".to_owned()],
                &step,
                &[],
                TimestampMillis::new(1_700_000_000_000),
            )
            .await
            .unwrap();
            assert_eq!(candidates, vec!["head-user".to_owned()]);

            // Excluding the head escalates to the next eligible
            // manager above them (the CEO person).
            let escalated = dept
                .department_route(
                    &mut tx,
                    "company",
                    "requester-user",
                    &["head-user".to_owned()],
                )
                .await
                .unwrap();
            assert_eq!(escalated.steps[0].user_id, "ceo-user");

            // Identity aliases: both user ids of the head person, input
            // order first, unknown preserved, empty short-circuits.
            assert!(
                identities
                    .identity_ids(&mut tx, "company", &[])
                    .await
                    .unwrap()
                    .is_empty()
            );
            let ids = identities
                .identity_ids(
                    &mut tx,
                    "company",
                    &["alias-user".into(), "ghost-user".into()],
                )
                .await
                .unwrap();
            assert_eq!(ids, vec!["alias-user", "ghost-user", "head-user"]);

            tx.rollback().await.unwrap();
        })
        .await;
    }
}
