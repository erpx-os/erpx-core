//! Owner-local leave flow facts for Workflow flow resolution
//! (`leave`): the inherent PG facts port composition binds behind
//! a workflow leave facts trait (see the composition contract in
//! the module footer).
//!
//! Census — there is **no** `LeaveFlowFactsPort` trait today:
//! `PgLeaveFlowResolver<W: WorkforceFlowPurchaseGuard>` carries only
//! the purchase guard, and the workflow adapter reads the fresh
//! route internally (`people_request_route(connection, company,
//! owner, now)`, only when no approval steps are saved) into
//! `DefinitionInputs::leave_route_steps: Vec<LeaveRouteStep>`,
//! where the workflow fact is field-for-field
//! `{ authority: String, user_id: String }`. That internal read is
//! the exact Rust port of the Operations `requestRoute` leave
//! branch (manager from the reporting chain, or the company owner
//! for confirmed top-level staff, then an independent `hr_admin`;
//! route failures are retained 409s and propagate unchanged).
//!
//! People Payroll has no workflow dependency (see `Cargo.toml`), so
//! this crate cannot name `LeaveRouteStep` or
//! `FlowResolutionActor`. Following the expense/commerce precedent
//! (`PgExpenseFlowFacts`, `PgCommerceOrderFlowFacts::order_facts`
//! inherent, composition maps 1:1), this module carries:
//!
//! * `LeaveFlowFactsActor` — the *same* local actor mirror as the
//!   expense facts port (`ExpenseFlowFactsActor`, field-for-field
//!   `FlowResolutionActor`); composition projects its authorized
//!   context onto it 1:1 for both ports.
//! * [`LeaveFlowRouteStepFact`] — field-for-field mirror of the
//!   workflow `LeaveRouteStep`. Composition copies it 1:1.
//!
//! Reads executed verbatim (no SQL retyped beyond the cited owner
//! plans, the `expense_approval`/`expense_ports` precedent):
//!
//! * active requester: Identity Access `pc_staff_active_person`
//!   (`SQL_STAFF_ACTIVE_PERSON` from the workflow flow-resolution
//!   extraction; `iam_same_person` matching, binds company, now,
//!   now, owner). Zero rows / multiple rows are the retained
//!   `STAFF_LINK_REQUIRED` 409s.
//! * roster: Operations `operations_rd_staff_people`
//!   (`SQL_STAFF_PEOPLE`; binds company, now, now, then null
//!   department/level filters exactly as the workflow port) —
//!   the reporting chain itself runs through the landed
//!   [`reporting_chain`] over people `StaffPersonFact` rows.
//! * named-manager authority: Identity Access
//!   `pc_staff_request_route` (`SQL_STAFF_REQUEST_ROUTE`; binds
//!   manager user, company, now×3, staff branch/department).
//! * eligible `holding_owner` / `hr_admin`: Identity Access
//!   `pc_eligible_role_users` (`SQL_ELIGIBLE_ROLE_USERS`, shared
//!   `pub(crate)` verbatim from `expense_approval`; binds company,
//!   role, now, now, role, branch, department).
//!
//! Fresh-route semantics (`leave_route_steps`, draft / no saved
//! steps — the caller's gate, exactly as the workflow adapter):
//! chain[0] as `named` (authority probe required), else — only for
//! `self_service_top_level` staff — the first eligible
//! `holding_owner` with exactly one roster row as `holding_owner`;
//! then the first eligible `hr_admin` (exactly one roster row)
//! independent of requester and first approver. All refusals are
//! the retained 409 codes/messages, propagated as business errors.
//!
//! Saved-step pool (`leave_pool_candidates`, pending): the
//! retained `definitions("leave")` branch consumes saved steps
//! directly — `ids = [approver_user_id]`, `preferred = approver`,
//! regardless of state or any saved pool; there is **no** pool
//! revalidation for leave (expense-only in the retained view, see
//! `leave_approval`). This fn therefore returns the singleton
//! saved approver for the ordinal of the latest `leave` instance
//! under the actor's company, and `[]` for an absent instance /
//! ordinal — the absent-leave parity arm. It is *not* the expense
//! revalidation and must not be wired as one.
//!
//! Documented divergence (lead decision, not silently resolved):
//! the retained TS `flow-routing.ts` binds `peopleRequestRoute`
//! from Organization (`peopleRoute`: `departmentRoute` steps +
//! appointed/legacy HR tail, blocked-reason shape — cf. the landed
//! `people_request_route_blocked` in `leave_approval`), while the
//! Rust workflow adapter ported the Operations `requestRoute`
//! leave branch above. This inherent port mirrors the **Rust
//! workflow consumer** (`LeaveRouteStep` shape + internal-read
//! algorithm) so composition can swap it 1:1; swapping in the
//! Organization semantics instead would change step authorities
//! (`department`/policy steps vs `named`) and failure modes.
//!
//! Composition contract (lead): add a workflow
//! `LeaveFlowFactsPort { leave_route_steps(...) -> Vec<LeaveRouteStep> }`
//! shaped like `ExpenseFlowFactsPort`, parameterize
//! `PgLeaveFlowResolver<G, F>` like the expense resolver, replace
//! its internal `people_request_route` call with the port, and map
//! [`LeaveFlowRouteStepFact`] 1:1. Until that workflow change
//! lands, this port is owner-local ready but cannot be swapped
//! into `PgLeaveFlowResolver` as-is. The actor projection and the
//! workforce guard (`require_leave_flow_read`) are unchanged.
use crate::adapters::expense_approval::SQL_ELIGIBLE_ROLE_USERS;
use crate::adapters::expense_flow_facts::ExpenseFlowFactsActor;
use crate::adapters::expense_route::reporting_chain;
use crate::adapters::staff_facts::StaffPersonFact;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use sqlx::{PgConnection, Row};
use std::collections::HashSet;

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// The actor facts both people-payroll flow-facts ports bind:
/// field-for-field mirror of the workflow `FlowResolutionActor`
/// (defined once with the expense port; see its docs). Composition
/// projects its authorized context onto these fields 1:1.
pub type LeaveFlowFactsActor = ExpenseFlowFactsActor;

/// One fresh-route step: field-for-field mirror of the workflow
/// `LeaveRouteStep` (`authority`, `user_id`).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LeaveFlowRouteStepFact {
    pub authority: String,
    pub user_id: String,
}

fn route_conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

/// Identity Access `pc_staff_active_person` (workflow
/// `flow_resolution_sql::SQL_STAFF_ACTIVE_PERSON`, byte-exact).
/// Binds: company, now, now, owner user.
const SQL_STAFF_ACTIVE_PERSON: &str = r#"SELECT p.id person_id,p.user_id,p.legal_name,e.id engagement_id,e.version engagement_version,
  e.company_id,e.branch_id,e.department_id,e.worker_type,e.start_date,e.end_date,e.manager_person_id,e.level_id,l.name level_name,l.rank level_rank,l.level_number,e.position_id,pos.is_ceo,pos.roster_required,e.self_service_top_level
  FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id
  LEFT JOIN (SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id
  LEFT JOIN (SELECT "id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required" FROM organization_positions) pos ON pos.id=e.position_id AND pos.company_id=e.company_id AND pos.active=1
  WHERE p.company_id=$1 AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL
  AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))
  AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a WHERE a.user_id=p.user_id AND a.company_id=p.company_id
    AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_from<=$2 AND a.valid_until>$3) AND iam_same_person(p.user_id,$4,p.company_id)"#;

/// Operations `operations_rd_staff_people` (workflow
/// `SQL_STAFF_PEOPLE`, byte-exact). Binds: company, now, now,
/// department, department, level, level, level (all null here).
const SQL_STAFF_PEOPLE: &str = r#"SELECT p.id person_id,p.user_id,p.legal_name,e.id engagement_id,e.version engagement_version,
  e.company_id,e.branch_id,e.department_id,e.worker_type,e.start_date,e.end_date,e.manager_person_id,e.level_id,l.name level_name,l.rank level_rank,l.level_number,e.position_id,pos.is_ceo,pos.roster_required,e.self_service_top_level
  FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id
  LEFT JOIN (SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id
  LEFT JOIN (SELECT "id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required" FROM organization_positions) pos ON pos.id=e.position_id AND pos.company_id=e.company_id AND pos.active=1
  WHERE p.company_id=$1 AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL
  AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))
  AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a WHERE a.user_id=p.user_id AND a.company_id=p.company_id
    AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_from<=$2 AND a.valid_until>$3) AND ($4::text IS NULL OR e.department_id=$5) AND ($6::text IS NULL OR ($7='unset' AND e.level_id IS NULL) OR e.level_id=$8) ORDER BY p.legal_name,e.start_date DESC,e.id"#;

/// Identity Access `pc_staff_request_route` (workflow
/// `SQL_STAFF_REQUEST_ROUTE`, byte-exact). Binds: manager user,
/// company, now, now, now, branch, department.
const SQL_STAFF_REQUEST_ROUTE: &str = r#"SELECT 1 FROM assignments WHERE user_id=$1 AND company_id=$2 AND iam_role_allows(role,company_id,'workflow.people_manager') AND revoked_at IS NULL AND valid_from<=$3 AND valid_until>$4 AND iam_assignment_active(id,$5) AND (scope_kind='holding' OR scope_kind='branch' AND scope_node_id=$6 OR scope_kind='department' AND scope_node_id=$7)"#;

/// Latest `leave` approval instance (workflow
/// `readDefinitionsInstance` provenance, subset column).
/// Binds: company, record_id.
const SQL_LATEST_LEAVE_INSTANCE: &str = "SELECT id FROM approval_instances WHERE company_id=$1 AND record_type='leave' AND record_id=$2 ORDER BY insertion_order DESC LIMIT 1";

/// Saved steps of one instance, ordinal order (workflow
/// `readDefinitionsApprovalSteps` provenance, subset columns).
/// Binds: instance_id.
const SQL_LEAVE_INSTANCE_STEPS: &str =
    "SELECT ordinal,approver_user_id FROM approval_steps WHERE instance_id=$1 ORDER BY ordinal";

fn row_text(row: &sqlx::postgres::PgRow, name: &str) -> String {
    row.try_get::<String, _>(name).unwrap_or_default()
}

fn row_optional(row: &sqlx::postgres::PgRow, name: &str) -> Option<String> {
    let value = row_text(row, name);
    if value.is_empty() { None } else { Some(value) }
}

/// One roster row as the route algorithm consumes it: the people
/// `StaffPersonFact` projection (for the landed reporting chain)
/// plus the `self_service_top_level` flag the people fact does
/// not carry (workflow `staff_fact` derivation).
#[derive(Clone, Debug)]
struct RoutePerson {
    fact: StaffPersonFact,
    self_service_top_level: bool,
}

fn route_person(row: &sqlx::postgres::PgRow) -> RoutePerson {
    let top_level = row
        .try_get::<Option<bool>, _>("self_service_top_level")
        .ok()
        .flatten()
        .unwrap_or_else(|| {
            matches!(
                row_text(row, "self_service_top_level").as_str(),
                "true" | "1"
            )
        });
    RoutePerson {
        fact: StaffPersonFact {
            user_id: row_text(row, "user_id"),
            person_id: row_text(row, "person_id"),
            legal_name: row_text(row, "legal_name"),
            branch_id: row_optional(row, "branch_id"),
            department_id: row_optional(row, "department_id"),
            position_id: row_optional(row, "position_id"),
            level_id: row_optional(row, "level_id"),
            level_number: row.try_get::<Option<i64>, _>("level_number").ok().flatten(),
            manager_person_id: row_optional(row, "manager_person_id"),
            engagement_id: row_text(row, "engagement_id"),
            engagement_version: row
                .try_get::<Option<i64>, _>("engagement_version")
                .ok()
                .flatten()
                .unwrap_or_default(),
        },
        self_service_top_level: top_level,
    }
}

/// Eligible scoped workflow-role users (`pc_eligible_role_users`
/// via the shared verbatim statement; binds company, role, now,
/// now, role, branch, department).
async fn eligible_role_users(
    connection: &mut PgConnection,
    company: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    role: &str,
    now: i64,
) -> TxResult<Vec<String>> {
    Ok(sqlx::query_scalar::<_, String>(SQL_ELIGIBLE_ROLE_USERS)
        .bind(company)
        .bind(role)
        .bind(now)
        .bind(now)
        .bind(role)
        .bind(branch_id)
        .bind(department_id)
        .fetch_all(&mut *connection)
        .await?)
}

/// Saved-step singleton pool: the retained leave definitions use
/// `[saved.approver_user_id]` for the step at `ordinal` (no pool
/// revalidation). Pure selection over `(ordinal, approver)` rows.
fn pool_candidate(steps: &[(i64, String)], ordinal: i64) -> Vec<String> {
    steps
        .iter()
        .find(|(step_ordinal, _)| *step_ordinal == ordinal)
        .map(|(_, approver)| vec![approver.clone()])
        .unwrap_or_default()
}

/// Workflow leave facts binding (adapter shape): the inherent
/// reads above, projected by composition onto the workflow
/// `LeaveRouteStep` (1:1 field copy) in the trait impl it writes.
/// Stateless; every read runs on the caller's connection.
pub struct PgLeaveFlowFacts;

impl PgLeaveFlowFacts {
    /// Fresh people route for one owner with no saved steps (the
    /// workflow adapter's `approvalSteps.is_empty()` arm): named
    /// manager or top-level holding owner, then independent HR —
    /// exact port documented in the module docs. Route failures
    /// propagate as the retained 409 business errors.
    pub async fn leave_route_steps(
        &self,
        connection: &mut PgConnection,
        _actor: &LeaveFlowFactsActor,
        company: &str,
        owner_user_id: &str,
        now: TimestampMillis,
    ) -> TxResult<Vec<LeaveFlowRouteStepFact>> {
        let now_ms = now.get();
        let staff_rows = sqlx::query(SQL_STAFF_ACTIVE_PERSON)
            .bind(company)
            .bind(now_ms)
            .bind(now_ms)
            .bind(owner_user_id)
            .fetch_all(&mut *connection)
            .await?;
        if staff_rows.len() > 1 {
            return Err(route_conflict(
                "STAFF_LINK_REQUIRED",
                "Multiple active engagements need correction before this action.",
            )
            .into());
        }
        let Some(staff_row) = staff_rows.first() else {
            return Err(route_conflict(
                "STAFF_LINK_REQUIRED",
                "An active employee or contractor engagement and account are required in this company.",
            )
            .into());
        };
        let staff = route_person(staff_row);
        let people_rows = sqlx::query(SQL_STAFF_PEOPLE)
            .bind(company)
            .bind(now_ms)
            .bind(now_ms)
            .bind(Option::<String>::None)
            .bind(Option::<String>::None)
            .bind(Option::<String>::None)
            .bind(Option::<String>::None)
            .bind(Option::<String>::None)
            .fetch_all(&mut *connection)
            .await?;
        let people: Vec<RoutePerson> = people_rows.iter().map(route_person).collect();
        let facts: Vec<StaffPersonFact> = people.iter().map(|person| person.fact.clone()).collect();
        let chain =
            reporting_chain(&facts, &staff.fact.person_id).map_err(PgTransactionError::from)?;
        let mut forbidden: HashSet<String> =
            HashSet::from([owner_user_id.to_owned(), staff.fact.user_id.clone()]);
        let (manager, authority) = match chain.first() {
            Some(manager) => (manager.clone(), "named"),
            None => {
                if !staff.self_service_top_level {
                    return Err(route_conflict(
                        "MANAGER_REQUIRED",
                        "Ask HR to set your reporting manager, or explicitly confirm a top-level engagement in People settings.",
                    )
                    .into());
                }
                let owners = eligible_role_users(
                    connection,
                    company,
                    staff.fact.branch_id.as_deref(),
                    staff.fact.department_id.as_deref(),
                    "holding_owner",
                    now_ms,
                )
                .await?;
                let owner = owners.iter().find(|id| {
                    !forbidden.contains(*id)
                        && people
                            .iter()
                            .filter(|person| &person.fact.user_id == *id)
                            .count()
                            == 1
                });
                let Some(owner) = owner else {
                    return Err(route_conflict(
                        "OWNER_REQUIRED",
                        "Configure an independent company owner for this top-level staff member.",
                    )
                    .into());
                };
                let manager = people
                    .iter()
                    .find(|person| &person.fact.user_id == owner)
                    .expect("eligible owner came from the people roster")
                    .fact
                    .clone();
                (manager, "holding_owner")
            }
        };
        if forbidden.contains(&manager.user_id) {
            return Err(route_conflict(
                "SELF_APPROVAL",
                "An independent reporting manager is required.",
            )
            .into());
        }
        if authority == "named" {
            let allowed: Option<i32> = sqlx::query_scalar(SQL_STAFF_REQUEST_ROUTE)
                .bind(&manager.user_id)
                .bind(company)
                .bind(now_ms)
                .bind(now_ms)
                .bind(now_ms)
                .bind(staff.fact.branch_id.as_deref())
                .bind(staff.fact.department_id.as_deref())
                .fetch_optional(&mut *connection)
                .await?;
            if allowed.is_none() {
                return Err(route_conflict(
                    "MANAGER_AUTHORITY_REQUIRED",
                    "Ask HR to give the reporting manager approval authority for your Company scope.",
                )
                .into());
            }
        }
        forbidden.insert(manager.user_id.clone());
        let hr_users = eligible_role_users(
            connection,
            company,
            staff.fact.branch_id.as_deref(),
            staff.fact.department_id.as_deref(),
            "hr_admin",
            now_ms,
        )
        .await?;
        let hr_user = hr_users.iter().find(|id| {
            !forbidden.contains(*id)
                && people
                    .iter()
                    .filter(|person| &person.fact.user_id == *id)
                    .count()
                    == 1
        });
        let Some(hr_user) = hr_user else {
            return Err(route_conflict(
                "HR_APPROVER_REQUIRED",
                "Configure an eligible HR reviewer independent of the requester and reporting manager.",
            )
            .into());
        };
        Ok(vec![
            LeaveFlowRouteStepFact {
                authority: authority.to_owned(),
                user_id: manager.user_id,
            },
            LeaveFlowRouteStepFact {
                authority: "hr_admin".to_owned(),
                user_id: hr_user.clone(),
            },
        ])
    }

    /// Saved-step pool for one ordinal of one leave record
    /// (pending): the singleton saved approver of the latest
    /// `leave` instance under the actor's company — no pool
    /// revalidation exists for leave (see module docs). Absent
    /// instance or ordinal reads as the empty list.
    pub async fn leave_pool_candidates(
        &self,
        connection: &mut PgConnection,
        actor: &LeaveFlowFactsActor,
        record_id: &str,
        ordinal: i64,
        _now: TimestampMillis,
    ) -> TxResult<Vec<String>> {
        let instance_id: Option<String> = sqlx::query_scalar(SQL_LATEST_LEAVE_INSTANCE)
            .bind(&actor.company_id)
            .bind(record_id)
            .fetch_optional(&mut *connection)
            .await?;
        let Some(instance_id) = instance_id else {
            return Ok(Vec::new());
        };
        let rows = sqlx::query(SQL_LEAVE_INSTANCE_STEPS)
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
        Ok(pool_candidate(&steps, ordinal))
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
    use sqlx::Connection;

    const NOW: i64 = 1_768_478_400_000; // 2026-01-15T12:00:00Z

    fn now() -> TimestampMillis {
        TimestampMillis::new(NOW)
    }

    fn actor(company: &str) -> LeaveFlowFactsActor {
        LeaveFlowFactsActor {
            user_id: "owner-user".into(),
            company_id: company.into(),
            assignment_id: "a-owner".into(),
            role: "owner".into(),
            branch_id: None,
            department_id: None,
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
    fn saved_pool_is_the_singleton_approver_at_the_ordinal() {
        let steps = vec![(0, "mgr-user".to_owned()), (1, "hr-user".to_owned())];
        assert_eq!(pool_candidate(&steps, 0), vec!["mgr-user".to_owned()]);
        assert_eq!(pool_candidate(&steps, 1), vec!["hr-user".to_owned()]);
        assert!(pool_candidate(&steps, 99).is_empty());
        assert!(pool_candidate(&[], 0).is_empty());
    }

    #[test]
    fn route_conflicts_keep_the_retained_codes() {
        let error = route_conflict("MANAGER_REQUIRED", "Ask HR.");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "MANAGER_REQUIRED");
        assert_eq!(error.message, "Ask HR.");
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
            "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','owner-role','Owner',true,1,'active'),\
             ('*','mgr-role','Manager',true,1,'active'),\
             ('*','hr-role','HR',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','owner-role',1,'[\"workflow.holding_owner\",\"organization.manage\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0),\
             ('*','mgr-role',1,'[\"workflow.people_manager\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0),\
             ('*','hr-role',1,'[\"workflow.hr_admin\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0);\
             INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('branch-1','branch','main','Main branch','company','branch-1');\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-owner','owner-user','company','Owner User','TH','active',1,'system',0,0),\
             ('p-mgr','mgr-user','company','Manager User','TH','active',1,'system',0,0),\
             ('p-hr','hr-user','company','HR User','TH','active',1,'system',0,0),\
             ('p-top','top-user','company','Top User','TH','active',1,'system',0,0),\
             ('p-boss','boss-user','company','Boss User','TH','active',1,'system',0,0),\
             ('p-fin','fin-user','company','Finance User','TH','active',1,'system',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,self_service_top_level,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-owner','p-owner','company',NULL,NULL,'employee','salaried','active','2000-01-01','2999-12-31','p-mgr',false,'Staff','THB',1,'system',0,0),\
             ('e-mgr','p-mgr','company',NULL,NULL,'employee','salaried','active','2000-01-01','2999-12-31',NULL,false,'Staff','THB',1,'system',0,0),\
             ('e-hr','p-hr','company',NULL,NULL,'employee','salaried','active','2000-01-01','2999-12-31','p-mgr',false,'Staff','THB',1,'system',0,0),\
             ('e-top','p-top','company',NULL,NULL,'employee','salaried','active','2000-01-01','2999-12-31',NULL,true,'Staff','THB',1,'system',0,0),\
             ('e-boss','p-boss','company',NULL,NULL,'employee','salaried','active','2000-01-01','2999-12-31',NULL,true,'Staff','THB',1,'system',0,0),\
             ('e-fin','p-fin','company',NULL,NULL,'employee','salaried','active','2000-01-01','2999-12-31',NULL,false,'Staff','THB',1,'system',0,0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-owner','owner-user','owner-role','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-mgr','mgr-user','mgr-role','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-hr','hr-user','hr-role','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-top','top-user','owner-role','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-boss','boss-user','owner-role','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-fin','fin-user','owner-role','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             INSERT INTO employees(id,company_id,branch_id,display_name,created_at) VALUES \
             ('emp-1','company','branch-1','Employee One',1);\
             INSERT INTO leave_requests(id,number,employee_id,person_id,engagement_id,company_id,branch_id,start_date,days,state,created_by,created_at,updated_at) VALUES \
             ('leave-draft','L1','emp-1','p-owner','e-owner','company','branch-1','2026-02-01',2,'draft','owner-user',1,1),\
             ('leave-pending','L2','emp-1','p-fin','e-fin','company','branch-1','2026-02-01',2,'pending_approval','fin-user',1,1);\
             INSERT INTO approval_instances(id,company_id,record_type,record_id,phase,cycle,requester_user_id,state,current_step,created_at,updated_at) VALUES \
             ('inst-leave-1','company','leave','leave-pending','request',1,'fin-user','pending',1,1,1);\
             INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state,stage) VALUES \
             ('step-l1','inst-leave-1',0,'mgr-user','named','approved','department_approval'),\
             ('step-l2','inst-leave-1',1,'hr-user','hr_admin','pending','hr_approval')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn leave_flow_facts_draft_route_pending_pool_and_absent_parity() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let facts = PgLeaveFlowFacts;
            let foreign_actor = actor("other-co");
            let actor = actor("company");

            // Draft (no saved steps): fresh route is the named
            // manager, then the independent HR approver.
            let draft = facts
                .leave_route_steps(&mut transaction, &actor, "company", "owner-user", now())
                .await
                .unwrap();
            assert_eq!(
                draft,
                vec![
                    LeaveFlowRouteStepFact {
                        authority: "named".into(),
                        user_id: "mgr-user".into(),
                    },
                    LeaveFlowRouteStepFact {
                        authority: "hr_admin".into(),
                        user_id: "hr-user".into(),
                    },
                ]
            );

            // Confirmed top-level staff: the company owner stands in
            // for the missing manager (authority `holding_owner`).
            let top = facts
                .leave_route_steps(&mut transaction, &actor, "company", "top-user", now())
                .await
                .unwrap();
            assert_eq!(
                top,
                vec![
                    LeaveFlowRouteStepFact {
                        authority: "holding_owner".into(),
                        user_id: "boss-user".into(),
                    },
                    LeaveFlowRouteStepFact {
                        authority: "hr_admin".into(),
                        user_id: "hr-user".into(),
                    },
                ]
            );

            // Pending (saved instance): each ordinal's pool is the
            // singleton saved approver — no revalidation for leave.
            assert_eq!(
                facts
                    .leave_pool_candidates(&mut transaction, &actor, "leave-pending", 0, now())
                    .await
                    .unwrap(),
                vec!["mgr-user".to_owned()]
            );
            assert_eq!(
                facts
                    .leave_pool_candidates(&mut transaction, &actor, "leave-pending", 1, now())
                    .await
                    .unwrap(),
                vec!["hr-user".to_owned()]
            );
            assert!(facts
                .leave_pool_candidates(&mut transaction, &actor, "leave-pending", 99, now())
                .await
                .unwrap()
                .is_empty());

            // Absent leave parity: no instance reads as the empty
            // pool (the workflow resolver turns the absent
            // *document* into FLOW_NOT_FOUND before this port, and
            // never calls the fresh route when steps are saved).
            assert!(facts
                .leave_pool_candidates(&mut transaction, &actor, "leave-absent", 0, now())
                .await
                .unwrap()
                .is_empty());
            assert!(facts
                .leave_pool_candidates(
                    &mut transaction,
                    &foreign_actor,
                    "leave-pending",
                    0,
                    now(),
                )
                .await
                .unwrap()
                .is_empty());

            // Absent route owner: retained STAFF_LINK_REQUIRED 409.
            let error = facts
                .leave_route_steps(&mut transaction, &actor, "company", "ghost-user", now())
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Conflict);
                    assert_eq!(error.code, "STAFF_LINK_REQUIRED");
                    assert_eq!(
                        error.message,
                        "An active employee or contractor engagement and account are required in this company."
                    );
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // Manager-less, non-top-level owner: MANAGER_REQUIRED.
            let error = facts
                .leave_route_steps(&mut transaction, &actor, "company", "fin-user", now())
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Conflict);
                    assert_eq!(error.code, "MANAGER_REQUIRED");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
