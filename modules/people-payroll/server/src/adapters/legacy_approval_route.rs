//! Owner-local legacy approval route computation: exact Rust port
//! of the retained `requestRoute(company, requester, kind,
//! excluded)` (`operations/application/staff-policy.ts`) that
//! `initializeLegacyApproval` consumes for expense and leave
//! records, producing the workflow-shaped route
//! (`legacy_approval_init` in the workflow crate) field-for-field.
//!
//! Retained semantics mirrored exactly:
//! - claimant resolved through the active-staff exactly-one rule
//!   (landed `claimant_staff` over `staff_people`, same messages);
//!   failures yield the route scope `{company, null, null}` and the
//!   failure message as `blocked_reason` — the oracle converts any
//!   `BusinessRuleError` in the route body to that blocked shape.
//! - **Expense:** department required; the named department head
//!   (`staff_policy_request_route_head` plan, verbatim) with
//!   exactly one active engagement; reviewer is the head, or —
//!   when head *is* the requester — the next reporting-chain
//!   manager, or the top holding owner; forbidden (requester ∪
//!   exclusions) reviewer blocks. One `department`/`holding_owner`
//!   step. Checks: head-version EXISTS first, then per-person
//!   engagement-version EXISTS guards (staff, head, chain deduped
//!   by engagement).
//! - **Leave:** reporting-chain manager (`named`) or, for
//!   self-service top-level staff, the holding owner; named
//!   managers must pass the manager-authority effect
//!   (`pc_staff_request_route`, verbatim); then an independent
//!   `hr_admin` step. Checks: engagement guards for staff+manager
//!   only (no head check).
//! - Eligible role users execute the identity
//!   `pc_eligible_role_users` predicate verbatim
//!   (`SQL_ELIGIBLE_ROLE_USERS` in `expense_approval.rs`, binds
//!   `[company, role, now, now, role, branch, department]`).
//! - Route-check SQL texts are byte-identical to the retained
//!   operations renderings (`operationsJoinSourceExists` /
//!   `operationsOwnerVersionExists` over the closed owner
//!   projections), so composition can hand the checks to the
//!   workflow init batch's snapshot guards unchanged.
//!
//! This crate has no organization/identity-access dependency:
//! the two small fixed predicates above (head read, manager
//! authority) execute verbatim with their registered-plan
//! provenance, the `expense_approval` precedent. Fresh assignment
//! authority and the purchased-read wrapper stay composition-side.
use crate::adapters::expense_approval::SQL_ELIGIBLE_ROLE_USERS;
use crate::adapters::expense_route::claimant_staff;
use crate::adapters::staff_facts::StaffPersonFact;
use crate::adapters::staff_facts::staff_people;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::collections::HashSet;

type Error = PgTransactionError<BusinessError>;

/// One snapshot guard descriptor, field-identical to the workflow
/// init route check (`LegacyRouteCheck` there).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegacyApprovalRouteCheckFact {
    pub query: String,
    pub args: Vec<Value>,
}

/// One routed step, field-identical to the workflow init route
/// step (`LegacyApprovalRouteStep` there): approver + authority
/// only, which is all the legacy step insert persists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegacyApprovalRouteStepFact {
    pub user_id: String,
    pub authority: String,
}

/// Route computation result, field-identical to the workflow init
/// route (`LegacyApprovalRoute` there). On blocked verdicts steps
/// and checks are empty and `blocked_reason` carries the retained
/// message; scope is the claimant's staff scope once resolved,
/// else company with null branch/department.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegacyApprovalRouteFact {
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub blocked_reason: Option<String>,
    pub checks: Vec<LegacyApprovalRouteCheckFact>,
    pub steps: Vec<LegacyApprovalRouteStepFact>,
}

impl LegacyApprovalRouteFact {
    fn blocked(
        branch_id: Option<String>,
        department_id: Option<String>,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            branch_id,
            department_id,
            blocked_reason: Some(reason.into()),
            checks: Vec::new(),
            steps: Vec::new(),
        }
    }
}

/// Retained head-version guard SQL (operations
/// `operationsJoinSourceExists` over the closed department_heads /
/// organization_nodes projections, default separators).
const HEAD_CHECK_SQL: &str = "EXISTS(SELECT 1 FROM (SELECT \"department_id\",\"company_id\",\"person_id\",\"version\",\"updated_by\",\"updated_at\" FROM department_heads) h JOIN (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n ON n.id=h.department_id WHERE h.department_id=? AND h.company_id=? AND h.version=? AND n.status='active')";

/// Retained engagement-version guard SQL (operations
/// `operationsOwnerVersionExists` over the closed hr_engagements
/// projection with the active tail).
const ENGAGEMENT_CHECK_SQL: &str = "EXISTS(SELECT 1 FROM (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) hr_engagements WHERE id=? AND company_id=? AND version=? AND status='active')";

/// Department-head guard check (binds: department, company,
/// head version).
pub fn legacy_route_head_check(
    department_id: &str,
    company_id: &str,
    head_version: i64,
) -> LegacyApprovalRouteCheckFact {
    LegacyApprovalRouteCheckFact {
        query: HEAD_CHECK_SQL.to_owned(),
        args: vec![
            Value::String(department_id.to_owned()),
            Value::String(company_id.to_owned()),
            Value::Number(head_version.into()),
        ],
    }
}

/// Engagement-version guard check for one routed person (binds:
/// engagement id, company, engagement version).
pub fn legacy_route_engagement_check(
    person: &StaffPersonFact,
    company_id: &str,
) -> LegacyApprovalRouteCheckFact {
    LegacyApprovalRouteCheckFact {
        query: ENGAGEMENT_CHECK_SQL.to_owned(),
        args: vec![
            Value::String(person.engagement_id.clone()),
            Value::String(company_id.to_owned()),
            Value::Number(person.engagement_version.into()),
        ],
    }
}

/// Department-head read, verbatim organization plan
/// `staff_policy_request_route_head` (binds: company, department).
const SQL_REQUEST_ROUTE_HEAD: &str = "SELECT h.person_id,h.version FROM department_heads h JOIN organization_nodes n ON n.id=h.department_id WHERE h.company_id=$1 AND h.department_id=$2 AND n.company_id=h.company_id AND n.status='active' AND n.kind='department'";

/// Manager-authority effect, verbatim identity plan
/// `PC_STAFF_REQUEST_ROUTE` (binds: user, company, now, now, now,
/// branch, department).
const SQL_MANAGER_AUTHORITY: &str = "SELECT 1 FROM assignments WHERE user_id=$1 AND company_id=$2 AND iam_role_allows(role,company_id,'workflow.people_manager') AND revoked_at IS NULL AND valid_from<=$3 AND valid_until>$4 AND iam_assignment_active(id,$5) AND (scope_kind='holding' OR scope_kind='branch' AND scope_node_id=$6 OR scope_kind='department' AND scope_node_id=$7)";

/// Retained `reportingChain` mirror: walk `manager_person_id`
/// links from the person's engagement, with the retained cycle
/// (incl. depth cap) and exactly-one-match errors as blocked
/// reasons.
pub fn legacy_reporting_chain(
    people: &[StaffPersonFact],
    person_id: &str,
) -> Result<Vec<StaffPersonFact>, String> {
    let mut chain = Vec::new();
    let mut seen: HashSet<&str> = HashSet::from([person_id]);
    let mut next = people
        .iter()
        .find(|person| person.person_id == person_id)
        .and_then(|person| person.manager_person_id.as_deref());
    while let Some(manager_id) = next {
        if seen.contains(manager_id) {
            return Err("A reporting cycle must be corrected before submission.".to_owned());
        }
        seen.insert(manager_id);
        let matches: Vec<&StaffPersonFact> = people
            .iter()
            .filter(|person| person.person_id == manager_id)
            .collect();
        if matches.len() != 1 {
            return Err(
                "The reporting manager needs one active engagement and account.".to_owned(),
            );
        }
        chain.push(matches[0].clone());
        next = matches[0].manager_person_id.as_deref();
        if chain.len() > 100 {
            return Err("A reporting cycle must be corrected before submission.".to_owned());
        }
    }
    Ok(chain)
}

async fn eligible_role_users(
    connection: &mut PgConnection,
    company_id: &str,
    role: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    now: TimestampMillis,
) -> Result<Vec<String>, Error> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_ELIGIBLE_ROLE_USERS))
        .bind(company_id)
        .bind(role)
        .bind(now.get())
        .bind(now.get())
        .bind(role)
        .bind(branch_id)
        .bind(department_id)
        .fetch_all(&mut *connection)
        .await?;
    let mut ids = Vec::with_capacity(rows.len());
    for row in &rows {
        ids.push(row.try_get::<String, _>("user_id")?);
    }
    Ok(ids)
}

async fn manager_authority(
    connection: &mut PgConnection,
    manager_user_id: &str,
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    now: TimestampMillis,
) -> Result<bool, Error> {
    let found = sqlx::query(sqlx::AssertSqlSafe(SQL_MANAGER_AUTHORITY))
        .bind(manager_user_id)
        .bind(company_id)
        .bind(now.get())
        .bind(now.get())
        .bind(now.get())
        .bind(branch_id)
        .bind(department_id)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(found.is_some())
}

async fn read_self_service_top_level(
    connection: &mut PgConnection,
    engagement_id: &str,
) -> Result<bool, Error> {
    let flag = sqlx::query_scalar::<_, Option<bool>>(
        "SELECT self_service_top_level FROM hr_engagements WHERE id = $1",
    )
    .bind(engagement_id)
    .fetch_optional(&mut *connection)
    .await?;
    Ok(flag.flatten().unwrap_or(false))
}

fn exactly_one<'a>(people: &'a [StaffPersonFact], user_id: &str) -> Option<&'a StaffPersonFact> {
    let mut matches = people.iter().filter(|person| person.user_id == user_id);
    match (matches.next(), matches.next()) {
        (Some(person), None) => Some(person),
        _ => None,
    }
}

/// The retained `requestRoute` computation for legacy expense and
/// leave initialization, on the caller's connection. `excluded`
/// carries the oracle's caller exclusions (for expenses the
/// record's creator/preparer; for leave, empty at the retained
/// call sites). Blocked verdicts return as
/// `LegacyApprovalRouteFact` data (never errors), exactly like the
/// oracle's route shape; only persistence failures error.
pub async fn legacy_approval_route(
    connection: &mut PgConnection,
    company_id: &str,
    requester_user_id: &str,
    record_type: &str,
    excluded: &[String],
    now: TimestampMillis,
) -> Result<LegacyApprovalRouteFact, Error> {
    let staff = match claimant_staff(connection, company_id, requester_user_id).await? {
        Ok(staff) => staff,
        Err(reason) => return Ok(LegacyApprovalRouteFact::blocked(None, None, reason)),
    };
    let scope_branch = staff.branch_id.clone();
    let scope_department = staff.department_id.clone();
    let blocked = |reason: &str| {
        LegacyApprovalRouteFact::blocked(
            scope_branch.clone(),
            scope_department.clone(),
            reason.to_owned(),
        )
    };

    if record_type == "leave" {
        let people = staff_people(connection, company_id)
            .await
            .map_err(PgTransactionError::from)?;
        let chain = match legacy_reporting_chain(&people, &staff.person_id) {
            Ok(chain) => chain,
            Err(reason) => return Ok(blocked(&reason)),
        };
        let mut forbidden: HashSet<&str> =
            HashSet::from([requester_user_id, staff.user_id.as_str()]);
        forbidden.extend(excluded.iter().map(String::as_str));
        let (manager, authority) = match chain.first() {
            Some(manager) => (manager.clone(), "named"),
            None => {
                if !read_self_service_top_level(connection, &staff.engagement_id).await? {
                    return Ok(blocked(
                        "Ask HR to set your reporting manager, or explicitly confirm a top-level engagement in People settings.",
                    ));
                }
                let owners = eligible_role_users(
                    connection,
                    company_id,
                    "holding_owner",
                    scope_branch.as_deref(),
                    scope_department.as_deref(),
                    now,
                )
                .await?;
                let owner = owners.iter().find(|id| {
                    !forbidden.contains(id.as_str()) && exactly_one(&people, id).is_some()
                });
                let Some(owner) = owner else {
                    return Ok(blocked(
                        "Configure an independent company owner for this top-level staff member.",
                    ));
                };
                (
                    exactly_one(&people, owner)
                        .expect("eligible owner has one engagement")
                        .clone(),
                    "holding_owner",
                )
            }
        };
        if forbidden.contains(manager.user_id.as_str()) {
            return Ok(blocked("An independent reporting manager is required."));
        }
        if authority == "named"
            && !manager_authority(
                connection,
                &manager.user_id,
                company_id,
                scope_branch.as_deref(),
                scope_department.as_deref(),
                now,
            )
            .await?
        {
            return Ok(blocked(
                "Ask HR to give the reporting manager approval authority for your Company scope.",
            ));
        }
        forbidden.insert(manager.user_id.as_str());
        let hr_users = eligible_role_users(
            connection,
            company_id,
            "hr_admin",
            scope_branch.as_deref(),
            scope_department.as_deref(),
            now,
        )
        .await?;
        let hr_user = hr_users
            .iter()
            .find(|id| !forbidden.contains(id.as_str()) && exactly_one(&people, id).is_some());
        let Some(hr_user) = hr_user else {
            return Ok(blocked(
                "Configure an eligible HR reviewer independent of the requester and reporting manager.",
            ));
        };
        let checks = [&staff, &manager]
            .iter()
            .map(|person| legacy_route_engagement_check(person, company_id))
            .collect();
        return Ok(LegacyApprovalRouteFact {
            branch_id: scope_branch,
            department_id: scope_department,
            blocked_reason: None,
            checks,
            steps: vec![
                LegacyApprovalRouteStepFact {
                    user_id: manager.user_id.clone(),
                    authority: authority.to_owned(),
                },
                LegacyApprovalRouteStepFact {
                    user_id: hr_user.clone(),
                    authority: "hr_admin".to_owned(),
                },
            ],
        });
    }

    // Expense arm (retained default for every non-leave kind).
    let Some(department_id) = staff.department_id.clone() else {
        return Ok(blocked("Set the requester's department before submission."));
    };
    let head_row = sqlx::query(sqlx::AssertSqlSafe(SQL_REQUEST_ROUTE_HEAD))
        .bind(company_id)
        .bind(&department_id)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(head_row) = head_row else {
        return Ok(blocked(
            "Configure a named head for the requester's department.",
        ));
    };
    let head_person_id: String = head_row.try_get("person_id")?;
    let head_version: i64 = head_row.try_get("version")?;
    let people = staff_people(connection, company_id)
        .await
        .map_err(PgTransactionError::from)?;
    let heads: Vec<&StaffPersonFact> = people
        .iter()
        .filter(|person| person.person_id == head_person_id)
        .collect();
    if heads.len() != 1 {
        return Ok(blocked(
            "The department head needs one active engagement and account.",
        ));
    }
    let head = heads[0].clone();
    let chain = match legacy_reporting_chain(&people, &head_person_id) {
        Ok(chain) => chain,
        Err(reason) => return Ok(blocked(&reason)),
    };
    let forbidden: HashSet<&str> = HashSet::from([requester_user_id]);
    let forbidden: HashSet<&str> = forbidden
        .union(&excluded.iter().map(String::as_str).collect::<HashSet<_>>())
        .copied()
        .collect();
    let (reviewer, authority) = if head_person_id == staff.person_id {
        if let Some(manager) = chain.first() {
            (manager.clone(), "department")
        } else {
            let owners = eligible_role_users(
                connection,
                company_id,
                "holding_owner",
                scope_branch.as_deref(),
                scope_department.as_deref(),
                now,
            )
            .await?;
            let owner = owners
                .iter()
                .find(|id| !forbidden.contains(id.as_str()) && exactly_one(&people, id).is_some());
            let Some(owner) = owner else {
                return Ok(blocked(
                    "Configure an independent company owner at the top of the reporting chain.",
                ));
            };
            (
                exactly_one(&people, owner)
                    .expect("eligible owner has one engagement")
                    .clone(),
                "holding_owner",
            )
        }
    } else {
        (head.clone(), "department")
    };
    if forbidden.contains(reviewer.user_id.as_str()) {
        return Ok(blocked("An independent department approver is required."));
    }
    // Retained check set: head guard first, then engagement guards
    // for staff/head/chain deduped by engagement (first wins).
    let mut checks = vec![legacy_route_head_check(
        &department_id,
        company_id,
        head_version,
    )];
    let mut seen_engagements: HashSet<&str> = HashSet::new();
    for person in [&staff, &head].into_iter().chain(chain.iter()) {
        if seen_engagements.insert(person.engagement_id.as_str()) {
            checks.push(legacy_route_engagement_check(person, company_id));
        }
    }
    Ok(LegacyApprovalRouteFact {
        branch_id: scope_branch,
        department_id: scope_department,
        blocked_reason: None,
        checks,
        steps: vec![LegacyApprovalRouteStepFact {
            user_id: reviewer.user_id.clone(),
            authority: authority.to_owned(),
        }],
    })
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::TimestampMillis;

    const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

    fn person(
        user: &str,
        person_id: &str,
        engagement: &str,
        version: i64,
        manager: Option<&str>,
        department: Option<&str>,
    ) -> StaffPersonFact {
        StaffPersonFact {
            user_id: user.into(),
            person_id: person_id.into(),
            legal_name: user.into(),
            branch_id: Some("branch-1".into()),
            department_id: department.map(str::to_owned),
            position_id: None,
            level_id: None,
            level_number: None,
            manager_person_id: manager.map(str::to_owned),
            engagement_id: engagement.into(),
            engagement_version: version,
        }
    }

    #[test]
    fn reporting_chain_matches_retained_walk_and_errors() {
        let people = vec![
            person("req", "p-req", "e-req", 1, Some("p-mgr"), Some("dept-1")),
            person("mgr", "p-mgr", "e-mgr", 2, Some("p-boss"), Some("dept-1")),
            person("boss", "p-boss", "e-boss", 3, None, Some("dept-1")),
        ];
        let chain = legacy_reporting_chain(&people, "p-req").unwrap();
        assert_eq!(
            chain.iter().map(|p| p.user_id.as_str()).collect::<Vec<_>>(),
            vec!["mgr", "boss"]
        );
        // Cycle: mgr's manager points back at the requester.
        let mut cyclic = people.clone();
        cyclic[1].manager_person_id = Some("p-req".into());
        assert_eq!(
            legacy_reporting_chain(&cyclic, "p-req").unwrap_err(),
            "A reporting cycle must be corrected before submission."
        );
        // Missing manager engagement: unavailable.
        let mut orphan = people.clone();
        orphan[0].manager_person_id = Some("p-ghost".into());
        assert_eq!(
            legacy_reporting_chain(&orphan, "p-req").unwrap_err(),
            "The reporting manager needs one active engagement and account."
        );
        // Unknown person: empty chain (retained find()?.manager).
        assert!(
            legacy_reporting_chain(&people, "p-none")
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn route_check_sql_is_byte_identical_to_retained_renderings() {
        let head = legacy_route_head_check("dept-1", "company", 5);
        assert_eq!(
            head.query,
            "EXISTS(SELECT 1 FROM (SELECT \"department_id\",\"company_id\",\"person_id\",\"version\",\"updated_by\",\"updated_at\" FROM department_heads) h JOIN (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n ON n.id=h.department_id WHERE h.department_id=? AND h.company_id=? AND h.version=? AND n.status='active')"
        );
        assert_eq!(
            head.args,
            vec![
                Value::String("dept-1".into()),
                Value::String("company".into()),
                Value::Number(5.into())
            ]
        );
        let engagement = legacy_route_engagement_check(
            &person("req", "p-req", "e-req", 7, None, Some("dept-1")),
            "company",
        );
        assert!(
            engagement
                .query
                .starts_with("EXISTS(SELECT 1 FROM (SELECT \"id\",\"person_id\",\"company_id\"")
        );
        assert!(engagement
            .query
            .contains("FROM hr_engagements) hr_engagements WHERE id=? AND company_id=? AND version=? AND status='active')"));
        assert_eq!(
            engagement.args,
            vec![
                Value::String("e-req".into()),
                Value::String("company".into()),
                Value::Number(7.into())
            ]
        );
    }

    async fn setup(pool: &erpx_platform_runtime_server::public::postgres::DatabasePool) {
        use erpx_platform_runtime_server::public::postgres::{
            MigrationTrack, load_migrations, migrate_database,
        };
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id,status) VALUES \
             ('company','company','main-company','Company','company',NULL,'active'),\
             ('branch-1','branch','main','Main branch','company','branch-1','active'),\
             ('dept-1','department','ops','Operations','company','branch-1','active'),\
             ('dept-2','department','empty','Empty Dept','company','branch-1','active');\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('company','expense_reviewer','Expense Reviewer',true,1,'active'),\
             ('company','people_manager_role','People Manager',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('company','expense_reviewer',1,'[\"expense.review.read\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0),\
             ('company','people_manager_role',1,'[\"workflow.people_manager\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-req','requester-1','company','Requester One','TH','active',1,'system',0,0),\
             ('p-head','head-user','company','Head User','TH','active',1,'system',0,0),\
             ('p-mgr','manager-user','company','Manager User','TH','active',1,'system',0,0),\
             ('p-hr','hr-user','company','Hr User','TH','active',1,'system',0,0),\
             ('p-owner','owner-user','company','Owner User','TH','active',1,'system',0,0),\
             ('p-self','self-user','company','Self User','TH','active',1,'system',0,0),\
             ('p-nodept','nodept-user','company','No Dept','TH','active',1,'system',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,job_title,currency,version,created_by,created_at,updated_at,self_service_top_level) VALUES \
             ('e-req','p-req','company','branch-1','dept-1','employee','salaried','active','2020-01-01',NULL,'p-head','Finance','THB',1,'system',0,0,false),\
             ('e-head','p-head','company','branch-1','dept-1','employee','salaried','active','2020-01-01',NULL,NULL,'Finance','THB',1,'system',0,0,false),\
             ('e-mgr','p-mgr','company','branch-1','dept-1','employee','salaried','active','2020-01-01',NULL,NULL,'Finance','THB',1,'system',0,0,false),\
             ('e-hr','p-hr','company','branch-1',NULL,'employee','salaried','active','2020-01-01',NULL,NULL,'HR','THB',1,'system',0,0,false),\
             ('e-owner','p-owner','company',NULL,NULL,'employee','salaried','active','2020-01-01',NULL,NULL,'Executive','THB',1,'system',0,0,false),\
             ('e-self','p-self','company','branch-1','dept-1','employee','salaried','active','2020-01-01',NULL,'p-mgr','Finance','THB',1,'system',0,0,false),\
             ('e-nodept','p-nodept','company','branch-1',NULL,'employee','salaried','active','2020-01-01',NULL,'p-mgr','Finance','THB',1,'system',0,0,false);\
             INSERT INTO department_heads(department_id,company_id,person_id,version,updated_by,updated_at) VALUES \
             ('dept-1','company','p-head',5,'system',0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-req','requester-1','employee','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-head','head-user','employee','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-mgr','manager-user','people_manager_role','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-hr','hr-user','hr_admin','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-owner','owner-user','holding_owner','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-self','self-user','employee','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-nodept','nodept-user','employee','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn legacy_route_expense_and_leave_over_postgres() {
        use sqlx::Connection as _;
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        super::fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();

            // Expense happy: single department step from the named
            // head; head check first, then engagement checks for
            // staff+head (deduped).
            let route = legacy_approval_route(
                &mut transaction,
                "company",
                "requester-1",
                "expense",
                &["creator-x".to_string(), "preparer-x".to_string()],
                NOW,
            )
            .await
            .unwrap();
            assert_eq!(route.blocked_reason, None);
            assert_eq!(route.branch_id.as_deref(), Some("branch-1"));
            assert_eq!(route.department_id.as_deref(), Some("dept-1"));
            assert_eq!(
                route.steps,
                vec![LegacyApprovalRouteStepFact {
                    user_id: "head-user".into(),
                    authority: "department".into(),
                }]
            );
            assert_eq!(route.checks.len(), 3);
            assert_eq!(
                route.checks[0].args,
                vec![
                    Value::String("dept-1".into()),
                    Value::String("company".into()),
                    Value::Number(5.into())
                ]
            );
            assert_eq!(
                route.checks[1].args[0],
                Value::String("e-req".into())
            );
            assert_eq!(
                route.checks[2].args[0],
                Value::String("e-head".into())
            );

            // Exclusions effect: excluding the head blocks with the
            // retained self-approval message.
            let route = legacy_approval_route(
                &mut transaction,
                "company",
                "requester-1",
                "expense",
                &["head-user".to_string()],
                NOW,
            )
            .await
            .unwrap();
            assert_eq!(
                route.blocked_reason.as_deref(),
                Some("An independent department approver is required.")
            );
            assert!(route.steps.is_empty());

            // No department on the claimant engagement.
            let route = legacy_approval_route(
                &mut transaction,
                "company",
                "nodept-user",
                "expense",
                &[],
                NOW,
            )
            .await
            .unwrap();
            assert_eq!(
                route.blocked_reason.as_deref(),
                Some("Set the requester's department before submission.")
            );

            // Unknown claimant: staff-link blocked, null scope.
            let route = legacy_approval_route(
                &mut transaction,
                "company",
                "ghost-user",
                "expense",
                &[],
                NOW,
            )
            .await
            .unwrap();
            assert_eq!(
                route.blocked_reason.as_deref(),
                Some(
                    "An active employee or contractor engagement and account are required in this company."
                )
            );
            assert_eq!(route.branch_id, None);
            assert_eq!(route.department_id, None);

            // Leave happy: manager (named) then HR step; engagement
            // checks only (staff + manager), no head check.
            let route = legacy_approval_route(
                &mut transaction,
                "company",
                "self-user",
                "leave",
                &[],
                NOW,
            )
            .await
            .unwrap();
            assert_eq!(route.blocked_reason, None);
            assert_eq!(
                route.steps,
                vec![
                    LegacyApprovalRouteStepFact {
                        user_id: "manager-user".into(),
                        authority: "named".into(),
                    },
                    LegacyApprovalRouteStepFact {
                        user_id: "hr-user".into(),
                        authority: "hr_admin".into(),
                    },
                ]
            );
            assert_eq!(route.checks.len(), 2);
            assert_eq!(
                route.checks[0].args[0],
                Value::String("e-self".into())
            );
            assert_eq!(
                route.checks[1].args[0],
                Value::String("e-mgr".into())
            );

            // Leave exclusions: excluding the manager blocks as
            // self-approval.
            let route = legacy_approval_route(
                &mut transaction,
                "company",
                "self-user",
                "leave",
                &["manager-user".to_string()],
                NOW,
            )
            .await
            .unwrap();
            assert_eq!(
                route.blocked_reason.as_deref(),
                Some("An independent reporting manager is required.")
            );

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
