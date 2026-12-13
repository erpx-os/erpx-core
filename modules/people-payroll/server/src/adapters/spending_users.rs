//! Owner-local `spendingUsers` read for Workflow spending routes.
//!
//! Exact Rust port of the retained TypeScript
//! `createSpendingUsers` (`application/expense-routing.ts`) over
//! `reportingRosterFacts` + `workflowStaffRoleUsers`
//! (`adapters/expense-routing.ts`):
//!
//! 1. the Organization roster people/positions for the company (the
//!    retained `organizationRoster` rows, via the Organization
//!    roster-read SQL verbatim);
//! 2. the scoped workflow-role account set (`pc_workflow_role_users`,
//!    Identity Access plan, renumbered `$n` exactly as the Workflow
//!    flow-resolution extraction carries it) for
//!    `(scope, role)` at `now`;
//! 3. the retained filter, in roster order: a linked account in the
//!    role set, active engagement and person, engagement covering
//!    `today` (the UTC date of `now`), no `reportingIssues`, and —
//!    for `finance_approver` only — a staff level number of 1..=4.
//!
//! `reportingIssues` is ported pure below (Organization
//! `organization-domain.ts`); this crate has no Organization or
//! Identity Access dependency edge, so the two registered plan
//! statements are carried byte-for-byte with provenance instead of
//! retyped variants, following the Workflow flow-resolution adapter.
//! The production clock binds are explicit: `now` is the retained
//! `Date.now()` role-read bind and the same instant's UTC date is the
//! retained `ports.today()` roster bind.
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use sqlx::{PgConnection, Row};
use std::collections::HashSet;

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// The retained `RecordScope` binds of `spendingUsers(scope, role)`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SpendingScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// One eligible spending user: the retained roster projection subset
/// the invoice branch consumes (`user_id`), plus the identity/level
/// facts the retained filter decided on.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SpendingUserFact {
    pub user_id: String,
    pub person_id: String,
    pub legal_name: String,
    pub level_number: Option<i64>,
}

/// One Organization roster person row (`organizationRoster` people).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RosterPerson {
    pub person_id: String,
    pub user_id: Option<String>,
    pub legal_name: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub position_id: Option<String>,
    pub manager_person_id: Option<String>,
    pub level_id: Option<String>,
    pub level_number: Option<i64>,
    pub engagement_id: String,
    pub engagement_version: i64,
    pub status: String,
    pub person_status: String,
    pub start_date: String,
    pub end_date: Option<String>,
}

/// One Organization roster position row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RosterPosition {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub is_ceo: i64,
    pub active: i64,
}

/// Retained `reportingIssues(person, people, positions, today)`
/// (Organization `organization-domain.ts`), ported exactly: reports-to
/// edges express actual management, not inferred rank adjacency.
pub fn reporting_issues(
    person: &RosterPerson,
    people: &[RosterPerson],
    positions: &[RosterPosition],
    today: &str,
) -> Vec<&'static str> {
    let mut issues: Vec<&'static str> = Vec::new();
    let position = positions
        .iter()
        .find(|p| Some(p.id.as_str()) == person.position_id.as_deref() && p.active == 1);
    if person.level_number.is_none_or(|level| level == 0) {
        issues.push("Assign one of the six staff levels.");
    }
    if position.is_none() {
        issues.push("Assign an active position.");
    }
    if let Some(position) = position {
        if position.company_id != person.company_id
            || (position.branch_id.is_some() && position.branch_id != person.branch_id)
            || (position.department_id.is_some() && position.department_id != person.department_id)
        {
            issues.push("Position does not match staff placement.");
        }
        if position.is_ceo != 0 && person.level_number != Some(1) {
            issues.push("The CEO must have Level 1.");
        }
    }
    let Some(manager_person_id) = &person.manager_person_id else {
        if position.is_none_or(|p| p.is_ceo == 0) {
            issues.push("Assign a reporting manager.");
        }
        return issues;
    };
    let mut seen: HashSet<&str> = HashSet::from([person.person_id.as_str()]);
    let mut current: &RosterPerson = person;
    let mut next_id: Option<&str> = Some(manager_person_id.as_str());
    while let Some(wanted) = next_id {
        if seen.contains(wanted) {
            issues.push("Correct the circular reporting relationship.");
            break;
        }
        seen.insert(wanted);
        let managers: Vec<&RosterPerson> = people
            .iter()
            .filter(|p| {
                p.person_id == wanted
                    && p.status == "active"
                    && p.person_status == "active"
                    && p.start_date.as_str() <= today
                    && p.end_date.as_deref().is_none_or(|end| end >= today)
            })
            .collect();
        let manager = if managers.len() == 1 {
            Some(managers[0])
        } else {
            None
        };
        let Some(manager) = manager.filter(|m| m.company_id == person.company_id) else {
            issues.push("The reporting manager needs one active engagement in this company.");
            break;
        };
        if manager.level_number.is_none_or(|level| level == 0)
            || current.level_number.is_none_or(|level| level == 0)
            || manager.level_number >= current.level_number
        {
            issues.push("The reporting manager must have a more senior level.");
        }
        current = manager;
        next_id = current.manager_person_id.as_deref();
    }
    issues
}

/// The retained `createSpendingUsers` filter over already-read roster
/// facts, in roster order.
pub fn filter_spending_users(
    people: &[RosterPerson],
    positions: &[RosterPosition],
    accounts: &HashSet<String>,
    role: Option<&str>,
    today: &str,
) -> Vec<SpendingUserFact> {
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
                && reporting_issues(person, people, positions, today).is_empty()
                && (role != Some("finance_approver")
                    || person.level_number.is_some_and(|level| level <= 4))
        })
        .map(|person| SpendingUserFact {
            user_id: person.user_id.clone().unwrap_or_default(),
            person_id: person.person_id.clone(),
            legal_name: person.legal_name.clone(),
            level_number: person.level_number,
        })
        .collect()
}

/// UTC `YYYY-MM-DD` of a millisecond timestamp (the retained
/// `new Date().toISOString().slice(0, 10)` bind).
pub fn today_of(now_ms: i64) -> String {
    let days = now_ms.div_euclid(86_400_000);
    // Civil-from-days (Howard Hinnant), days since 1970-01-01.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as i64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

/// `pc_workflow_role_users` (Identity Access `control_read_plan.rs`),
/// `$n` dialect exactly as carried by the Workflow flow-resolution
/// extraction. Binds: company, now, now, company, role, role, now,
/// now, branch, department, branch, branch, department, department.
const SQL_WORKFLOW_ROLE_USERS: &str = r#"SELECT staff.user_id FROM (SELECT p.id person_id,p.user_id,p.legal_name,e.id engagement_id,e.version engagement_version,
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

/// Organization roster-read people SQL (`postgres_roster.rs`,
/// `PgOrganizationRoster::roster_people`), verbatim.
const SQL_ROSTER_PEOPLE: &str = "SELECT p.id person_id,p.user_id,p.legal_name,p.email,p.version::bigint person_version, \
     p.status person_status,e.id engagement_id,e.version::bigint engagement_version, \
     e.company_id,e.branch_id,e.department_id,e.position_id,e.manager_person_id, \
     e.level_id,l.level_number::bigint level_number,l.name level_name,e.status, \
     e.start_date,e.end_date,e.job_title \
     FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id \
     LEFT JOIN staff_levels l ON l.id=e.level_id AND l.company_id=e.company_id AND l.active=1 \
     WHERE p.company_id=$1 AND p.merged_into_id IS NULL AND p.status<>'archived' \
     AND e.worker_type='employee' AND e.status<>'ended' \
     ORDER BY p.legal_name,e.id";

/// Organization roster-read positions SQL (`postgres_roster.rs`,
/// `PgOrganizationRoster::roster_positions`), verbatim.
const SQL_ROSTER_POSITIONS: &str = "SELECT p.id,p.company_id,p.branch_id,p.department_id,p.title,p.level_id, \
     p.reports_to_position_id,p.requirements, \
     p.is_ceo::bigint is_ceo,p.roster_required::bigint roster_required, \
     p.active::bigint active,p.version::bigint version, \
     l.level_number::bigint level_number \
     FROM organization_positions p \
     JOIN staff_levels l ON l.id=p.level_id AND l.company_id=p.company_id \
     WHERE p.company_id=$1 ORDER BY l.level_number,p.title,p.id";

fn roster_person(row: &sqlx::postgres::PgRow) -> Result<RosterPerson, sqlx::Error> {
    Ok(RosterPerson {
        person_id: row.try_get("person_id")?,
        user_id: row.try_get("user_id")?,
        legal_name: row.try_get("legal_name")?,
        company_id: row.try_get("company_id")?,
        branch_id: row.try_get("branch_id")?,
        department_id: row.try_get("department_id")?,
        position_id: row.try_get("position_id")?,
        manager_person_id: row.try_get("manager_person_id")?,
        level_id: row.try_get("level_id")?,
        level_number: row.try_get("level_number")?,
        engagement_id: row.try_get("engagement_id")?,
        engagement_version: row.try_get("engagement_version")?,
        status: row.try_get("status")?,
        person_status: row.try_get("person_status")?,
        start_date: row.try_get("start_date")?,
        end_date: row.try_get("end_date")?,
    })
}

fn roster_position(row: &sqlx::postgres::PgRow) -> Result<RosterPosition, sqlx::Error> {
    Ok(RosterPosition {
        id: row.try_get("id")?,
        company_id: row.try_get("company_id")?,
        branch_id: row.try_get("branch_id")?,
        department_id: row.try_get("department_id")?,
        is_ceo: row.try_get("is_ceo")?,
        active: row.try_get("active")?,
    })
}

/// The Organization roster people/positions for one company on the
/// caller's connection (the retained `organizationRoster` rows the
/// expense-route stack's profile step consumes). Reuses the same two
/// statements as [`spending_users`]; no SQL is retyped.
pub async fn roster_facts(
    connection: &mut PgConnection,
    company_id: &str,
) -> TxResult<(Vec<RosterPerson>, Vec<RosterPosition>)> {
    let people_rows = sqlx::query(SQL_ROSTER_PEOPLE)
        .bind(company_id)
        .fetch_all(&mut *connection)
        .await?;
    let people: Vec<RosterPerson> = people_rows
        .iter()
        .map(roster_person)
        .collect::<Result<_, _>>()?;
    let position_rows = sqlx::query(SQL_ROSTER_POSITIONS)
        .bind(company_id)
        .fetch_all(&mut *connection)
        .await?;
    let positions: Vec<RosterPosition> = position_rows
        .iter()
        .map(roster_position)
        .collect::<Result<_, _>>()?;
    Ok((people, positions))
}

/// The scoped workflow-role account set (`pc_workflow_role_users`)
/// for `(scope, role)` at `now` on the caller's connection. Shared
/// by `spendingUsers` and the expense-route stack's plain
/// `roleUsers` reads so the plan statement lives in exactly one place.
pub(crate) async fn workflow_role_users(
    connection: &mut PgConnection,
    scope: &SpendingScope,
    role: Option<&str>,
    now: TimestampMillis,
) -> TxResult<Vec<String>> {
    let now_ms = now.get();
    Ok(sqlx::query_scalar::<_, String>(SQL_WORKFLOW_ROLE_USERS)
        .bind(&scope.company_id)
        .bind(now_ms)
        .bind(now_ms)
        .bind(&scope.company_id)
        .bind(role)
        .bind(role)
        .bind(now_ms)
        .bind(now_ms)
        .bind(&scope.branch_id)
        .bind(&scope.department_id)
        .bind(&scope.branch_id)
        .bind(&scope.branch_id)
        .bind(&scope.department_id)
        .bind(&scope.department_id)
        .fetch_all(&mut *connection)
        .await?)
}

/// Retained `spendingUsers(db, scope, role)` read half on the
/// caller's connection. `role: None` is the retained null-role pool
/// (any scoped active account).
pub async fn spending_users(
    connection: &mut PgConnection,
    scope: &SpendingScope,
    role: Option<&str>,
    now: TimestampMillis,
) -> TxResult<Vec<SpendingUserFact>> {
    let today = today_of(now.get());
    let accounts: HashSet<String> = workflow_role_users(connection, scope, role, now)
        .await?
        .into_iter()
        .collect();
    let (people, positions) = roster_facts(connection, &scope.company_id).await?;
    Ok(filter_spending_users(
        &people, &positions, &accounts, role, &today,
    ))
}

/// `spendingUsers(scope, role)` user ids for an explicit
/// company/branch/department scope (the retained
/// `.map(person => person.user_id!)` projection, roster order
/// preserved, no deduplication — exactly as retained). This is the
/// inherent shape the Finance invoice payment-flow external facts
/// port binds 1:1 (`invoice_spending_users`): composition passes
/// the workflow actor's company plus the document branch/department
/// scope and the role verbatim.
pub async fn spending_user_ids(
    connection: &mut PgConnection,
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    role: &str,
    now: TimestampMillis,
) -> TxResult<Vec<String>> {
    let scope = SpendingScope {
        company_id: company_id.to_owned(),
        branch_id: branch_id.map(str::to_owned),
        department_id: department_id.map(str::to_owned),
    };
    Ok(spending_users(connection, &scope, Some(role), now)
        .await?
        .into_iter()
        .map(|person| person.user_id)
        .collect())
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

    const NOW: i64 = 1_768_478_400_000; // 2026-01-15T12:00:00Z

    fn person(
        person_id: &str,
        user_id: Option<&str>,
        level_number: Option<i64>,
        manager: Option<&str>,
        position_id: Option<&str>,
    ) -> RosterPerson {
        RosterPerson {
            person_id: person_id.into(),
            user_id: user_id.map(str::to_owned),
            legal_name: person_id.into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            position_id: position_id.map(str::to_owned),
            manager_person_id: manager.map(str::to_owned),
            level_id: None,
            level_number,
            engagement_id: format!("eng-{person_id}"),
            engagement_version: 1,
            status: "active".into(),
            person_status: "active".into(),
            start_date: "2020-01-01".into(),
            end_date: None,
        }
    }

    fn position(id: &str, is_ceo: i64) -> RosterPosition {
        RosterPosition {
            id: id.into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            is_ceo,
            active: 1,
        }
    }

    #[test]
    fn today_of_is_the_utc_calendar_date() {
        assert_eq!(today_of(0), "1970-01-01");
        assert_eq!(today_of(NOW), "2026-01-15");
        assert_eq!(today_of(NOW - 12 * 3_600_000 - 1), "2026-01-14");
        assert_eq!(today_of(1_768_435_200_000), "2026-01-15");
        assert_eq!(today_of(-1), "1969-12-31");
    }

    #[test]
    fn reporting_issues_cover_level_position_ceo_and_chain() {
        let today = "2026-01-15";
        let positions = vec![position("pos-ceo", 1), position("pos-staff", 0)];
        let boss = person("p-boss", Some("boss"), Some(1), None, Some("pos-ceo"));
        let fin = person(
            "p-fin",
            Some("fin"),
            Some(3),
            Some("p-boss"),
            Some("pos-staff"),
        );
        let junior = person(
            "p-jun",
            Some("jun"),
            Some(3),
            Some("p-fin"),
            Some("pos-staff"),
        );
        let people = vec![boss.clone(), fin.clone(), junior.clone()];

        // Clean chain: no issues.
        assert!(reporting_issues(&boss, &people, &positions, today).is_empty());
        assert!(reporting_issues(&fin, &people, &positions, today).is_empty());

        // No level, no position, no manager.
        let bare = person("p-bare", Some("bare"), None, None, None);
        let mut with_bare = people.clone();
        with_bare.push(bare.clone());
        assert_eq!(
            reporting_issues(&bare, &with_bare, &positions, today),
            [
                "Assign one of the six staff levels.",
                "Assign an active position.",
                "Assign a reporting manager."
            ]
        );

        // CEO position requires Level 1.
        let wrong_ceo = person("p-ceo2", Some("ceo2"), Some(2), None, Some("pos-ceo"));
        let mut with_ceo = people.clone();
        with_ceo.push(wrong_ceo.clone());
        assert_eq!(
            reporting_issues(&wrong_ceo, &with_ceo, &positions, today),
            ["The CEO must have Level 1."]
        );

        // Manager at the same level is not more senior.
        let peer = person(
            "p-peer",
            Some("peer"),
            Some(3),
            Some("p-fin"),
            Some("pos-staff"),
        );
        let mut with_peer = people.clone();
        with_peer.push(peer.clone());
        assert_eq!(
            reporting_issues(&peer, &with_peer, &positions, today),
            ["The reporting manager must have a more senior level."]
        );

        // Missing manager engagement.
        let orphan = person(
            "p-or",
            Some("or"),
            Some(4),
            Some("p-ghost"),
            Some("pos-staff"),
        );
        let mut with_orphan = people.clone();
        with_orphan.push(orphan.clone());
        assert_eq!(
            reporting_issues(&orphan, &with_orphan, &positions, today),
            ["The reporting manager needs one active engagement in this company."]
        );

        // Circular reporting stops with the cycle issue.
        let a = person("p-a", Some("a"), Some(2), Some("p-b"), Some("pos-staff"));
        let b = person("p-b", Some("b"), Some(1), Some("p-a"), Some("pos-ceo"));
        let cyclic = vec![a.clone(), b];
        assert!(
            reporting_issues(&a, &cyclic, &positions, today)
                .contains(&"Correct the circular reporting relationship.")
        );
    }

    #[test]
    fn spending_filter_applies_role_level_and_roster_rules() {
        let today = "2026-01-15";
        let positions = vec![position("pos-ceo", 1), position("pos-staff", 0)];
        let boss = person("p-boss", Some("boss"), Some(1), None, Some("pos-ceo"));
        let fin = person(
            "p-fin",
            Some("fin"),
            Some(3),
            Some("p-boss"),
            Some("pos-staff"),
        );
        let senior = person(
            "p-sen",
            Some("sen"),
            Some(5),
            Some("p-boss"),
            Some("pos-staff"),
        );
        let treasurer = person(
            "p-tre",
            Some("tre"),
            Some(6),
            Some("p-boss"),
            Some("pos-staff"),
        );
        let bare = person("p-bare", Some("bare"), Some(3), None, Some("pos-staff"));
        let people = vec![boss, fin, senior, treasurer, bare];
        let accounts: HashSet<String> = ["fin", "sen", "tre", "bare"]
            .iter()
            .map(|s| s.to_string())
            .collect();

        // finance_approver: Level 5 is excluded, the managerless
        // person is excluded by reporting issues.
        let approvers = filter_spending_users(
            &people,
            &positions,
            &accounts,
            Some("finance_approver"),
            today,
        );
        assert_eq!(
            approvers
                .iter()
                .map(|f| f.user_id.as_str())
                .collect::<Vec<_>>(),
            ["fin"]
        );
        assert_eq!(approvers[0].level_number, Some(3));

        // treasury: no level cap, but the issue rule still applies.
        // (The same account set is passed here; in production the
        // scoped role read supplies the treasury accounts.)
        let payers = filter_spending_users(&people, &positions, &accounts, Some("treasury"), today);
        assert_eq!(
            payers
                .iter()
                .map(|f| f.user_id.as_str())
                .collect::<Vec<_>>(),
            ["fin", "sen", "tre"]
        );

        // Null role: same roster rules without the level cap.
        let everyone = filter_spending_users(&people, &positions, &accounts, None, today);
        assert_eq!(
            everyone
                .iter()
                .map(|f| f.user_id.as_str())
                .collect::<Vec<_>>(),
            ["fin", "sen", "tre"]
        );

        // Empty account set reads empty.
        assert!(
            filter_spending_users(
                &people,
                &positions,
                &HashSet::new(),
                Some("treasury"),
                today
            )
            .is_empty()
        );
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
            "INSERT INTO staff_levels(id,company_id,code,name,rank,active,version,created_at,updated_at,level_number) VALUES \
             ('level-1','company','L1','CEO',1,1,1,0,0,1),\
             ('level-3','company','L3','Manager',3,1,1,0,0,3),\
             ('level-5','company','L5','Senior Staff',5,1,1,0,0,5),\
             ('level-6','company','L6','Staff',6,1,1,0,0,6);\
             INSERT INTO organization_positions(id,company_id,branch_id,department_id,title,level_id,reports_to_position_id,is_ceo,active,version,created_by,created_at,updated_at,requirements,roster_required) VALUES \
             ('pos-ceo','company',NULL,NULL,'Chief Executive','level-1',NULL,1,1,1,'system',0,0,'',0),\
             ('pos-staff','company',NULL,NULL,'Specialist','level-3',NULL,0,1,1,'system',0,0,'',0);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-boss','boss-user','company','Boss User','TH','active',1,'system',0,0),\
             ('p-fin','fin-user','company','Finance User','TH','active',1,'system',0,0),\
             ('p-sen','senior-user','company','Senior User','TH','active',1,'system',0,0),\
             ('p-tre','treasury-user','company','Treasury User','TH','active',1,'system',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,job_title,currency,version,created_by,created_at,updated_at,level_id,position_id) VALUES \
             ('e-boss','p-boss','company',NULL,NULL,'employee','salaried','active','2020-01-01',NULL,NULL,'Executive','THB',1,'system',0,0,'level-1','pos-ceo'),\
             ('e-fin','p-fin','company',NULL,NULL,'employee','salaried','active','2020-01-01',NULL,'p-boss','Finance','THB',1,'system',0,0,'level-3','pos-staff'),\
             ('e-sen','p-sen','company',NULL,NULL,'employee','salaried','active','2020-01-01',NULL,'p-boss','Finance','THB',1,'system',0,0,'level-5','pos-staff'),\
             ('e-tre','p-tre','company',NULL,NULL,'employee','salaried','active','2020-01-01',NULL,'p-boss','Treasury','THB',1,'system',0,0,'level-6','pos-staff');\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-fin','fin-user','finance_approver','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-sen','senior-user','finance_approver','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-sen-tre','senior-user','treasury','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-tre','treasury-user','treasury','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-boss','boss-user','holding_owner','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES \
             ('company','company','main-company','Company',NULL,'company',NULL,'active'),\
             ('branch-1','branch','main','Main branch',NULL,'company','branch-1','active');\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-branch-tre','branch-treasury-user','company','Aaa Branch Treasury','TH','active',1,'system',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,job_title,currency,version,created_by,created_at,updated_at,level_id,position_id) VALUES \
             ('e-branch-tre','p-branch-tre','company','branch-1',NULL,'employee','salaried','active','2020-01-01',NULL,'p-boss','Treasury','THB',1,'system',0,0,'level-6','pos-staff');\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-branch-tre','branch-treasury-user','treasury','[]','company','branch-1',0,9000000000000,NULL,1,'branch','branch-1',NULL,'manual',NULL);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn spending_users_role_level_and_scope_rules() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let scope = SpendingScope {
                company_id: "company".into(),
                branch_id: None,
                department_id: None,
            };
            let now = TimestampMillis::new(NOW);

            // finance_approver: the Level 3 approver only (Level 5 is
            // over the retained 1..=4 cap).
            let approvers = spending_users(&mut transaction, &scope, Some("finance_approver"), now)
                .await
                .unwrap();
            assert_eq!(
                approvers
                    .iter()
                    .map(|f| f.user_id.as_str())
                    .collect::<Vec<_>>(),
                ["fin-user"]
            );
            assert_eq!(approvers[0].level_number, Some(3));

            // treasury: Level 6 admitted (no cap for this role).
            let payers = spending_users(&mut transaction, &scope, Some("treasury"), now)
                .await
                .unwrap();
            assert_eq!(
                payers
                    .iter()
                    .map(|f| f.user_id.as_str())
                    .collect::<Vec<_>>(),
                ["senior-user", "treasury-user"]
            );

            // Unknown role and foreign company read empty.
            assert!(
                spending_users(&mut transaction, &scope, Some("no_such_role"), now)
                    .await
                    .unwrap()
                    .is_empty()
            );
            let foreign = SpendingScope {
                company_id: "other-co".into(),
                branch_id: None,
                department_id: None,
            };
            assert!(
                spending_users(&mut transaction, &foreign, Some("treasury"), now)
                    .await
                    .unwrap()
                    .is_empty()
            );
            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn spending_user_ids_branch_scoped_treasury_pool() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let now = TimestampMillis::new(NOW);

            // Unscoped: the branch-scoped treasury assignment does
            // not admit, so the pool is unchanged.
            assert_eq!(
                spending_user_ids(&mut transaction, "company", None, None, "treasury", now)
                    .await
                    .unwrap(),
                ["senior-user", "treasury-user"]
            );

            // Branch-scoped: holding treasury assignments still
            // admit, the branch treasury assignment joins, and the
            // ids arrive in roster (legal_name) order.
            assert_eq!(
                spending_user_ids(
                    &mut transaction,
                    "company",
                    Some("branch-1"),
                    None,
                    "treasury",
                    now,
                )
                .await
                .unwrap(),
                ["branch-treasury-user", "senior-user", "treasury-user"]
            );

            // finance_approver at the branch scope: the Level 3
            // holding approver only (no branch finance assignment).
            assert_eq!(
                spending_user_ids(
                    &mut transaction,
                    "company",
                    Some("branch-1"),
                    None,
                    "finance_approver",
                    now,
                )
                .await
                .unwrap(),
                ["fin-user"]
            );

            // Unknown branch and empty scope read empty.
            assert!(
                spending_user_ids(
                    &mut transaction,
                    "company",
                    Some("branch-missing"),
                    None,
                    "treasury",
                    now,
                )
                .await
                .unwrap()
                .is_empty()
            );
            assert!(
                spending_user_ids(&mut transaction, "other-co", None, None, "treasury", now,)
                    .await
                    .unwrap()
                    .is_empty()
            );
            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
