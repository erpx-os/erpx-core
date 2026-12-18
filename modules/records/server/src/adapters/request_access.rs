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
//! port, and proves the People Payroll spending/resource route
//! derivations from Holding rows with the owner plan SQL verbatim
//! (Identity workflow-role-users / identity-ids, Organization
//! roster and active-department, People `staffPeople`). Policy
//! route failures ride back as blocked reasons on the route fact,
//! exactly as retained; only persistence failures propagate.
//! [`NoEmployeeRequestAccessPorts`] stays the fail-loud default
//! for an unbound composition.
use crate::adapters::employee_request_work::read_employee_request_work_facts;
use crate::application::request_access::{
    EmployeeRequestAccessPorts, RequestAccessOutcome, request_access,
};
use crate::domain::employee_request_source::EmployeeRequestScope;
use crate::domain::employee_request_work::{EmployeeRequestWorkAccess, EmployeeRequestWorkFacts};
use crate::domain::request_access::{
    EmployeeRequestAccessActor, RequestAccessHandlerFact, RequestAccessRouteFact,
    RequestAccessRouteStepFact, RequestAccessScope, StaffStepOverrideActor,
    StaffStepOverrideContext, truthy_member,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, UserId};
use serde_json::Value;
use sqlx::{AssertSqlSafe, PgConnection, Row};
use std::collections::{HashMap, HashSet};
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

const SQL_STAFF_PEOPLE: &str = "SELECT p.user_id,p.id,e.branch_id,e.department_id,e.level_id,l.level_number,e.manager_person_id,e.id \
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

const SQL_ACTIVE_DEPARTMENT: &str =
    "SELECT 1 FROM organization_nodes WHERE id=$1 AND company_id=$2 AND kind='department' AND status='active'";

const SQL_LEVELS: &str =
    "SELECT id,rank FROM staff_levels WHERE company_id=$1 AND active=1";

const SQL_ROLE_USERS: &str = r#"SELECT staff.user_id FROM (SELECT p.id person_id,p.user_id,p.legal_name,e.id engagement_id,e.version engagement_version,
  e.company_id,e.branch_id,e.department_id,e.worker_type,e.start_date,e.end_date,e.manager_person_id,e.level_id,l.name level_name,l.rank level_rank,l.level_number,e.position_id,pos.is_ceo,pos.roster_required,e.self_service_top_level
  FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id
  LEFT JOIN (SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id
  LEFT JOIN (SELECT "id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required" FROM organization_positions) pos ON pos.id=e.position_id AND pos.company_id=e.company_id AND pos.active=1
  WHERE p.company_id=$1 AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL
  AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))
  AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a WHERE a.user_id=p.user_id AND a.company_id=p.company_id
    AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_from<=$2 AND a.valid_until>$3)) staff WHERE EXISTS (
    SELECT 1 FROM assignments a WHERE a.user_id=staff.user_id AND a.company_id=$4 AND ($5::text IS NULL OR iam_role_allows(a.role,a.company_id,'workflow.'||$6)) AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_from<=$7 AND a.valid_until>$8
    AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=$9) OR (a.scope_kind='department' AND a.scope_node_id=$10)))
    AND ($11::text IS NULL OR EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE id=$12 AND company_id=staff.company_id AND kind='branch' AND status='active'))
    AND ($13::text IS NULL OR EXISTS(SELECT 1 FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) organization_nodes WHERE id=$14 AND company_id=staff.company_id AND kind='department' AND status='active'))
    GROUP BY staff.user_id HAVING COUNT(*)=1 ORDER BY staff.user_id"#;

const SQL_ORG_PEOPLE: &str = "SELECT p.id person_id,p.user_id,e.company_id,e.branch_id,e.department_id,e.position_id,e.manager_person_id,l.level_number::bigint level_number,e.id engagement_id,e.status,p.status person_status,e.start_date,e.end_date \
 FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id \
 LEFT JOIN staff_levels l ON l.id=e.level_id AND l.company_id=e.company_id AND l.active=1 \
 WHERE p.company_id=$1 AND p.merged_into_id IS NULL AND p.status<>'archived' \
 AND e.worker_type='employee' AND e.status<>'ended' \
 ORDER BY p.legal_name,e.id";

const SQL_ORG_POSITIONS: &str = "SELECT p.id,p.company_id,p.branch_id,p.department_id,p.is_ceo::bigint is_ceo,p.active::bigint active \
 FROM organization_positions p \
 JOIN staff_levels l ON l.id=p.level_id AND l.company_id=p.company_id \
 WHERE p.company_id=$1 ORDER BY l.level_number,p.title,p.id";

fn identity_ids_sql(count: usize) -> String {
    let binds: Vec<String> = (0..count).map(|index| format!("${}", index + 2)).collect();
    format!(
        "SELECT DISTINCT linked.user_id FROM iam_members original JOIN iam_members linked ON linked.company_id=original.company_id AND linked.person_id=original.person_id WHERE original.company_id=$1 AND original.user_id IN ({})",
        binds.join(",")
    )
}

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

#[derive(Clone, Debug, Eq, PartialEq)]
struct StaffPerson {
    user_id: String,
    person_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    level_id: Option<String>,
    level_number: Option<i64>,
    manager_person_id: Option<String>,
    engagement_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct OrgPerson {
    person_id: String,
    user_id: Option<String>,
    company_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    position_id: Option<String>,
    manager_person_id: Option<String>,
    level_number: Option<i64>,
    engagement_id: String,
    status: String,
    person_status: String,
    start_date: String,
    end_date: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct OrgPos {
    id: String,
    company_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    is_ceo: i64,
    active: i64,
}

fn staff_link_msg(count: usize) -> &'static str {
    if count > 1 {
        "Multiple active engagements need correction before this action."
    } else {
        "An active employee or contractor engagement and account are required in this company."
    }
}

fn blocked_fact(reason: String) -> RequestAccessRouteFact {
    RequestAccessRouteFact {
        steps: Vec::new(),
        blocked_reason: Some(reason),
    }
}

fn chain(people: &[StaffPerson], person_id: &str) -> Result<Vec<StaffPerson>, BusinessError> {
    let mut result = Vec::new();
    let mut seen: HashSet<String> = HashSet::from([person_id.to_owned()]);
    let mut next = people
        .iter()
        .find(|person| person.person_id == person_id)
        .and_then(|person| person.manager_person_id.clone());
    while let Some(manager_id) = next {
        if !seen.insert(manager_id.clone()) {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "REPORTING_CYCLE",
                "A reporting cycle must be corrected before submission.",
            ));
        }
        let matches: Vec<&StaffPerson> = people
            .iter()
            .filter(|person| person.person_id == manager_id)
            .collect();
        if matches.len() != 1 {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "MANAGER_UNAVAILABLE",
                "The reporting manager needs one active engagement and account.",
            ));
        }
        result.push(matches[0].clone());
        next = matches[0].manager_person_id.clone();
        if result.len() > 100 {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "REPORTING_CYCLE",
                "The reporting chain is too deep to resolve safely.",
            ));
        }
    }
    Ok(result)
}

fn legacy_head(
    claimant: &StaffPerson,
    people: &[StaffPerson],
    ranks: &HashMap<String, i64>,
    members: &HashSet<String>,
    excluded: &[String],
    owners: &[String],
) -> Result<(Vec<String>, Option<i64>), BusinessError> {
    let unique: Vec<&StaffPerson> = people
        .iter()
        .filter(|person| {
            people
                .iter()
                .filter(|other| other.user_id == person.user_id)
                .count()
                == 1
        })
        .collect();
    let unique_owned: Vec<StaffPerson> = unique.iter().map(|person| (*person).clone()).collect();
    let links = chain(&unique_owned, &claimant.person_id)?;
    let forbidden: HashSet<&str> = std::iter::once(claimant.user_id.as_str())
        .chain(excluded.iter().map(String::as_str))
        .collect();
    let department_id = claimant.department_id.as_deref().unwrap_or_default();
    let department: Vec<&&StaffPerson> = unique
        .iter()
        .filter(|person| {
            person.department_id.as_deref() == Some(department_id)
                && person
                    .level_id
                    .as_ref()
                    .is_some_and(|level_id| ranks.contains_key(level_id))
        })
        .collect();
    let highest = department
        .iter()
        .filter_map(|person| {
            person
                .level_id
                .as_ref()
                .and_then(|level_id| ranks.get(level_id))
        })
        .max()
        .copied();
    let mut heads: Vec<String> = department
        .iter()
        .filter(|person| {
            highest.is_some()
                && person
                    .level_id
                    .as_ref()
                    .and_then(|level_id| ranks.get(level_id))
                    .copied()
                    == highest
                && !forbidden.contains(person.user_id.as_str())
                && members.contains(&person.user_id)
        })
        .map(|person| person.user_id.clone())
        .collect();
    if heads.is_empty() {
        if let Some(superior) = links.iter().find(|person| {
            !forbidden.contains(person.user_id.as_str()) && members.contains(&person.user_id)
        }) {
            heads = vec![superior.user_id.clone()];
        } else {
            heads = owners
                .iter()
                .filter(|id| !forbidden.contains(id.as_str()))
                .cloned()
                .collect();
        }
    }
    if heads.is_empty() {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "INDEPENDENT_HEAD_REQUIRED",
            "Configure an independent superior or company owner for this top-level claim.",
        ));
    }
    Ok((heads, highest))
}

fn independent(
    stage: Option<&str>,
    candidates: &[String],
    reviewers: &[String],
    payers: &[String],
) -> Vec<String> {
    match stage {
        Some("accounts_approval") => candidates
            .iter()
            .filter(|candidate| payers.iter().any(|payer| payer != *candidate))
            .cloned()
            .collect(),
        Some("accounts_review") => candidates
            .iter()
            .filter(|candidate| {
                reviewers.iter().any(|reviewer| {
                    reviewer != *candidate
                        && payers
                            .iter()
                            .any(|payer| payer != *candidate && payer != reviewer)
                })
            })
            .cloned()
            .collect(),
        _ => candidates.to_vec(),
    }
}

fn today_of(now_ms: i64) -> String {
    let days = now_ms.div_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

fn issues(
    person: &OrgPerson,
    people: &[OrgPerson],
    positions: &[OrgPos],
    today: &str,
) -> Vec<&'static str> {
    let mut found: Vec<&'static str> = Vec::new();
    let position = positions
        .iter()
        .find(|item| Some(item.id.as_str()) == person.position_id.as_deref() && item.active == 1);
    if person.level_number.is_none_or(|level| level == 0) {
        found.push("Assign one of the six staff levels.");
    }
    if position.is_none() {
        found.push("Assign an active position.");
    }
    if let Some(position) = position {
        if position.company_id != person.company_id
            || (position.branch_id.is_some() && position.branch_id != person.branch_id)
            || (position.department_id.is_some() && position.department_id != person.department_id)
        {
            found.push("Position does not match staff placement.");
        }
        if position.is_ceo != 0 && person.level_number != Some(1) {
            found.push("The CEO must have Level 1.");
        }
    }
    let Some(manager_person_id) = &person.manager_person_id else {
        if position.is_none_or(|item| item.is_ceo == 0) {
            found.push("Assign a reporting manager.");
        }
        return found;
    };
    let mut seen: HashSet<&str> = HashSet::from([person.person_id.as_str()]);
    let mut current: &OrgPerson = person;
    let mut next_id: Option<&str> = Some(manager_person_id.as_str());
    while let Some(wanted) = next_id {
        if seen.contains(wanted) {
            found.push("Correct the circular reporting relationship.");
            break;
        }
        seen.insert(wanted);
        let managers: Vec<&OrgPerson> = people
            .iter()
            .filter(|item| {
                item.person_id == wanted
                    && item.status == "active"
                    && item.person_status == "active"
                    && item.start_date.as_str() <= today
                    && item.end_date.as_deref().is_none_or(|end| end >= today)
            })
            .collect();
        let manager = if managers.len() == 1 {
            Some(managers[0])
        } else {
            None
        };
        let Some(manager) = manager.filter(|item| item.company_id == person.company_id) else {
            found.push("The reporting manager needs one active engagement in this company.");
            break;
        };
        if manager.level_number.is_none_or(|level| level == 0)
            || current.level_number.is_none_or(|level| level == 0)
            || manager.level_number >= current.level_number
        {
            found.push("The reporting manager must have a more senior level.");
        }
        current = manager;
        next_id = current.manager_person_id.as_deref();
    }
    found
}

fn spending_members(
    people: &[OrgPerson],
    positions: &[OrgPos],
    accounts: &HashSet<String>,
    role: Option<&str>,
    today: &str,
) -> Vec<(String, Option<i64>)> {
    people
        .iter()
        .filter(|person| {
            let Some(user_id) = &person.user_id else {
                return false;
            };
            accounts.contains(user_id)
                && person.status == "active"
                && person.person_status == "active"
                && person.start_date.as_str() <= today
                && person.end_date.as_deref().is_none_or(|end| end >= today)
                && issues(person, people, positions, today).is_empty()
                && (role != Some("finance_approver")
                    || person.level_number.is_some_and(|level| level <= 4))
        })
        .map(|person| {
            (
                person.user_id.clone().unwrap_or_default(),
                person.level_number,
            )
        })
        .collect()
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
    staff: Option<(String, Vec<StaffPerson>)>,
    org: Option<(String, (Vec<OrgPerson>, Vec<OrgPos>))>,
}

impl<'c> PgEmployeeRequestAccessPorts<'c> {
    pub fn new(connection: &'c mut PgConnection, now: i64) -> Self {
        Self {
            connection,
            now,
            roster: None,
            staff: None,
            org: None,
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

    async fn staff_people(&mut self, company_id: &str) -> Result<Vec<StaffPerson>, Error> {
        let hit = self
            .staff
            .as_ref()
            .is_some_and(|(company, _)| company == company_id);
        if !hit {
            let rows = sqlx::query_as::<_, (
                String,
                String,
                Option<String>,
                Option<String>,
                Option<String>,
                Option<i32>,
                Option<String>,
                String,
            )>(SQL_STAFF_PEOPLE)
                .bind(company_id)
                .fetch_all(&mut *self.connection)
                .await?;
            self.staff = Some((
                company_id.to_owned(),
                rows.into_iter()
                    .map(
                        |(
                            user_id,
                            person_id,
                            branch_id,
                            department_id,
                            level_id,
                            level_number,
                            manager_person_id,
                            engagement_id,
                        )| StaffPerson {
                            user_id,
                            person_id,
                            branch_id,
                            department_id,
                            level_id,
                            level_number: level_number.map(i64::from),
                            manager_person_id,
                            engagement_id,
                        },
                    )
                    .collect(),
            ));
        }
        Ok(self
            .staff
            .as_ref()
            .map(|(_, people)| people.clone())
            .unwrap_or_default())
    }

    async fn org_roster(
        &mut self,
        company_id: &str,
    ) -> Result<(Vec<OrgPerson>, Vec<OrgPos>), Error> {
        let hit = self
            .org
            .as_ref()
            .is_some_and(|(company, _)| company == company_id);
        if !hit {
            let rows = sqlx::query(SQL_ORG_PEOPLE)
                .bind(company_id)
                .fetch_all(&mut *self.connection)
                .await?;
            let people: Vec<OrgPerson> = rows
                .iter()
                .map(|row| {
                    Ok(OrgPerson {
                        person_id: row.try_get("person_id")?,
                        user_id: row.try_get("user_id")?,
                        company_id: row.try_get("company_id")?,
                        branch_id: row.try_get("branch_id")?,
                        department_id: row.try_get("department_id")?,
                        position_id: row.try_get("position_id")?,
                        manager_person_id: row.try_get("manager_person_id")?,
                        level_number: row.try_get("level_number")?,
                        engagement_id: row.try_get("engagement_id")?,
                        status: row.try_get("status")?,
                        person_status: row.try_get("person_status")?,
                        start_date: row.try_get("start_date")?,
                        end_date: row.try_get("end_date")?,
                    })
                })
                .collect::<Result<Vec<OrgPerson>, sqlx::Error>>()?;
            let rows = sqlx::query(SQL_ORG_POSITIONS)
                .bind(company_id)
                .fetch_all(&mut *self.connection)
                .await?;
            let positions: Vec<OrgPos> = rows
                .iter()
                .map(|row| {
                    Ok(OrgPos {
                        id: row.try_get("id")?,
                        company_id: row.try_get("company_id")?,
                        branch_id: row.try_get("branch_id")?,
                        department_id: row.try_get("department_id")?,
                        is_ceo: row.try_get("is_ceo")?,
                        active: row.try_get("active")?,
                    })
                })
                .collect::<Result<Vec<OrgPos>, sqlx::Error>>()?;
            self.org = Some((company_id.to_owned(), (people, positions)));
        }
        Ok(self
            .org
            .as_ref()
            .map(|(_, roster)| roster.clone())
            .unwrap_or_default())
    }

    async fn role_users(
        &mut self,
        scope: &RequestAccessScope,
        role: Option<&str>,
    ) -> Result<Vec<String>, Error> {
        Ok(sqlx::query_scalar::<_, String>(SQL_ROLE_USERS)
            .bind(&scope.company_id)
            .bind(self.now)
            .bind(self.now)
            .bind(&scope.company_id)
            .bind(role)
            .bind(role)
            .bind(self.now)
            .bind(self.now)
            .bind(&scope.branch_id)
            .bind(&scope.department_id)
            .bind(&scope.branch_id)
            .bind(&scope.branch_id)
            .bind(&scope.department_id)
            .bind(&scope.department_id)
            .fetch_all(&mut *self.connection)
            .await?)
    }

    async fn identity_ids(
        &mut self,
        company_id: &str,
        ids: &[String],
    ) -> Result<Vec<String>, Error> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let sql = identity_ids_sql(ids.len());
        let mut query =
            sqlx::query_scalar::<_, String>(AssertSqlSafe(sql.as_str())).bind(company_id);
        for id in ids {
            query = query.bind(id);
        }
        Ok(query.fetch_all(&mut *self.connection).await?)
    }

    async fn member_rows(
        &mut self,
        scope: &RequestAccessScope,
        role: Option<&str>,
    ) -> Result<Vec<(String, Option<i64>)>, Error> {
        let accounts: HashSet<String> = self.role_users(scope, role).await?.into_iter().collect();
        let (people, positions) = self.org_roster(&scope.company_id).await?;
        Ok(spending_members(
            &people,
            &positions,
            &accounts,
            role,
            &today_of(self.now),
        ))
    }

    async fn route_inner(
        &mut self,
        company_id: &str,
        requester: &str,
        preparer: &str,
    ) -> Result<RequestAccessRouteFact, Error> {
        let people = self.staff_people(company_id).await?;
        let rows: Vec<StaffPerson> = people
            .iter()
            .filter(|person| person.user_id == requester)
            .cloned()
            .collect();
        let [claimant] = rows.as_slice() else {
            return Ok(blocked_fact(staff_link_msg(rows.len()).to_owned()));
        };
        let claimant = claimant.clone();
        let Some(department_id) = claimant.department_id.clone() else {
            return Ok(blocked_fact(
                "Set the claimant's department in People before submitting.".to_owned(),
            ));
        };
        let active = sqlx::query_scalar::<_, i32>(SQL_ACTIVE_DEPARTMENT)
            .bind(&department_id)
            .bind(company_id)
            .fetch_optional(&mut *self.connection)
            .await?;
        if active.is_none() {
            return Ok(blocked_fact(
                "Select an active department in People before submitting.".to_owned(),
            ));
        }
        let levels: Vec<(String, i64)> = sqlx::query_as(SQL_LEVELS)
            .bind(company_id)
            .fetch_all(&mut *self.connection)
            .await?;
        let ranks: HashMap<String, i64> = levels.into_iter().collect();
        let scope = RequestAccessScope {
            company_id: company_id.to_owned(),
            branch_id: claimant.branch_id.clone(),
            department_id: claimant.department_id.clone(),
        };
        let members: HashSet<String> = self.role_users(&scope, None).await?.into_iter().collect();
        if !members.contains(requester) {
            return Ok(blocked_fact(
                "The claimant's access must cover their active branch and department. Review their People Access panel."
                    .to_owned(),
            ));
        }
        if claimant
            .level_id
            .as_ref()
            .is_none_or(|level_id| !ranks.contains_key(level_id))
        {
            return Ok(blocked_fact(
                "Set the claimant's active staff level in People before submitting.".to_owned(),
            ));
        }
        let owners = self.role_users(&scope, Some("holding_owner")).await?;
        let candidates = match legacy_head(
            &claimant,
            &people,
            &ranks,
            &members,
            &[preparer.to_owned()],
            &owners,
        ) {
            Ok((heads, _)) => heads,
            Err(error) => return Ok(blocked_fact(error.message.to_owned())),
        };
        Ok(RequestAccessRouteFact {
            steps: vec![RequestAccessRouteStepFact {
                candidate_user_ids: candidates,
                required_role: None,
                department_policy_version_present: false,
            }],
            blocked_reason: None,
        })
    }

    async fn spending_inner(
        &mut self,
        scope: &RequestAccessScope,
        requester: &str,
        preparers: &[String],
        step: &Value,
        saved_pool: &[String],
        decisions: &[String],
    ) -> Result<Vec<String>, Error> {
        let stage = step.get("stage").and_then(Value::as_str);
        let required_role = step.get("requiredRole").and_then(Value::as_str);
        let snapshot = step
            .get("snapshot")
            .filter(|value| value.is_object())
            .cloned();
        let mut forbidden_input: Vec<String> = vec![requester.to_owned()];
        forbidden_input.extend(preparers.iter().cloned());
        forbidden_input.extend(decisions.iter().cloned());
        let forbidden: HashSet<String> = self
            .identity_ids(&scope.company_id, &forbidden_input)
            .await?
            .into_iter()
            .collect();
        let saved: HashSet<String> = self
            .identity_ids(&scope.company_id, saved_pool)
            .await?
            .into_iter()
            .collect();
        let role = required_role.or(match stage {
            Some("department_approval") => Some("people_manager"),
            _ => None,
        });
        let members = self.member_rows(scope, role).await?;
        let people = self.staff_people(&scope.company_id).await?;
        let rows: Vec<StaffPerson> = people
            .iter()
            .filter(|person| person.user_id == requester)
            .cloned()
            .collect();
        let [claimant] = rows.as_slice() else {
            return Ok(Vec::new());
        };
        let Some(claimant_level) = claimant.level_number.filter(|level| *level != 0) else {
            return Ok(Vec::new());
        };
        let (org_people, positions) = self.org_roster(&scope.company_id).await?;
        let Some(person) = org_people
            .iter()
            .find(|person| person.engagement_id == claimant.engagement_id)
        else {
            return Ok(Vec::new());
        };
        let exception_action = snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.get("exception"))
            .and_then(|exception| exception.get("action"))
            .and_then(Value::as_str)
            .filter(|action| !action.is_empty());
        let person = person.clone();
        let found = issues(&person, &org_people, &positions, &today_of(self.now));
        if found
            .iter()
            .any(|issue| !(*issue == "Assign a reporting manager." && exception_action.is_some()))
        {
            return Ok(Vec::new());
        }
        let candidates: Vec<String> = members
            .into_iter()
            .filter(|(user_id, level)| {
                saved.contains(user_id)
                    && !forbidden.contains(user_id)
                    && (stage != Some("department_approval")
                        || level.is_some_and(|value| value < claimant_level))
            })
            .map(|(user_id, _)| user_id)
            .collect();
        let payers: Vec<String> = self
            .member_rows(scope, Some("treasury"))
            .await?
            .into_iter()
            .map(|(user_id, _)| user_id)
            .filter(|user_id| !forbidden.contains(user_id))
            .collect();
        if stage == Some("accounts_approval") {
            return Ok(independent(stage, &candidates, &[], &payers));
        }
        let reviewers: Vec<String> = self
            .member_rows(scope, Some("finance_approver"))
            .await?
            .into_iter()
            .map(|(user_id, _)| user_id)
            .filter(|user_id| !forbidden.contains(user_id))
            .collect();
        Ok(independent(stage, &candidates, &reviewers, &payers))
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
                return self
                    .spending_inner(
                        scope,
                        requester,
                        preparers,
                        step,
                        saved_pool,
                        decision_user_ids,
                    )
                    .await;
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
        company_id: &str,
        requester: &str,
        preparer: &str,
    ) -> impl Future<Output = Result<RequestAccessRouteFact, Self::Error>> + Send {
        Box::pin(async move {
            self.route_inner(company_id, requester, preparer).await
        })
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
/// detail-team read on this connection. Route facts resolve from
/// Holding rows on this connection; policy route failures ride
/// back as blocked reasons on the granted access, and only
/// persistence failures propagate unchanged.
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

    fn staff(
        person_id: &str,
        user_id: &str,
        department_id: Option<&str>,
        level_id: Option<&str>,
        manager: Option<&str>,
    ) -> StaffPerson {
        StaffPerson {
            user_id: user_id.into(),
            person_id: person_id.into(),
            branch_id: None,
            department_id: department_id.map(str::to_owned),
            level_id: level_id.map(str::to_owned),
            level_number: None,
            manager_person_id: manager.map(str::to_owned),
            engagement_id: format!("e-{person_id}"),
        }
    }

    fn org(
        person_id: &str,
        user_id: Option<&str>,
        level_number: Option<i64>,
        manager: Option<&str>,
        position_id: Option<&str>,
    ) -> OrgPerson {
        OrgPerson {
            person_id: person_id.into(),
            user_id: user_id.map(str::to_owned),
            company_id: "c1".into(),
            branch_id: None,
            department_id: None,
            position_id: position_id.map(str::to_owned),
            manager_person_id: manager.map(str::to_owned),
            level_number,
            engagement_id: format!("e-{person_id}"),
            status: "active".into(),
            person_status: "active".into(),
            start_date: "2000-01-01".into(),
            end_date: None,
        }
    }

    fn pos(id: &str, is_ceo: i64) -> OrgPos {
        OrgPos {
            id: id.into(),
            company_id: "c1".into(),
            branch_id: None,
            department_id: None,
            is_ceo,
            active: 1,
        }
    }

    #[test]
    fn route_sql_is_company_bound() {
        assert!(SQL_STAFF_PEOPLE.contains("p.company_id=$1"));
        assert!(SQL_STAFF_PEOPLE.contains("e.company_id=p.company_id"));
        assert_eq!(
            SQL_ACTIVE_DEPARTMENT,
            "SELECT 1 FROM organization_nodes WHERE id=$1 AND company_id=$2 AND kind='department' AND status='active'"
        );
        assert!(SQL_LEVELS.contains("company_id=$1 AND active=1"));
        assert!(SQL_ORG_PEOPLE.contains("p.company_id=$1"));
        assert!(SQL_ORG_POSITIONS.contains("p.company_id=$1"));
        assert!(SQL_ROLE_USERS.starts_with("SELECT staff.user_id FROM"));
        assert!(SQL_ROLE_USERS.contains("p.company_id=$1"));
        assert!(SQL_ROLE_USERS.contains("a.company_id=$4"));
        assert!(SQL_ROLE_USERS.contains("iam_role_allows(a.role,a.company_id,'workflow.'||$6)"));
        assert!(SQL_ROLE_USERS.contains("GROUP BY staff.user_id HAVING COUNT(*)=1"));
        for sql in [
            SQL_STAFF_PEOPLE,
            SQL_ACTIVE_DEPARTMENT,
            SQL_LEVELS,
            SQL_ROLE_USERS,
            SQL_ORG_PEOPLE,
            SQL_ORG_POSITIONS,
        ] {
            assert!(!sql.contains('?'), "{sql}");
            assert!(!sql.contains('{'), "{sql}");
        }
    }

    #[test]
    fn identity_ids_sql_numbers_company_first() {
        assert!(identity_ids_sql(1).contains("original.company_id=$1"));
        assert!(identity_ids_sql(1).ends_with("IN ($2)"));
        assert!(identity_ids_sql(3).ends_with("IN ($2,$3,$4)"));
        assert!(!identity_ids_sql(3).contains('?'));
    }

    #[test]
    fn staff_link_gate_keeps_retained_messages() {
        assert_eq!(
            staff_link_msg(0),
            "An active employee or contractor engagement and account are required in this company."
        );
        assert_eq!(
            staff_link_msg(2),
            "Multiple active engagements need correction before this action."
        );
        let fact = blocked_fact("blocked".into());
        assert!(fact.steps.is_empty());
        assert_eq!(fact.blocked_reason.as_deref(), Some("blocked"));
    }

    #[test]
    fn chain_walks_managers_and_refuses_cycles_and_gaps() {
        let people = vec![
            staff("pa", "ua", None, None, Some("pb")),
            staff("pb", "ub", None, None, Some("pc")),
            staff("pc", "uc", None, None, None),
        ];
        let links = chain(&people, "pa").unwrap();
        assert_eq!(
            links.iter().map(|person| person.person_id.as_str()).collect::<Vec<_>>(),
            vec!["pb", "pc"]
        );
        let cyclic = vec![
            staff("pa", "ua", None, None, Some("pb")),
            staff("pb", "ub", None, None, Some("pa")),
        ];
        let error = chain(&cyclic, "pa").unwrap_err();
        assert_eq!(error.code, "REPORTING_CYCLE");
        assert_eq!(
            error.message,
            "A reporting cycle must be corrected before submission."
        );
        let gapped = vec![staff("pa", "ua", None, None, Some("missing"))];
        let error = chain(&gapped, "pa").unwrap_err();
        assert_eq!(error.code, "MANAGER_UNAVAILABLE");
        let doubled = vec![
            staff("pa", "ua", None, None, Some("pb")),
            staff("pb", "ub", None, None, None),
            staff("pb", "ub2", None, None, None),
        ];
        assert_eq!(chain(&doubled, "pa").unwrap_err().code, "MANAGER_UNAVAILABLE");
    }

    #[test]
    fn legacy_head_prefers_department_then_superior_then_owner() {
        let ranks: HashMap<String, i64> =
            HashMap::from([("l1".to_owned(), 1), ("l2".to_owned(), 2)]);
        let claimant = staff("p-claim", "claimant", Some("d1"), Some("l1"), Some("p-mgr"));
        let people = vec![
            claimant.clone(),
            staff("p-mgr", "manager", Some("d2"), Some("l2"), None),
            staff("p-head", "head", Some("d1"), Some("l2"), Some("p-mgr")),
            staff("p-low", "low", Some("d1"), Some("l1"), Some("p-mgr")),
            staff("p-prep", "preparer", Some("d1"), Some("l2"), Some("p-mgr")),
        ];
        let members: HashSet<String> = HashSet::from([
            "claimant".to_owned(),
            "manager".to_owned(),
            "head".to_owned(),
            "low".to_owned(),
            "preparer".to_owned(),
        ]);
        let (heads, highest) = legacy_head(
            &claimant,
            &people,
            &ranks,
            &members,
            &["preparer".to_owned()],
            &["owner".to_owned()],
        )
        .unwrap();
        assert_eq!(heads, vec!["head".to_owned()]);
        assert_eq!(highest, Some(2));
        let without_head: Vec<StaffPerson> = people
            .iter()
            .filter(|person| person.user_id != "head" && person.user_id != "preparer")
            .cloned()
            .collect();
        let scoped: HashSet<String> = members
            .iter()
            .filter(|user| user.as_str() != "low")
            .cloned()
            .collect();
        let (heads, _) = legacy_head(
            &claimant,
            &without_head,
            &ranks,
            &scoped,
            &["preparer".to_owned()],
            &["owner".to_owned()],
        )
        .unwrap();
        assert_eq!(heads, vec!["manager".to_owned()]);
        let outsiders: HashSet<String> = HashSet::from(["claimant".to_owned()]);
        let (heads, _) = legacy_head(
            &claimant,
            &without_head,
            &ranks,
            &outsiders,
            &["preparer".to_owned()],
            &["claimant".to_owned(), "owner".to_owned()],
        )
        .unwrap();
        assert_eq!(heads, vec!["owner".to_owned()]);
        let error = legacy_head(
            &claimant,
            &without_head,
            &ranks,
            &outsiders,
            &["owner".to_owned()],
            &[],
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "INDEPENDENT_HEAD_REQUIRED");
        assert_eq!(
            error.message,
            "Configure an independent superior or company owner for this top-level claim."
        );
    }

    #[test]
    fn independent_candidates_keep_four_distinct_people() {
        let candidates = vec!["a".to_owned(), "b".to_owned()];
        assert_eq!(
            independent(Some("accounts_review"), &candidates, &["b".into()], &["c".into()]),
            vec!["a".to_owned()]
        );
        assert_eq!(
            independent(Some("accounts_review"), &candidates, &["a".into()], &["a".into()]),
            Vec::<String>::new()
        );
        assert_eq!(
            independent(Some("accounts_approval"), &candidates, &[], &["a".into()]),
            vec!["b".to_owned()]
        );
        assert_eq!(
            independent(Some("department_approval"), &candidates, &[], &[]),
            candidates
        );
        assert_eq!(independent(None, &candidates, &[], &[]), candidates);
    }

    #[test]
    fn reporting_issues_cover_level_position_and_chain() {
        let positions = vec![pos("pos-ceo", 1), pos("pos-plain", 0)];
        let boss = org("p-boss", Some("boss"), Some(1), None, Some("pos-ceo"));
        let people = vec![
            boss.clone(),
            org("p-ok", Some("ok"), Some(3), Some("p-boss"), Some("pos-plain")),
            org("p-nolevel", Some("nolevel"), None, Some("p-boss"), Some("pos-plain")),
            org("p-ceo3", Some("ceo3"), Some(3), Some("p-boss"), Some("pos-ceo")),
            org("p-lonely", Some("lonely"), Some(2), None, Some("pos-plain")),
        ];
        let today = "2026-01-15";
        assert!(issues(&people[1], &people, &positions, today).is_empty());
        assert!(issues(&people[2], &people, &positions, today)
            .contains(&"Assign one of the six staff levels."));
        assert!(issues(&people[3], &people, &positions, today).contains(&"The CEO must have Level 1."));
        assert_eq!(
            issues(&people[4], &people, &positions, today),
            vec!["Assign a reporting manager."]
        );
        let mut junior_boss = boss;
        junior_boss.level_number = Some(5);
        let team = vec![
            junior_boss,
            org("p-junior", Some("junior"), Some(2), Some("p-boss"), Some("pos-plain")),
        ];
        assert!(issues(&team[1], &team, &positions, today)
            .contains(&"The reporting manager must have a more senior level."));
    }

    #[test]
    fn spending_members_apply_role_level_and_issue_rules() {
        let positions = vec![pos("pos-ceo", 1), pos("pos-plain", 0)];
        let people = vec![
            org("p-boss", Some("boss"), Some(1), None, Some("pos-ceo")),
            org("p-mgr", Some("mgr"), Some(4), Some("p-boss"), Some("pos-plain")),
            org("p-senior", Some("senior"), Some(5), Some("p-boss"), Some("pos-plain")),
            org("p-broken", Some("broken"), None, Some("p-boss"), Some("pos-plain")),
        ];
        let accounts: HashSet<String> = HashSet::from([
            "boss".to_owned(),
            "mgr".to_owned(),
            "senior".to_owned(),
            "broken".to_owned(),
        ]);
        let approvers = spending_members(
            &people,
            &positions,
            &accounts,
            Some("finance_approver"),
            "2026-01-15",
        );
        assert_eq!(
            approvers,
            vec![
                ("boss".to_owned(), Some(1)),
                ("mgr".to_owned(), Some(4))
            ]
        );
        let everyone = spending_members(&people, &positions, &accounts, None, "2026-01-15");
        assert!(everyone.iter().any(|(user, _)| user == "senior"));
        assert!(!everyone.iter().any(|(user, _)| user == "broken"));
    }

    #[test]
    fn today_of_uses_utc_calendar_days() {
        assert_eq!(today_of(0), "1970-01-01");
        assert_eq!(today_of(86_400_000), "1970-01-02");
        assert_eq!(today_of(-1), "1969-12-31");
        assert_eq!(today_of(1_767_225_600_000), "2026-01-01");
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

            let routed = read_employee_request_access(
                &mut tx,
                &scope,
                &actor("requester-1", "a-req", "branch-1", "dept-1"),
                "req-route",
                false,
                NOW,
            )
            .await
            .unwrap();
            assert!(routed.own);
            assert!(routed.approval_pool_empty);
            assert_eq!(
                routed.route_blocked_reason.as_deref(),
                Some("An active employee or contractor engagement and account are required in this company.")
            );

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
