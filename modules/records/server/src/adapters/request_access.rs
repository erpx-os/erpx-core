//! PostgreSQL binding for the employee-request access ports, plus
//! the fail-loud unbound default.
//!
//! [`PgEmployeeRequestAccessPorts`] runs on the caller's Holding
//! connection (no transaction is opened here). It binds the
//! sub-decisions Records can prove from Holding rows with the owner
//! plan SQL verbatim (Support `support_rd_service_member` /
//! `support_rd_service_team_members_named`, Identity
//! `SQL_STAFF_COMPANY_AUTHORITY`, Organization `dept_auth_read_seat`
//! / `dept_auth_read_legacy_head`, People `staffPeople` roster
//! predicate), delegates superior override to the Workflow owner
//! port, and refuses — Unavailable, never a guessed pool — the
//! People Payroll spending/resource route derivations it cannot
//! prove without that owner's crate (see the route gap in the
//! crate report). [`NoEmployeeRequestAccessPorts`] stays the
//! fail-loud default for an unbound composition.
use crate::adapters::employee_request_work::read_employee_request_work_facts;
use crate::application::request_access::{
    EmployeeRequestAccessPorts, RequestAccessOutcome, request_access,
};
use crate::domain::employee_request_source::EmployeeRequestScope;
use crate::domain::employee_request_work::{EmployeeRequestWorkAccess, EmployeeRequestWorkFacts};
use crate::domain::request_access::{
    EmployeeRequestAccessActor, RequestAccessHandlerFact, RequestAccessRouteFact,
    RequestAccessScope, StaffStepOverrideActor, StaffStepOverrideContext, truthy_member,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, UserId};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::future::Future;

type Error = PgTransactionError<BusinessError>;

fn unbound() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "EMPLOYEE_REQUEST_ACCESS_PORTS_UNBOUND",
        "The employee-request access ports are not bound for this source.",
    )
    .into()
}

/// Unbound composition default: any sub-decision fails loud.
pub struct NoEmployeeRequestAccessPorts;

impl EmployeeRequestAccessPorts for NoEmployeeRequestAccessPorts {
    type Error = Error;

    async fn department_step_eligible(
        &mut self,
        _company_id: &str,
        _user_id: &str,
        _snapshot: &Value,
    ) -> Result<bool, Error> {
        Err(unbound())
    }

    async fn can_override_staff_step(
        &mut self,
        _context: &StaffStepOverrideContext,
        _actor: &StaffStepOverrideActor,
    ) -> Result<bool, Error> {
        Err(unbound())
    }

    async fn service_member(
        &mut self,
        _scope: &RequestAccessScope,
        _user_id: &str,
    ) -> Result<bool, Error> {
        Err(unbound())
    }

    async fn service_owner(&mut self, _actor: &EmployeeRequestAccessActor) -> Result<bool, Error> {
        Err(unbound())
    }

    async fn team_handlers(
        &mut self,
        _scope: &RequestAccessScope,
        _team_id: Option<&str>,
    ) -> Result<Vec<RequestAccessHandlerFact>, Error> {
        Err(unbound())
    }

    async fn spending_step_candidates(
        &mut self,
        _scope: &RequestAccessScope,
        _requester: &str,
        _preparers: &[String],
        _step: &Value,
        _saved_pool: &[String],
        _decision_user_ids: &[String],
    ) -> Result<Vec<String>, Error> {
        Err(unbound())
    }

    async fn resource_request_route(
        &mut self,
        _company_id: &str,
        _requester: &str,
        _preparer: &str,
    ) -> Result<RequestAccessRouteFact, Error> {
        Err(unbound())
    }
}

fn route_unbound() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "EMPLOYEE_REQUEST_ACCESS_ROUTE_UNBOUND",
        "The employee-request approval route facts are not bound for this source.",
    )
    .into()
}

/// Support `SQL_SERVICE_MEMBER` (`support_rd_service_member`), `$n`
/// renumbered; binds `[company_id, user_id, branch_id, department_id]`.
const SQL_SERVICE_MEMBER: &str = "SELECT 1 WHERE EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a WHERE a.company_id=$1 AND a.user_id=$2\n AND a.revoked_at IS NULL AND a.valid_from<=(floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_until>(floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=$3) OR (a.scope_kind='department' AND a.scope_node_id=$4)))";

/// Support `SQL_SERVICE_TEAM_MEMBERS_NAMED`
/// (`support_rd_service_team_members_named`), `$n` renumbered;
/// binds `[team_id, company_id]`.
const SQL_SERVICE_TEAM_MEMBERS_NAMED: &str = "SELECT m.user_id,m.responsibility,COALESCE(p.legal_name,m.user_id) name FROM service_team_members m JOIN service_teams t ON t.id=m.team_id AND t.company_id=m.company_id LEFT JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.company_id=m.company_id AND p.user_id=m.user_id AND p.merged_into_id IS NULL WHERE t.id=$1 AND t.company_id=$2 AND t.active=1 ORDER BY m.user_id";

/// Identity `SQL_STAFF_COMPANY_AUTHORITY`, `$n` renumbered; binds
/// `[assignment_id, company_id, permission, now, now]`.
const SQL_COMPANY_AUTHORITY: &str = "SELECT 1 FROM assignments WHERE id=$1 AND company_id=$2 AND iam_role_allows(role,company_id,$3) AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND scope_kind='holding' AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=$4 AND valid_until>$5 LIMIT 1";

/// `permissionForRoles(["holding_owner"])`: first customer-namespace
/// catalog entry whose roles are exactly `{holding_owner}`.
const HOLDING_OWNER_PERMISSION: &str = "manage_erpx.access";

/// Identity superseded-principal resolution
/// (`rfq_request_current_principals`): original user id to each
/// active successor in the same Person.
const SQL_CURRENT_PRINCIPALS: &str = "SELECT original.user_id,linked.user_id FROM iam_members original JOIN iam_members linked ON linked.company_id=original.company_id AND linked.person_id=original.person_id AND linked.status='active' WHERE original.company_id=$1 AND original.status='superseded' AND original.user_id=ANY($2::text[])";

/// Organization `dept_auth_read_seat` projection (consumed column
/// only); binds `[company_id, 'head', department_id]`.
const SQL_SEAT_HEAD: &str =
    "SELECT person_id FROM authority_seats WHERE company_id=$1 AND kind=$2 AND scope_id=$3";

/// Organization `dept_auth_read_legacy_head`; binds
/// `[company_id, department_id]`.
const SQL_LEGACY_HEAD: &str =
    "SELECT person_id FROM department_heads WHERE company_id=$1 AND department_id=$2";

/// People `staffPeople` predicate and ordering, narrow projection
/// (the eligibility core consumes only these columns); binds
/// `[company_id]`.
const SQL_ROSTER: &str = "SELECT p.user_id,p.id,e.position_id \
 FROM hr_people p \
 JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id \
 LEFT JOIN staff_levels l ON l.id=e.level_id AND l.company_id=e.company_id \
 LEFT JOIN organization_positions pos ON pos.id=e.position_id AND pos.company_id=e.company_id AND pos.active=1 \
 WHERE p.company_id=$1 AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL \
   AND e.status='active' \
   AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') \
   AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) \
   AND EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=p.user_id AND a.company_id=p.company_id \
     AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
 ORDER BY p.legal_name,e.start_date DESC,e.id";

/// Support `support_rd_service_team_name`, `$n` renumbered; binds
/// `[team_id, company_id]`.
const SQL_SERVICE_TEAM_NAME: &str = "SELECT name FROM service_teams WHERE id=$1 AND company_id=$2";

/// One `staffPeople` roster row, narrow projection.
#[derive(Clone, Debug, Eq, PartialEq)]
struct RosterPerson {
    user_id: String,
    person_id: String,
    position_id: Option<String>,
}

fn snapshot_text<'a>(snapshot: &'a Value, key: &str) -> Option<&'a str> {
    snapshot.get(key).and_then(Value::as_str)
}

fn is_position_selector(snapshot: &Value) -> bool {
    matches!(snapshot.get("selector"), Some(Value::Object(_)))
        && snapshot_text(snapshot.get("selector").unwrap_or(&Value::Null), "kind")
            == Some("position")
}

/// Retained legacy branch: not rerouted, no department policy, and
/// the originally selected person is still the selected person.
fn legacy_branch(snapshot: &Value) -> bool {
    !truthy_member(snapshot, "rerouted")
        && !truthy_member(snapshot, "departmentPolicyId")
        && snapshot_text(snapshot, "originalPersonId")
            == snapshot_text(snapshot, "selectedPersonId")
        && snapshot_text(snapshot, "selectedPersonId").is_some()
}

fn needs_head_read(snapshot: &Value) -> bool {
    !is_position_selector(snapshot) && legacy_branch(snapshot)
}

/// Snapshot department id under the retained `String(...)` coercion;
/// non-scalar values name no seat.
fn snapshot_department_id(snapshot: &Value) -> Option<String> {
    match snapshot.get("departmentId") {
        Some(Value::String(value)) => Some(value.clone()),
        Some(Value::Number(value)) => Some(value.to_string()),
        Some(Value::Bool(value)) => Some(value.to_string()),
        _ => None,
    }
}

/// Retained `departmentStepStillEligible` pure core.
fn department_step_still_eligible(
    person: Option<&RosterPerson>,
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

/// Exactly one active roster row for the user, or none; missing and
/// ambiguous users both resolve to no person.
fn resolve_active_person<'a>(
    people: &'a [RosterPerson],
    user_id: &str,
) -> Option<&'a RosterPerson> {
    let mut rows = people.iter().filter(|person| person.user_id == user_id);
    let first = rows.next()?;
    if rows.next().is_some() {
        return None;
    }
    Some(first)
}

/// PostgreSQL binding for [`EmployeeRequestAccessPorts`] on the
/// caller's connection. `now` is the caller's policy clock (epoch
/// millis) for the company-authority validity binds and the
/// Workflow override appointed read. The roster for department-step
/// eligibility loads once per company.
pub struct PgEmployeeRequestAccessPorts<'c> {
    connection: &'c mut PgConnection,
    now: i64,
    roster: Option<(String, Vec<RosterPerson>)>,
}

impl<'c> PgEmployeeRequestAccessPorts<'c> {
    pub fn new(connection: &'c mut PgConnection, now: i64) -> Self {
        Self {
            connection,
            now,
            roster: None,
        }
    }

    async fn roster(&mut self, company_id: &str) -> Result<Vec<RosterPerson>, Error> {
        let hit = self
            .roster
            .as_ref()
            .is_some_and(|(company, _)| company == company_id);
        if !hit {
            let rows = sqlx::query_as::<_, (String, String, Option<String>)>(SQL_ROSTER)
                .bind(company_id)
                .fetch_all(&mut *self.connection)
                .await?;
            self.roster = Some((
                company_id.to_owned(),
                rows.into_iter()
                    .map(|(user_id, person_id, position_id)| RosterPerson {
                        user_id,
                        person_id,
                        position_id,
                    })
                    .collect(),
            ));
        }
        Ok(self
            .roster
            .as_ref()
            .map(|(_, people)| people.clone())
            .unwrap_or_default())
    }

    async fn service_member_inner(
        &mut self,
        scope: &RequestAccessScope,
        user_id: &str,
    ) -> Result<bool, Error> {
        Ok(sqlx::query_scalar::<_, i32>(SQL_SERVICE_MEMBER)
            .bind(&scope.company_id)
            .bind(user_id)
            .bind(scope.branch_id.as_deref())
            .bind(scope.department_id.as_deref())
            .fetch_optional(&mut *self.connection)
            .await?
            .is_some())
    }

    async fn department_step_eligible_inner(
        &mut self,
        company_id: &str,
        user_id: &str,
        snapshot: &Value,
    ) -> Result<bool, Error> {
        let (Ok(company), Ok(user)) = (CompanyId::new(company_id), UserId::new(user_id)) else {
            return Ok(false);
        };
        let people = self.roster(company.as_str()).await?;
        let person = resolve_active_person(&people, user.as_str()).cloned();
        let mut head_id: Option<String> = None;
        if person.is_some()
            && needs_head_read(snapshot)
            && let Some(department) = snapshot_department_id(snapshot)
        {
            let seat = sqlx::query(SQL_SEAT_HEAD)
                .bind(company.as_str())
                .bind("head")
                .bind(&department)
                .fetch_optional(&mut *self.connection)
                .await?;
            head_id = match seat {
                Some(row) => row.try_get::<Option<String>, _>("person_id")?,
                None => {
                    let legacy = sqlx::query(SQL_LEGACY_HEAD)
                        .bind(company.as_str())
                        .bind(&department)
                        .fetch_optional(&mut *self.connection)
                        .await?;
                    match legacy {
                        Some(row) => row.try_get::<Option<String>, _>(0)?,
                        None => None,
                    }
                }
            };
        }
        Ok(department_step_still_eligible(
            person.as_ref(),
            snapshot,
            head_id.as_deref(),
        ))
    }

    async fn team_handlers_inner(
        &mut self,
        scope: &RequestAccessScope,
        team_id: Option<&str>,
    ) -> Result<Vec<RequestAccessHandlerFact>, Error> {
        let Some(team_id) = team_id else {
            return Ok(Vec::new());
        };
        let rows = sqlx::query(SQL_SERVICE_TEAM_MEMBERS_NAMED)
            .bind(team_id)
            .bind(&scope.company_id)
            .fetch_all(&mut *self.connection)
            .await?;
        let mut member_ids: Vec<String> = Vec::new();
        for row in &rows {
            let user_id: String = row.try_get("user_id")?;
            if !member_ids.iter().any(|id| id == &user_id) {
                member_ids.push(user_id);
            }
        }
        let successor_rows: Vec<(String, String)> = if member_ids.is_empty() {
            Vec::new()
        } else {
            sqlx::query_as(SQL_CURRENT_PRINCIPALS)
                .bind(&scope.company_id)
                .bind(&member_ids)
                .fetch_all(&mut *self.connection)
                .await?
        };
        let principal = |id: &str| -> String {
            let mut matches = successor_rows.iter().filter(|(original, _)| original == id);
            match (matches.next(), matches.next()) {
                (Some((_, current)), None) => current.clone(),
                _ => id.to_owned(),
            }
        };
        let mut seen: Vec<String> = Vec::new();
        let mut handlers = Vec::new();
        for row in rows {
            let member_user_id: String = row.try_get("user_id")?;
            let canonical = principal(&member_user_id);
            if seen.contains(&canonical) {
                continue;
            }
            seen.push(canonical.clone());
            if self.service_member_inner(scope, &canonical).await? {
                handlers.push(RequestAccessHandlerFact {
                    user_id: canonical,
                    responsibility: row.try_get("responsibility")?,
                    name: row.try_get("name")?,
                });
            }
        }
        Ok(handlers)
    }
}

impl EmployeeRequestAccessPorts for PgEmployeeRequestAccessPorts<'_> {
    type Error = Error;

    fn department_step_eligible(
        &mut self,
        company_id: &str,
        user_id: &str,
        snapshot: &Value,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send {
        Box::pin(async move {
            self.department_step_eligible_inner(company_id, user_id, snapshot)
                .await
        })
    }

    fn can_override_staff_step(
        &mut self,
        context: &StaffStepOverrideContext,
        actor: &StaffStepOverrideActor,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send {
        Box::pin(async move {
            erpx_workflow_server::public::staff_override::can_override_staff_step(
                &mut *self.connection,
                &erpx_workflow_server::public::staff_override::StaffStepOverrideContext {
                    company_id: context.company_id.clone(),
                    branch_id: context.branch_id.clone(),
                    department_id: context.department_id.clone(),
                    requester_user_id: context.requester_user_id.clone(),
                    preparer_user_id: context.preparer_user_id.clone(),
                    assigned_user_id: context.assigned_user_id.clone(),
                },
                &erpx_workflow_server::public::staff_override::StaffStepOverrideActor {
                    company_id: actor.company_id.clone(),
                    user_id: actor.user_id.clone(),
                    role: actor.role.clone(),
                    assignment_id: actor.assignment_id.clone(),
                },
                self.now,
            )
            .await
        })
    }

    fn service_member(
        &mut self,
        scope: &RequestAccessScope,
        user_id: &str,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send {
        Box::pin(async move { self.service_member_inner(scope, user_id).await })
    }

    fn service_owner(
        &mut self,
        actor: &EmployeeRequestAccessActor,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send {
        Box::pin(async move {
            Ok(sqlx::query_scalar::<_, i32>(SQL_COMPANY_AUTHORITY)
                .bind(&actor.assignment_id)
                .bind(&actor.company_id)
                .bind(HOLDING_OWNER_PERMISSION)
                .bind(self.now)
                .bind(self.now)
                .fetch_optional(&mut *self.connection)
                .await?
                .is_some())
        })
    }

    fn team_handlers(
        &mut self,
        scope: &RequestAccessScope,
        team_id: Option<&str>,
    ) -> impl Future<Output = Result<Vec<RequestAccessHandlerFact>, Self::Error>> + Send {
        Box::pin(async move { self.team_handlers_inner(scope, team_id).await })
    }

    fn spending_step_candidates(
        &mut self,
        scope: &RequestAccessScope,
        requester: &str,
        preparers: &[String],
        step: &Value,
        saved_pool: &[String],
        decision_user_ids: &[String],
    ) -> impl Future<Output = Result<Vec<String>, Self::Error>> + Send {
        Box::pin(async move {
            // Retained department-policy branch (`spendingStepCandidates`):
            // first saved-pool candidate, excluded when it is the
            // requester, a preparer or a decider, else still-eligible.
            let department_policy = step.get("stage").and_then(Value::as_str)
                == Some("department_approval")
                && step
                    .get("snapshot")
                    .is_some_and(|snapshot| snapshot.get("departmentPolicyVersion").is_some());
            if !department_policy {
                return Err(route_unbound());
            }
            let Some(id) = saved_pool.first() else {
                return Ok(Vec::new());
            };
            if id == requester
                || preparers.iter().any(|user| user == id)
                || decision_user_ids.iter().any(|user| user == id)
            {
                return Ok(Vec::new());
            }
            let snapshot = step.get("snapshot").cloned().unwrap_or(Value::Null);
            let eligible = self
                .department_step_eligible_inner(&scope.company_id, id, &snapshot)
                .await?;
            Ok(if eligible {
                vec![id.clone()]
            } else {
                Vec::new()
            })
        })
    }

    fn resource_request_route(
        &mut self,
        _company_id: &str,
        _requester: &str,
        _preparer: &str,
    ) -> impl Future<Output = Result<RequestAccessRouteFact, Self::Error>> + Send {
        Box::pin(async move { Err(route_unbound()) })
    }
}

fn outside_workspace() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "REQUEST_NOT_FOUND",
        "This request is outside your current workspace.",
    )
    .into()
}

fn not_available() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "REQUEST_NOT_FOUND",
        "This request is not available to you.",
    )
    .into()
}

/// Resolve `EmployeeRequestWorkAccess` for one request's facts on
/// the caller's connection through the retained `requestAccess`
/// decision (designated department approver and superior override
/// bypass the workspace gate, exactly as retained).
///
/// Visibility refusals fail closed with the retained 404 shape:
/// Business `REQUEST_NOT_FOUND` (NotFound) — outside-workspace when
/// the actor is outside the service workspace or not a service
/// member without a designated/superior bypass, otherwise
/// not-available when the actor has no relationship to the row.
/// A granted access post-fills `team_name` from the retained
/// detail-team read on this connection. Unprovable route facts
/// (awaiting-approval rows outside the department-policy branch)
/// refuse as Unavailable `EMPLOYEE_REQUEST_ACCESS_ROUTE_UNBOUND`
/// instead of guessing a pool; every other source failure
/// propagates unchanged.
pub async fn resolve_employee_request_access(
    connection: &mut PgConnection,
    actor: &EmployeeRequestAccessActor,
    facts: &EmployeeRequestWorkFacts,
    override_: bool,
    now: i64,
) -> Result<EmployeeRequestWorkAccess, Error> {
    let mut access = {
        let mut ports = PgEmployeeRequestAccessPorts::new(connection, now);
        match request_access(&mut ports, actor, facts, override_).await? {
            RequestAccessOutcome::Granted(access) => access,
            RequestAccessOutcome::OutsideWorkspace => return Err(outside_workspace()),
            RequestAccessOutcome::NotAvailable => return Err(not_available()),
        }
    };
    if access.team_name.is_none()
        && let Some(team_id) = facts.team_id.as_deref()
    {
        access.team_name = sqlx::query_scalar(SQL_SERVICE_TEAM_NAME)
            .bind(team_id)
            .bind(&facts.company_id)
            .fetch_optional(&mut *connection)
            .await?;
    }
    Ok(access)
}

/// Read one request's work facts in `scope` and resolve its
/// `EmployeeRequestWorkAccess` on the caller's connection (see
/// [`resolve_employee_request_access`]). Missing, foreign and
/// out-of-selection rows fail with Business `REQUEST_NOT_FOUND`
/// (NotFound) from the scoped facts read; invisible rows fail with
/// the same 404 shape from the visibility gate. Pass a holding
/// scope (no branch/department selection) for the retained
/// work-review detail semantics, where the designated/superior
/// bypasses are decided against the row scope inside
/// `requestAccess` rather than the fact selection.
pub async fn read_employee_request_access(
    connection: &mut PgConnection,
    scope: &EmployeeRequestScope,
    actor: &EmployeeRequestAccessActor,
    id: &str,
    override_: bool,
    now: i64,
) -> Result<EmployeeRequestWorkAccess, Error> {
    let facts = read_employee_request_work_facts(connection, scope, id).await?;
    resolve_employee_request_access(connection, actor, &facts, override_, now).await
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
    use sqlx::Connection;

    const NOW: i64 = 1_700_000_000_000;

    fn holding_scope() -> EmployeeRequestScope {
        EmployeeRequestScope {
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
        }
    }

    fn actor(
        user: &str,
        assignment: &str,
        branch: &str,
        department: &str,
    ) -> EmployeeRequestAccessActor {
        EmployeeRequestAccessActor {
            user_id: user.into(),
            company_id: "company".into(),
            branch_id: Some(branch.into()),
            department_id: Some(department.into()),
            person_user_ids: vec![user.into()],
            role: "plain-role".into(),
            assignment_id: assignment.into(),
            permissions: Vec::new(),
        }
    }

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
             ('branch-1','branch','one','Branch One','company','branch-1'),\
             ('branch-2','branch','two','Branch Two','company','branch-2'),\
             ('dept-1','department','dept-one','Dept One','company','branch-1'),\
             ('dept-2','department','dept-two','Dept Two','company','branch-2');\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','plain-role','Plain',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','plain-role',1,'[]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,version,scope_kind,scope_node_id,revoked_at) VALUES \
             ('a-req','requester-1','plain-role','[]','company','branch-1',0,9999999999999,1,'department','dept-1',NULL),\
             ('a-col','colleague-1','plain-role','[]','company','branch-1',0,9999999999999,1,'department','dept-1',NULL),\
             ('a-han','handler-1','plain-role','[]','company','branch-1',0,9999999999999,1,'department','dept-1',NULL),\
             ('a-des','designated-1','plain-role','[]','company','branch-2',0,9999999999999,1,'branch','branch-2',NULL),\
             ('a-out','outsider-1','plain-role','[]','company','branch-2',0,9999999999999,1,'branch','branch-2',NULL);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('person-handler','handler-1','company','Handler One','TH','active',1,'fixture',0,0),\
             ('person-des','designated-1','company','Designated One','TH','active',1,'fixture',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-des','person-des','company','branch-2','dept-2','employee','salaried','active','2000-01-01','2999-12-31',NULL,'Staff','THB',1,'fixture',0,0);\
             INSERT INTO department_heads(department_id,company_id,person_id,version,updated_by,updated_at) VALUES \
             ('dept-1','company','person-des',1,'fixture',0);\
             INSERT INTO service_teams(id,company_id,name,active,version,configuration_json,created_by,created_at,updated_at) VALUES \
             ('team-1','company','Team One',1,1,'{}','fixture',0,0);\
             INSERT INTO service_team_members(company_id,team_id,user_id,responsibility) VALUES \
             ('company','team-1','handler-1','lead');\
             INSERT INTO employee_requests(id,company_id,branch_id,department_id,kind,category,title,state,version,evidence_version,items_json,approval_json,needed_date,blocked_reason,requester_user_id,created_by,team_id,assignee_user_id,created_at,updated_at) VALUES \
             ('req-own','company','branch-1','dept-1','service','it','Laptop help','draft',1,1,'[]','{\"decision\":\"pending\"}',NULL,NULL,'requester-1','creator-1','team-1',NULL,10,111),\
             ('req-handler','company','branch-1','dept-1','service','it','Fix laptop','queued',1,1,'[]','{\"decision\":\"pending\"}',NULL,NULL,'requester-1','creator-1','team-1','handler-1',20,222),\
             ('req-des','company','branch-1','dept-1','purchase','purchasing','Cables','awaiting_approval',1,1,'[]','{\"decision\":\"pending\",\"currentStep\":0,\"pool\":[\"designated-1\"],\"route\":{\"steps\":[{\"stage\":\"department_approval\",\"userId\":\"designated-1\",\"requiredRole\":\"people_manager\",\"snapshot\":{\"departmentPolicyVersion\":1,\"departmentId\":\"dept-1\",\"originalPersonId\":\"person-des\",\"selectedPersonId\":\"person-des\"}}]}}',NULL,NULL,'requester-1','creator-1',NULL,NULL,30,333),\
             ('req-route','company','branch-1','dept-1','purchase','purchasing','Route row','awaiting_approval',1,1,'[]','{\"decision\":\"pending\",\"currentStep\":0,\"pool\":[\"approver-1\"],\"route\":{\"steps\":[{\"stage\":\"supervisor\",\"userId\":\"approver-1\"}]}}',NULL,NULL,'requester-1','creator-1',NULL,NULL,40,444)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn pg_binding_resolves_and_refuses_over_postgres() {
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
            let scope = holding_scope();

            // Own draft in workspace: granted, team name post-filled.
            let own = read_employee_request_access(
                &mut tx,
                &scope,
                &actor("requester-1", "a-req", "branch-1", "dept-1"),
                "req-own",
                false,
                NOW,
            )
            .await
            .unwrap();
            assert!(own.own);
            assert!(own.requester_is_actor);
            assert!(!own.team);
            assert_eq!(own.team_name.as_deref(), Some("Team One"));

            // Team lead handler is assigned on the queued row.
            let handled = read_employee_request_access(
                &mut tx,
                &scope,
                &actor("handler-1", "a-han", "branch-1", "dept-1"),
                "req-handler",
                false,
                NOW,
            )
            .await
            .unwrap();
            assert!(handled.team);
            assert!(handled.assigned);
            assert!(handled.member_is_lead);
            assert!(handled.handlers_have_lead);
            assert!(handled.handlers_contain_assignee);

            // Workspace member without any relationship: 404 shape.
            match read_employee_request_access(
                &mut tx,
                &scope,
                &actor("colleague-1", "a-col", "branch-1", "dept-1"),
                "req-own",
                false,
                NOW,
            )
            .await
            .unwrap_err()
            {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::NotFound);
                    assert_eq!(error.code, "REQUEST_NOT_FOUND");
                    assert_eq!(error.message, "This request is not available to you.");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // Actor selected in another branch: outside workspace 404.
            match read_employee_request_access(
                &mut tx,
                &scope,
                &actor("outsider-1", "a-out", "branch-2", "dept-2"),
                "req-own",
                false,
                NOW,
            )
            .await
            .unwrap_err()
            {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::NotFound);
                    assert_eq!(error.code, "REQUEST_NOT_FOUND");
                    assert_eq!(
                        error.message,
                        "This request is outside your current workspace."
                    );
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // Designated department approver bypasses the workspace
            // gate (selected in branch-2/dept-2, row in dept-1) and
            // the department-policy spending branch proves the pool.
            let designated = read_employee_request_access(
                &mut tx,
                &scope,
                &actor("designated-1", "a-des", "branch-2", "dept-2"),
                "req-des",
                false,
                NOW,
            )
            .await
            .unwrap();
            assert!(designated.approval);
            assert!(!designated.approval_pool_empty);
            assert_eq!(
                designated.approval_stage.as_deref(),
                Some("department_approval")
            );

            // Awaiting row outside the department-policy branch: the
            // resource route is unprovable records-locally and the
            // binding refuses as Unavailable, never a guessed pool.
            match read_employee_request_access(
                &mut tx,
                &scope,
                &actor("requester-1", "a-req", "branch-1", "dept-1"),
                "req-route",
                false,
                NOW,
            )
            .await
            .unwrap_err()
            {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Unavailable);
                    assert_eq!(error.code, "EMPLOYEE_REQUEST_ACCESS_ROUTE_UNBOUND");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // Missing row stays the scoped facts 404.
            match read_employee_request_access(
                &mut tx,
                &scope,
                &actor("requester-1", "a-req", "branch-1", "dept-1"),
                "req-missing",
                false,
                NOW,
            )
            .await
            .unwrap_err()
            {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::NotFound);
                    assert_eq!(error.code, "REQUEST_NOT_FOUND");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            tx.rollback().await.unwrap();
        })
        .await;
    }
}
