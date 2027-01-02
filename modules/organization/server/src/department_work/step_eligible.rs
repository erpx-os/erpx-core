//! Organization-owned department-step eligibility read.
//!
//! Native port of the retained `departmentStepEligible` read
//! (`application/department-authority.ts` `stepEligible` over the
//! `departmentStepStillEligible` pure core in
//! `domain/department-authority.ts`, reached through
//! `adapters/department-authority-reads.ts`). Organization owns the
//! head-seat and legacy-head sources; the active-person fact is a
//! People-owned read and arrives from the caller, exactly as
//! [`crate::people_ports::staff_department_route`] receives the roster.
//! Composition binds this port to People Payroll's
//! `ExpenseDepartmentPort::department_step_eligible` by supplying
//! `staff_people(company_id)` rows mapped to
//! [`DepartmentStepPersonFact`].
//!
//! Plan reuse (no SQL is retyped here): the head seat, legacy head and
//! active-department reads execute the registered Organization plans
//! `dept_auth_read_seat`, `dept_auth_read_legacy_head` and
//! `profile_active_department` via `owner_statement`. The reads run on
//! the caller's connection; no transaction is opened and nothing is
//! written.
//!
//! Retained semantics, including where they differ from a naive port:
//! * `activeStaff` failure (no row, or several active engagements for
//!   the user) is caught to "no person", never propagated: eligibility
//!   is `false`. The caller-supplied roster therefore resolves the
//!   user to exactly one row or to none ([`resolve_active_person`]).
//! * The current head is read only for the legacy branch: the
//!   selector is not a position selector, the snapshot is not
//!   rerouted, carries no department policy, and
//!   `originalPersonId === selectedPersonId`. The seat row wins over
//!   the legacy head even when its `person_id` is null (a vacant seat
//!   does not fall back).
//! * Truthiness is JavaScript truthiness (`0`, `""`, `false`, `null`
//!   and a missing member are falsy), matching the retained domain
//!   core. People Payroll's pure copy treats a rerouted `0`/`""` as
//!   present; snapshots produced by the route builders never carry
//!   those values.
//! * There is no department-active gate in the retained read; the
//!   active-department fact is the separate
//!   [`active_department`] read ([`PROFILE_ACTIVE_DEPARTMENT`]) that
//!   binds `ExpenseDepartmentPort::active_department`.
use crate::organization_owner_write::adapter::{
    DEPT_AUTH_READ_LEGACY_HEAD, DEPT_AUTH_READ_SEAT, PROFILE_ACTIVE_DEPARTMENT, owner_statement,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, UserId};
use serde_json::{Value, json};
use sqlx::{Arguments, PgConnection, Row};

/// The active-person columns the eligibility core consumes. Callers
/// map their company-scoped active roster (`staff_people`) to this
/// fact; the row set must already be restricted to the Company.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DepartmentStepPersonFact {
    pub user_id: String,
    pub person_id: String,
    pub position_id: Option<String>,
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ORGANIZATION_DEPARTMENT_STEP_UNAVAILABLE",
        "The Organization department-step fact is unavailable.",
    )
}

/// JavaScript truthiness of a snapshot member: missing, `null`,
/// `false`, numeric zero and the empty string are falsy; every other
/// JSON value (including objects and arrays) is truthy.
fn truthy(snapshot: &Value, key: &str) -> bool {
    match snapshot.get(key) {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|value| value != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(_) => true,
    }
}

fn text<'a>(snapshot: &'a Value, key: &str) -> Option<&'a str> {
    snapshot.get(key).and_then(Value::as_str)
}

fn is_position_selector(snapshot: &Value) -> bool {
    matches!(snapshot.get("selector"), Some(Value::Object(_)))
        && text_selector_kind(snapshot) == Some("position")
}

fn text_selector_kind(snapshot: &Value) -> Option<&str> {
    snapshot
        .get("selector")
        .and_then(|selector| selector.get("kind"))
        .and_then(Value::as_str)
}

/// The retained legacy branch: not rerouted, no department policy,
/// and the originally selected person is still the selected person.
fn legacy_branch(snapshot: &Value) -> bool {
    !truthy(snapshot, "rerouted")
        && !truthy(snapshot, "departmentPolicyId")
        && text(snapshot, "originalPersonId") == text(snapshot, "selectedPersonId")
        && text(snapshot, "selectedPersonId").is_some()
}

/// Whether the retained application reads the current head seat for
/// this snapshot before applying the pure core.
fn needs_head_read(snapshot: &Value) -> bool {
    !is_position_selector(snapshot) && legacy_branch(snapshot)
}

/// The snapshot department id as the retained `String(...)` coercion
/// reads it for the seat lookup. Non-scalar values name no seat.
fn department_id(snapshot: &Value) -> Option<String> {
    match snapshot.get("departmentId") {
        Some(Value::String(value)) => Some(value.clone()),
        Some(Value::Number(value)) => Some(value.to_string()),
        Some(Value::Bool(value)) => Some(value.to_string()),
        _ => None,
    }
}

/// Retained `departmentStepStillEligible` pure core over the
/// caller-resolved active person and the current head person id
/// (read only under [`needs_head_read`]).
pub fn department_step_still_eligible(
    person: Option<&DepartmentStepPersonFact>,
    snapshot: &Value,
    current_head_person_id: Option<&str>,
) -> bool {
    let Some(person) = person else {
        return false;
    };
    if text(snapshot, "selectedPersonId") != Some(person.person_id.as_str()) {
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

/// The retained `activeStaff` resolution over the caller roster:
/// exactly one active row for the user, or none. Missing and
/// ambiguous users both resolve to no person (eligibility `false`).
pub fn resolve_active_person<'a>(
    people: &'a [DepartmentStepPersonFact],
    user_id: &str,
) -> Option<&'a DepartmentStepPersonFact> {
    let mut rows = people.iter().filter(|person| person.user_id == user_id);
    let first = rows.next()?;
    if rows.next().is_some() {
        return None;
    }
    Some(first)
}

/// Resolve a registered Organization plan to positional PostgreSQL
/// and its string binds. The plan SQL text comes from
/// `owner_statement`; only the `?` placeholder translation lives
/// here. A non-string bind fails closed: the three plans consumed
/// below are string-keyed by construction.
fn plan_sql(kind: &str, values: &[Value]) -> Result<(String, Vec<String>), BusinessError> {
    let (sql, bound) = owner_statement(kind, values).map_err(|_| unavailable())?;
    let mut binds = Vec::with_capacity(bound.len());
    for value in &bound {
        binds.push(value.as_str().ok_or_else(unavailable)?.to_owned());
    }
    let mut positional = String::with_capacity(sql.len() + 8);
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            positional.push('$');
            positional.push_str(&index.to_string());
        } else {
            positional.push(ch);
        }
    }
    Ok((positional, binds))
}

/// String binds for a resolved plan, in the registry executor's
/// `PgArguments` form. The SQL text itself comes from
/// `owner_statement` and is audited there; `AssertSqlSafe` marks
/// that this call site executes only that registered text.
fn string_args(binds: &[String]) -> Result<sqlx::postgres::PgArguments, BusinessError> {
    let mut args = sqlx::postgres::PgArguments::default();
    for bind in binds {
        args.add(bind.clone()).map_err(|_| unavailable())?;
    }
    Ok(args)
}

/// The head-seat row's person: outer `None` is a missing seat row,
/// inner `None` is a vacant seat. The distinction matters: a vacant
/// seat suppresses the legacy-head fallback, as retained.
async fn seat_head_person(
    c: &mut PgConnection,
    company: &str,
    department: &str,
) -> Result<Option<Option<String>>, BusinessError> {
    let (sql, binds) = plan_sql(
        DEPT_AUTH_READ_SEAT,
        &[json!(company), json!("head"), json!(department)],
    )?;
    let row = sqlx::query_with(sqlx::AssertSqlSafe(sql), string_args(&binds)?)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    match row {
        None => Ok(None),
        Some(row) => Ok(Some(
            row.try_get::<Option<String>, _>("person_id")
                .map_err(|_| unavailable())?,
        )),
    }
}

async fn legacy_head_person(
    c: &mut PgConnection,
    company: &str,
    department: &str,
) -> Result<Option<String>, BusinessError> {
    let (sql, binds) = plan_sql(
        DEPT_AUTH_READ_LEGACY_HEAD,
        &[json!(company), json!(department)],
    )?;
    let row = sqlx::query_with(sqlx::AssertSqlSafe(sql), string_args(&binds)?)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    match row {
        None => Ok(None),
        Some(row) => Ok(row
            .try_get::<Option<String>, _>(0)
            .map_err(|_| unavailable())?),
    }
}

/// Read department-step eligibility for `user_id` on the caller's
/// connection. `people` is the caller's company-scoped active roster
/// (see the module docs); the Organization reads are re-scoped by
/// `company_id`. An invalid identifier is an ineligible (`false`)
/// probe, matching the retained catch-to-null; a failed seat or
/// legacy-head read propagates as an unavailable fact.
pub async fn department_step_eligible(
    c: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    snapshot: &Value,
    people: &[DepartmentStepPersonFact],
) -> Result<bool, BusinessError> {
    let (Ok(company), Ok(user)) = (CompanyId::new(company_id), UserId::new(user_id)) else {
        return Ok(false);
    };
    let person = resolve_active_person(people, user.as_str());
    let mut head_id: Option<String> = None;
    if person.is_some()
        && needs_head_read(snapshot)
        && let Some(department) = department_id(snapshot)
    {
        head_id = match seat_head_person(c, company.as_str(), &department).await? {
            Some(person_id) => person_id,
            None => legacy_head_person(c, company.as_str(), &department).await?,
        };
    }
    Ok(department_step_still_eligible(
        person,
        snapshot,
        head_id.as_deref(),
    ))
}

/// The retained `activeDepartmentFact` read over the registered
/// `profile_active_department` plan: an active department node in
/// the Company. Reads on the caller's connection.
pub async fn active_department(
    c: &mut PgConnection,
    company_id: &str,
    department_id: &str,
) -> Result<bool, BusinessError> {
    let Ok(company) = CompanyId::new(company_id) else {
        return Ok(false);
    };
    let (sql, binds) = plan_sql(
        PROFILE_ACTIVE_DEPARTMENT,
        &[json!(department_id), json!(company.as_str())],
    )?;
    let row = sqlx::query_with(sqlx::AssertSqlSafe(sql), string_args(&binds)?)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    Ok(row.is_some())
}

/// Stateless Organization department-step port for composition
/// binds. Both reads run on the caller's connection and write
/// nothing; the holder carries no state between calls.
#[derive(Clone, Copy, Debug, Default)]
pub struct PgDepartmentStepEligibility;

impl PgDepartmentStepEligibility {
    pub fn new() -> Self {
        Self
    }

    /// See [`department_step_eligible`].
    pub async fn department_step_eligible(
        &self,
        c: &mut PgConnection,
        company_id: &str,
        user_id: &str,
        snapshot: &Value,
        people: &[DepartmentStepPersonFact],
    ) -> Result<bool, BusinessError> {
        department_step_eligible(c, company_id, user_id, snapshot, people).await
    }

    /// See [`active_department`].
    pub async fn active_department(
        &self,
        c: &mut PgConnection,
        company_id: &str,
        department_id: &str,
    ) -> Result<bool, BusinessError> {
        active_department(c, company_id, department_id).await
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;

    fn person(
        user_id: &str,
        person_id: &str,
        position_id: Option<&str>,
    ) -> DepartmentStepPersonFact {
        DepartmentStepPersonFact {
            user_id: user_id.into(),
            person_id: person_id.into(),
            position_id: position_id.map(str::to_owned),
        }
    }

    fn legacy_snapshot() -> Value {
        json!({
            "departmentId": "dept-a",
            "departmentPolicyVersion": 0,
            "selector": {"kind": "person", "personId": "p-head"},
            "selectedPersonId": "p-head",
            "originalPersonId": "p-head",
        })
    }

    #[test]
    fn pure_core_legacy_head_rules() {
        let head = person("head-user", "p-head", Some("pos-head"));
        let snapshot = legacy_snapshot();
        // Still the recorded head seat holder: eligible.
        assert!(department_step_still_eligible(
            Some(&head),
            &snapshot,
            Some("p-head")
        ));
        // The head seat moved to someone else: ineligible.
        assert!(!department_step_still_eligible(
            Some(&head),
            &snapshot,
            Some("p-other")
        ));
        assert!(!department_step_still_eligible(
            Some(&head),
            &snapshot,
            None
        ));
        // No active person, or a different selected person: ineligible.
        assert!(!department_step_still_eligible(
            None,
            &snapshot,
            Some("p-head")
        ));
        let mut wrong = snapshot.clone();
        wrong["selectedPersonId"] = json!("p-other");
        assert!(!department_step_still_eligible(
            Some(&head),
            &wrong,
            Some("p-head")
        ));
        // A non-object snapshot names nobody.
        assert!(!department_step_still_eligible(
            Some(&head),
            &Value::Null,
            Some("p-head")
        ));
    }

    #[test]
    fn pure_core_policy_rerouted_and_escalated_steps_skip_the_head() {
        let head = person("head-user", "p-head", Some("pos-head"));
        // A published policy step stays eligible for the recorded
        // person even after the legacy head seat changes hands.
        let mut policy = legacy_snapshot();
        policy["departmentPolicyId"] = json!("policy-1");
        policy["departmentPolicyVersion"] = json!(3);
        assert!(department_step_still_eligible(
            Some(&head),
            &policy,
            Some("p-other")
        ));
        // An explicit reroute array/object is truthy: head not consulted.
        let mut rerouted = legacy_snapshot();
        rerouted["rerouted"] = json!({"to": "p-other"});
        assert!(department_step_still_eligible(
            Some(&head),
            &rerouted,
            Some("p-other")
        ));
        // Escalation at route time (original differs from selected)
        // is not the legacy branch: the selected person stands.
        let mut escalated = legacy_snapshot();
        escalated["selectedPersonId"] = json!("p-head");
        escalated["originalPersonId"] = json!("p-original");
        assert!(department_step_still_eligible(
            Some(&head),
            &escalated,
            Some("p-other")
        ));
    }

    #[test]
    fn pure_core_uses_javascript_truthiness() {
        let head = person("head-user", "p-head", None);
        // Empty-string and zero policy ids are falsy in JavaScript,
        // so the legacy head branch still applies.
        for falsy in [json!(""), json!(0), Value::Null, json!(false)] {
            let mut snapshot = legacy_snapshot();
            snapshot["departmentPolicyId"] = falsy;
            assert!(
                !department_step_still_eligible(Some(&head), &snapshot, Some("p-other")),
                "falsy departmentPolicyId must take the legacy branch"
            );
            assert!(department_step_still_eligible(
                Some(&head),
                &snapshot,
                Some("p-head")
            ));
        }
        // `rerouted: 0` is falsy JavaScript too (the People Payroll
        // pure copy diverges here; route builders never emit it).
        let mut snapshot = legacy_snapshot();
        snapshot["rerouted"] = json!(0);
        assert!(!department_step_still_eligible(
            Some(&head),
            &snapshot,
            Some("p-other")
        ));
        // Objects and arrays are truthy even when empty.
        let mut snapshot = legacy_snapshot();
        snapshot["departmentPolicyId"] = json!({});
        assert!(department_step_still_eligible(
            Some(&head),
            &snapshot,
            Some("p-other")
        ));
    }

    #[test]
    fn pure_core_position_selector_tracks_the_current_position() {
        let head = person("head-user", "p-head", Some("pos-head"));
        let mut snapshot = legacy_snapshot();
        snapshot["selector"] = json!({"kind": "position", "positionId": "pos-head"});
        snapshot["departmentPolicyId"] = json!("policy-1");
        assert!(department_step_still_eligible(Some(&head), &snapshot, None));
        let moved = person("head-user", "p-head", Some("pos-other"));
        assert!(!department_step_still_eligible(
            Some(&moved),
            &snapshot,
            None
        ));
        let unpositioned = person("head-user", "p-head", None);
        assert!(!department_step_still_eligible(
            Some(&unpositioned),
            &snapshot,
            None
        ));
        // A position selector without a position id matches nobody.
        let mut bare = snapshot.clone();
        bare["selector"] = json!({"kind": "position"});
        assert!(!department_step_still_eligible(Some(&head), &bare, None));
        // A non-object selector is not a position selector; with a
        // policy present the recorded person simply stands.
        let mut odd = legacy_snapshot();
        odd["selector"] = json!("position");
        odd["departmentPolicyId"] = json!("policy-1");
        assert!(department_step_still_eligible(Some(&head), &odd, None));
    }

    #[test]
    fn resolver_requires_exactly_one_active_row() {
        let head = person("head-user", "p-head", None);
        let people = vec![head.clone(), person("other-user", "p-other", None)];
        assert_eq!(
            resolve_active_person(&people, "head-user").map(|p| p.person_id.as_str()),
            Some("p-head")
        );
        // Missing person: no active row.
        assert_eq!(resolve_active_person(&people, "ghost-user"), None);
        assert_eq!(resolve_active_person(&[], "head-user"), None);
        // Ambiguous user: two active engagements resolve to none,
        // matching the retained STAFF_LINK_REQUIRED catch-to-null.
        let duplicated = vec![head.clone(), head];
        assert_eq!(resolve_active_person(&duplicated, "head-user"), None);
    }

    #[test]
    fn head_read_gate_and_department_coercion() {
        let snapshot = legacy_snapshot();
        assert!(needs_head_read(&snapshot));
        let mut policy = snapshot.clone();
        policy["departmentPolicyId"] = json!("policy-1");
        assert!(!needs_head_read(&policy));
        let mut position = snapshot.clone();
        position["selector"] = json!({"kind": "position", "positionId": "pos-head"});
        assert!(!needs_head_read(&position));
        let mut rerouted = snapshot.clone();
        rerouted["rerouted"] = json!(true);
        assert!(!needs_head_read(&rerouted));

        assert_eq!(department_id(&snapshot).as_deref(), Some("dept-a"));
        let mut numeric = snapshot.clone();
        numeric["departmentId"] = json!(42);
        assert_eq!(department_id(&numeric).as_deref(), Some("42"));
        let mut object = snapshot.clone();
        object["departmentId"] = json!({"id": "dept-a"});
        assert_eq!(department_id(&object), None);
        let mut missing = snapshot.clone();
        missing.as_object_mut().unwrap().remove("departmentId");
        assert_eq!(department_id(&missing), None);
    }

    #[test]
    fn eligibility_reads_reuse_the_registered_owner_plans() {
        let (seat_sql, seat_binds) = plan_sql(
            DEPT_AUTH_READ_SEAT,
            &[json!("company"), json!("head"), json!("dept-a")],
        )
        .unwrap();
        assert!(seat_sql.contains("FROM authority_seats"), "{seat_sql}");
        assert_eq!(seat_binds, ["company", "head", "dept-a"]);
        assert!(
            seat_sql.contains("$1") && seat_sql.contains("$3"),
            "{seat_sql}"
        );

        let (legacy_sql, legacy_binds) = plan_sql(
            DEPT_AUTH_READ_LEGACY_HEAD,
            &[json!("company"), json!("dept-a")],
        )
        .unwrap();
        assert!(legacy_sql.contains("FROM department_heads"), "{legacy_sql}");
        assert_eq!(legacy_binds, ["company", "dept-a"]);

        let (active_sql, active_binds) = plan_sql(
            PROFILE_ACTIVE_DEPARTMENT,
            &[json!("dept-a"), json!("company")],
        )
        .unwrap();
        assert!(
            active_sql.contains("FROM organization_nodes"),
            "{active_sql}"
        );
        assert_eq!(active_binds, ["dept-a", "company"]);

        // Arity is fail-closed through the registry: a short bind
        // list is an unavailable fact, never a guessed statement.
        assert!(plan_sql(DEPT_AUTH_READ_SEAT, &[json!("company")]).is_err());
    }

    // -- DB-gated --------------------------------------------------------

    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };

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
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES \
             ('company','company','acme','Acme',NULL,'company',NULL,'active'),\
             ('dept-a','department','dept-a','Dept A','company','company',NULL,'active'),\
             ('dept-legacy','department','dept-legacy','Legacy','company','company',NULL,'active'),\
             ('dept-vacant','department','dept-vacant','Vacant','company','company',NULL,'active'),\
             ('dept-archived','department','dept-archived','Archived','company','company',NULL,'archived');\
             INSERT INTO staff_levels(id,company_id,code,name,rank,active,version,created_at,updated_at,level_number) VALUES \
             ('l3','company','L3','Level 3',3,1,1,0,0,3);\
             INSERT INTO organization_positions(id,company_id,branch_id,department_id,title,level_id,is_ceo,active,version,created_by,created_at,updated_at) VALUES \
             ('pos-head','company',NULL,'dept-a','Head','l3',0,1,1,'fixture',0,0);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,merged_into_id,created_by,created_at,updated_at) VALUES \
             ('p-head','head-user','company','Head','TH','active',NULL,'fixture',0,0),\
             ('p-legacy','legacy-user','company','Legacy','TH','active',NULL,'fixture',0,0),\
             ('p-other','other-user','company','Other','TH','active',NULL,'fixture',0,0);\
             INSERT INTO authority_seats(company_id,kind,scope_id,version,position_id,person_id,effective_at) VALUES \
             ('company','head','dept-a',3,'pos-head','p-head',0),\
             ('company','head','dept-vacant',1,'pos-head',NULL,0);\
             INSERT INTO department_heads(department_id,company_id,person_id,version,updated_by,updated_at) VALUES \
             ('dept-legacy','company','p-legacy',1,'fixture',0),\
             ('dept-vacant','company','p-legacy',1,'fixture',0)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    fn legacy(department: &str, person_id: &str) -> Value {
        json!({
            "departmentId": department,
            "departmentPolicyVersion": 0,
            "selector": {"kind": "person", "personId": person_id},
            "selectedPersonId": person_id,
            "originalPersonId": person_id,
        })
    }

    #[tokio::test]
    async fn department_step_eligibility_reads_seat_legacy_and_company_scope() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let port = PgDepartmentStepEligibility::new();
            let head = person("head-user", "p-head", Some("pos-head"));
            let legacy_person = person("legacy-user", "p-legacy", None);
            let people = vec![head.clone(), legacy_person.clone()];

            // Eligible: the recorded person still holds the head seat.
            assert!(
                port.department_step_eligible(
                    &mut connection,
                    "company",
                    "head-user",
                    &legacy("dept-a", "p-head"),
                    &people,
                )
                .await
                .unwrap()
            );

            // Eligible through the legacy head fallback (no seat row).
            assert!(
                port.department_step_eligible(
                    &mut connection,
                    "company",
                    "legacy-user",
                    &legacy("dept-legacy", "p-legacy"),
                    &people,
                )
                .await
                .unwrap()
            );

            // A vacant seat suppresses the legacy fallback.
            assert!(
                !port
                    .department_step_eligible(
                        &mut connection,
                        "company",
                        "legacy-user",
                        &legacy("dept-vacant", "p-legacy"),
                        &people,
                    )
                    .await
                    .unwrap()
            );

            // Missing person and ambiguous user both read ineligible.
            assert!(
                !port
                    .department_step_eligible(
                        &mut connection,
                        "company",
                        "ghost-user",
                        &legacy("dept-a", "p-head"),
                        &people,
                    )
                    .await
                    .unwrap()
            );
            let duplicated = vec![head.clone(), head.clone()];
            assert!(
                !port
                    .department_step_eligible(
                        &mut connection,
                        "company",
                        "head-user",
                        &legacy("dept-a", "p-head"),
                        &duplicated,
                    )
                    .await
                    .unwrap()
            );

            // Foreign company: seat and legacy reads are company-scoped.
            assert!(
                !port
                    .department_step_eligible(
                        &mut connection,
                        "foreign-company",
                        "head-user",
                        &legacy("dept-a", "p-head"),
                        &people,
                    )
                    .await
                    .unwrap()
            );

            // Head seat changed: the recorded person is no longer head.
            sqlx::query(
                "UPDATE authority_seats SET person_id='p-other' \
                 WHERE company_id='company' AND kind='head' AND scope_id='dept-a'",
            )
            .execute(&mut *connection)
            .await
            .unwrap();
            assert!(
                !port
                    .department_step_eligible(
                        &mut connection,
                        "company",
                        "head-user",
                        &legacy("dept-a", "p-head"),
                        &people,
                    )
                    .await
                    .unwrap()
            );

            // A policy step for the recorded person stays eligible
            // without consulting the legacy head seat.
            let mut policy = legacy("dept-a", "p-head");
            policy["departmentPolicyId"] = json!("policy-1");
            policy["departmentPolicyVersion"] = json!(2);
            assert!(
                port.department_step_eligible(
                    &mut connection,
                    "company",
                    "head-user",
                    &policy,
                    &people,
                )
                .await
                .unwrap()
            );

            // Active-department fact: active, archived, missing and
            // foreign-company departments.
            assert!(
                port.active_department(&mut connection, "company", "dept-a")
                    .await
                    .unwrap()
            );
            assert!(
                !port
                    .active_department(&mut connection, "company", "dept-archived")
                    .await
                    .unwrap()
            );
            assert!(
                !port
                    .active_department(&mut connection, "company", "dept-missing")
                    .await
                    .unwrap()
            );
            assert!(
                !port
                    .active_department(&mut connection, "foreign-company", "dept-a")
                    .await
                    .unwrap()
            );
        })
        .await;
    }
}
