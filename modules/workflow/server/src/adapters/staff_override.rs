//! PostgreSQL adapter for the staff-step superior-override read.
//!
//! Assembles the retained `canOverrideStaffStep` predicate
//! (`application/approvals.ts`) on the caller's connection:
//! 1. active roster + exactly-one active rows for the assigned
//!    approver and the reviewer — errors on either active read
//!    swallow to "no person", exactly the retained `.catch(() => null)`;
//! 2. level gate and requester/preparer independence (pure domain
//!    derivatives in `domain::staff_override`);
//! 3. reporting-chain membership via the existing workflow domain
//!    `reporting_chain` (its `REPORTING_CYCLE` /
//!    `MANAGER_UNAVAILABLE` conflicts propagate unchanged, exactly
//!    the retained throws);
//! 4. appointed CEO/HR authority and the scoped people-manager role
//!    read, either of which admits (`appointed || role`).
//!
//! Plan reuse (no SQL retyped): roster/active reads execute the
//! already-extracted `SQL_STAFF_PEOPLE` / `SQL_STAFF_ACTIVE_PERSON`
//! owner-plan constants (`flow_resolution_sql`, provenance pinned
//! there). The two remaining statements are byte-exact extractions
//! of their owners' registered forms, with provenance on each
//! constant: Organization `org_read_appointed_authority`
//! (`organization_owner_write.rs`) and Identity lane-12
//! `APPROVAL_OVERRIDE_SQL` (`native_lane_12/postgres.rs`, already in
//! `$n` executable form). Workflow depends on no owner crate, so
//! these mirror the `flow_resolution_sql` convention instead of
//! importing the registries.
use crate::adapters::flow_resolution_sql::{SQL_STAFF_ACTIVE_PERSON, SQL_STAFF_PEOPLE};
use crate::domain::flow_resolution::{StaffPersonFact, reporting_chain};
use crate::domain::staff_override::{
    StaffOverridePersonFact, StaffStepOverrideActor, StaffStepOverrideContext,
    independent_of_request, superior_by_level,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// `org_read_appointed_authority` (Organization
/// `organization_owner_write.rs`), `?` renumbered to `$n` in bind
/// order. Binds: company, reviewer person, now.
const SQL_APPOINTED_AUTHORITY: &str = "SELECT 1 FROM authority_seats WHERE company_id=$1 AND person_id=$2 AND kind IN ('ceo','hr') AND effective_at<=$3 LIMIT 1";

/// Identity lane-12 `APPROVAL_OVERRIDE_SQL`
/// (`native_lane_12/postgres.rs`, executable `$n` form verbatim).
/// Binds: assignment, company, user, branch, department.
const SQL_OVERRIDE_ROLE: &str = "SELECT 1 FROM assignments WHERE id=$1 AND company_id=$2 AND user_id=$3 AND iam_role_allows(role,company_id,'workflow.people_manager') AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (scope_kind='holding' OR scope_kind='branch' AND scope_node_id=$4 OR scope_kind='department' AND scope_node_id=$5)";

fn text_of(row: &sqlx::postgres::PgRow, name: &str) -> String {
    row.try_get::<String, _>(name).unwrap_or_default()
}

fn level_of(row: &sqlx::postgres::PgRow) -> Option<i64> {
    if let Ok(Some(level)) = row.try_get::<Option<i64>, _>("level_number") {
        return Some(level);
    }
    if let Ok(Some(level)) = row.try_get::<Option<i32>, _>("level_number") {
        return Some(i64::from(level));
    }
    if let Ok(Some(level)) = row.try_get::<Option<String>, _>("level_number") {
        return level.parse().ok();
    }
    None
}

fn person_fact(row: &sqlx::postgres::PgRow) -> StaffOverridePersonFact {
    let manager = text_of(row, "manager_person_id");
    StaffOverridePersonFact {
        person_id: text_of(row, "person_id"),
        user_id: text_of(row, "user_id"),
        manager_person_id: (!manager.is_empty()).then_some(manager),
        level_number: level_of(row),
    }
}

async fn staff_people(
    connection: &mut PgConnection,
    company_id: &str,
    now: i64,
) -> Result<Vec<StaffOverridePersonFact>, Error> {
    let rows = sqlx::query(SQL_STAFF_PEOPLE)
        .bind(company_id)
        .bind(now)
        .bind(now)
        .bind(Option::<String>::None)
        .bind(Option::<String>::None)
        .bind(Option::<String>::None)
        .bind(Option::<String>::None)
        .bind(Option::<String>::None)
        .fetch_all(&mut *connection)
        .await?;
    Ok(rows.iter().map(person_fact).collect())
}

/// Exactly-one active row or none; any read failure swallows to
/// none, exactly the retained `.catch(() => null)` on both
/// `activeStaff` calls.
async fn active_staff(
    connection: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    now: i64,
) -> Option<StaffOverridePersonFact> {
    let rows = sqlx::query(SQL_STAFF_ACTIVE_PERSON)
        .bind(company_id)
        .bind(now)
        .bind(now)
        .bind(user_id)
        .fetch_all(&mut *connection)
        .await
        .ok()?;
    match rows.as_slice() {
        [row] => Some(person_fact(row)),
        _ => None,
    }
}

/// Retained `canOverrideStaffStep(context, actor)`: the actor is a
/// strictly senior member of the assigned approver's reporting
/// chain, independent of the requester/preparer, holding either an
/// appointed CEO/HR seat or a scoped active people-manager
/// assignment for this context's branch/department. `now` is the
/// retained clock bind for the appointed read (epoch millis).
pub async fn can_override_staff_step(
    connection: &mut PgConnection,
    context: &StaffStepOverrideContext,
    actor: &StaffStepOverrideActor,
    now: i64,
) -> Result<bool, Error> {
    let people = staff_people(connection, &context.company_id, now).await?;
    let assigned = active_staff(
        connection,
        &context.company_id,
        &context.assigned_user_id,
        now,
    )
    .await;
    let reviewer = active_staff(connection, &context.company_id, &actor.user_id, now).await;
    let (Some(assigned), Some(reviewer)) = (assigned, reviewer) else {
        return Ok(false);
    };
    if !superior_by_level(assigned.level_number, reviewer.level_number) {
        return Ok(false);
    }
    if !independent_of_request(
        &people,
        &reviewer.person_id,
        &context.requester_user_id,
        context.preparer_user_id.as_deref(),
    ) {
        return Ok(false);
    }
    let chain_people: Vec<StaffPersonFact> = people
        .iter()
        .map(|person| StaffPersonFact {
            person_id: person.person_id.clone(),
            user_id: person.user_id.clone(),
            manager_person_id: person.manager_person_id.clone(),
            branch_id: None,
            department_id: None,
            self_service_top_level: false,
        })
        .collect();
    let chain = reporting_chain(&chain_people, &assigned.person_id)?;
    if !chain
        .iter()
        .any(|person| person.person_id == reviewer.person_id)
    {
        return Ok(false);
    }
    let appointed = sqlx::query_scalar::<_, i32>(SQL_APPOINTED_AUTHORITY)
        .bind(&context.company_id)
        .bind(&reviewer.person_id)
        .bind(now)
        .fetch_optional(&mut *connection)
        .await?
        .is_some();
    let role = sqlx::query_scalar::<_, i32>(SQL_OVERRIDE_ROLE)
        .bind(&actor.assignment_id)
        .bind(&context.company_id)
        .bind(&actor.user_id)
        .bind(context.branch_id.as_deref())
        .bind(context.department_id.as_deref())
        .fetch_optional(&mut *connection)
        .await?
        .is_some();
    Ok(appointed || role)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;

    const NOW: i64 = 1_700_000_000_000;

    fn context(assigned: &str) -> StaffStepOverrideContext {
        StaffStepOverrideContext {
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            requester_user_id: "requester-user".into(),
            preparer_user_id: Some("creator-user".into()),
            assigned_user_id: assigned.into(),
        }
    }

    fn actor(user: &str, assignment: &str) -> StaffStepOverrideActor {
        StaffStepOverrideActor {
            company_id: "company".into(),
            user_id: user.into(),
            role: "manager".into(),
            assignment_id: assignment.into(),
        }
    }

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
            "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','mgr-role','Manager',true,1,'active'),\
             ('*','plain-role','Plain',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','mgr-role',1,'[\"workflow.people_manager\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0),\
             ('*','plain-role',1,'[]','[]','[\"holding\",\"branch\",\"department\"]','system',0);\
             INSERT INTO staff_levels(id,company_id,code,name,rank,active,version,created_at,updated_at,level_number) VALUES \
             ('lvl-1','company','L1','Level 1',1,1,1,0,0,1),\
             ('lvl-3','company','L3','Level 3',3,1,1,0,0,3),\
             ('lvl-5','company','L5','Level 5',5,1,1,0,0,5);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-reviewer','reviewer-user','company','Reviewer','TH','active',1,'system',0,0),\
             ('p-assigned','assigned-user','company','Assigned','TH','active',1,'system',0,0),\
             ('p-requester','requester-user','company','Requester','TH','active',1,'system',0,0),\
             ('p-creator','creator-user','company','Creator','TH','active',1,'system',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,level_id,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-reviewer','p-reviewer','company','branch-1','dept-1','employee','salaried','active','2000-01-01','2999-12-31',NULL,'lvl-1','Staff','THB',1,'system',0,0),\
             ('e-assigned','p-assigned','company','branch-1','dept-1','employee','salaried','active','2000-01-01','2999-12-31','p-reviewer','lvl-3','Staff','THB',1,'system',0,0),\
             ('e-requester','p-requester','company','branch-1','dept-1','employee','salaried','active','2000-01-01','2999-12-31','p-assigned','lvl-5','Staff','THB',1,'system',0,0),\
             ('e-creator','p-creator','company','branch-1','dept-1','employee','salaried','active','2000-01-01','2999-12-31','p-assigned','lvl-5','Staff','THB',1,'system',0,0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-reviewer','reviewer-user','mgr-role','[]','company','branch-1',0,9000000000000,NULL,1,'branch','branch-1',NULL,'manual',NULL),\
             ('a-assigned','assigned-user','plain-role','[]','company','branch-1',0,9000000000000,NULL,1,'branch','branch-1',NULL,'manual',NULL),\
             ('a-requester','requester-user','plain-role','[]','company','branch-1',0,9000000000000,NULL,1,'branch','branch-1',NULL,'manual',NULL);\
             INSERT INTO authority_seats(company_id,kind,scope_id,person_id,effective_at) VALUES \
             ('company','ceo','company','p-reviewer',0)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn superior_override_role_appointed_and_refusals_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        crate::pg_fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();

            // Superior in chain + scoped people-manager role (branch
            // scope matches) + appointed CEO seat: admitted.
            assert!(
                can_override_staff_step(
                    &mut tx,
                    &context("assigned-user"),
                    &actor("reviewer-user", "a-reviewer"),
                    NOW,
                )
                .await
                .unwrap()
            );
            assert!(
                can_override_staff_step(
                    &mut tx,
                    &context("assigned-user"),
                    &StaffStepOverrideActor {
                        company_id: "other-company".into(),
                        ..actor("reviewer-user", "a-reviewer")
                    },
                    NOW,
                )
                .await
                .unwrap()
            );
            assert!(
                !can_override_staff_step(
                    &mut tx,
                    &StaffStepOverrideContext {
                        requester_user_id: "reviewer-user".into(),
                        ..context("assigned-user")
                    },
                    &actor("reviewer-user", "a-reviewer"),
                    NOW,
                )
                .await
                .unwrap()
            );
            // Role scoped to branch-2 does not cover branch-1, but the
            // appointed seat still admits on its own.
            assert!(
                can_override_staff_step(
                    &mut tx,
                    &StaffStepOverrideContext {
                        branch_id: Some("branch-2".into()),
                        ..context("assigned-user")
                    },
                    &actor("reviewer-user", "a-reviewer"),
                    NOW,
                )
                .await
                .unwrap()
            );
            // Drop the appointed seat: the scoped role alone still
            // admits on branch-1, and only there.
            sqlx::query("DELETE FROM authority_seats")
                .execute(&mut *tx)
                .await
                .unwrap();
            assert!(
                can_override_staff_step(
                    &mut tx,
                    &context("assigned-user"),
                    &actor("reviewer-user", "a-reviewer"),
                    NOW,
                )
                .await
                .unwrap()
            );
            assert!(
                can_override_staff_step(
                    &mut tx,
                    &context("assigned-user"),
                    &StaffStepOverrideActor {
                        company_id: "other-company".into(),
                        ..actor("reviewer-user", "a-reviewer")
                    },
                    NOW,
                )
                .await
                .unwrap()
            );
            assert!(
                !can_override_staff_step(
                    &mut tx,
                    &StaffStepOverrideContext {
                        branch_id: Some("branch-2".into()),
                        ..context("assigned-user")
                    },
                    &actor("reviewer-user", "a-reviewer"),
                    NOW,
                )
                .await
                .unwrap()
            );
            // Inferior reviewer (the assignee themselves) is refused
            // by the level gate; a missing assigned user reads false.
            assert!(
                !can_override_staff_step(
                    &mut tx,
                    &context("reviewer-user"),
                    &actor("assigned-user", "a-assigned"),
                    NOW,
                )
                .await
                .unwrap()
            );
            assert!(
                !can_override_staff_step(
                    &mut tx,
                    &context("ghost-user"),
                    &actor("reviewer-user", "a-reviewer"),
                    NOW,
                )
                .await
                .unwrap()
            );
            // Reporting cycle: the retained 409 propagates unchanged.
            sqlx::query(
                "UPDATE hr_engagements SET manager_person_id='p-assigned' WHERE id='e-reviewer'",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            let error = can_override_staff_step(
                &mut tx,
                &context("assigned-user"),
                &actor("reviewer-user", "a-reviewer"),
                NOW,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(
                        error.kind,
                        erpx_platform_shared_server::public::FailureKind::Conflict
                    );
                    assert_eq!(error.code, "REPORTING_CYCLE");
                }
                PgTransactionError::Persistence(_) => panic!("cycle must stay business"),
            }
            tx.rollback().await.unwrap();
        })
        .await;
    }
}
