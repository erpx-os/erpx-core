#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_platform_composition::people_lifecycle_worker::run_once;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::HoldingId;
use sqlx::Row;
use std::path::Path;

const NOW: i64 = 1_700_000_000_000;

async fn setup(pool: &DatabasePool) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO staff_levels(id,company_id,code,name,rank,active,version,created_at,updated_at) VALUES('level-in','company','L1','Level 1',1,1,1,0,0);
         INSERT INTO organization_positions(id,company_id,branch_id,department_id,title,level_id,reports_to_position_id,is_ceo,active,version,created_by,created_at,updated_at) VALUES('pos-in','company','branch','department','Chief','level-in',NULL,1,1,1,'fixture',0,0);
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','hr-role','HR',false,1,'active');
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','hr-role',1,'[]'::jsonb,'[]'::jsonb,'[\"holding\"]'::jsonb,'fixture',0);
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at) VALUES('assign-in','user-in','hr-role','[]','company',NULL,0,1800000000000,NULL);
         INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,merged_into_id,created_by,created_at,updated_at) VALUES('person-in','user-in','company','Inbound','TH','active',NULL,'fixture',0,0);
         INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,created_by,created_at,updated_at) VALUES('eng-in','person-in','company','branch','department','employee','salaried','active','2020-01-01',NULL,'Engineer','THB','fixture',0,0);
         INSERT INTO employees(id,user_id,company_id,branch_id,display_name,status,created_at,department_id,person_id) VALUES('emp-in','user-in','company','branch','Inbound','active',0,'department','person-in');
         INSERT INTO people_lifecycle_cases(id,company_id,person_id,engagement_id,kind,status,version,effective_at,package_id,package_revision,attempts,next_attempt_at,definition,review_snapshot,authorizing_assignment_id,created_by,updated_at) VALUES('case-in','company','person-in','eng-in','onboarding','scheduled',1,1699999999000,NULL,NULL,0,0,'{\"positionId\":\"pos-in\",\"managerPersonId\":null,\"acceptRecommendedPay\":false,\"acceptRecommendedLeave\":false,\"timezone\":\"Asia/Bangkok\",\"reason\":\"returning\",\"lastWorkingDate\":null}'::jsonb,'{\"levelId\":\"level-in\",\"positionBranch\":\"branch\",\"positionDepartment\":\"department\",\"engagementVersion\":1}'::jsonb,'assign-in','hr-user',0)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn scalar_text(pool: &DatabasePool, sql: &'static str) -> String {
    let mut connection = pool.raw().acquire().await.unwrap();
    let row = sqlx::query(sql)
        .fetch_one(&mut *connection)
        .await
        .unwrap();
    row.try_get::<String, _>(0).unwrap_or_default()
}

#[tokio::test]
async fn enforced_worker_refuses_without_grant_then_applies_with_active_grant() {
    let mode = std::env::var("ERPX_PEOPLE_PACKAGE_ENFORCEMENT").unwrap();
    let environment = std::env::var("ERPX_ENVIRONMENT").unwrap();
    assert_eq!(mode, "enforced");
    assert_eq!(environment, "local");
    eprintln!(
        "fleet670 enforced env applied ERPX_PEOPLE_PACKAGE_ENFORCEMENT={mode} ERPX_ENVIRONMENT={environment}"
    );
    fixture::with_database(4, |pool| async move {
        setup(&pool).await;
        let holding = HoldingId::new("h001").unwrap();
        let before = scalar_text(
            &pool,
            "SELECT status||'|'||attempts::text||'|'||version::text||'|'||next_attempt_at::text||'|'||updated_at::text||'|'||coalesce(package_id,'')||'|'||coalesce(package_revision::text,'')||'|'||coalesce(last_error,'') FROM people_lifecycle_cases WHERE id='case-in'",
        )
        .await;
        let before_effects = scalar_text(
            &pool,
            "SELECT (SELECT count(*)::text FROM company_package_grants WHERE company_id='company' AND package_id='people' AND package_version=1 AND state='active')||'|'||(SELECT count(*)::text FROM hr_engagements WHERE id='eng-in' AND position_id IS NOT NULL)",
        )
        .await;
        assert_eq!(before_effects, "0|0");
        let empty = run_once(pool.clone(), holding.clone(), NOW).await;
        let after = scalar_text(
            &pool,
            "SELECT status||'|'||attempts::text||'|'||version::text||'|'||next_attempt_at::text||'|'||updated_at::text||'|'||coalesce(package_id,'')||'|'||coalesce(package_revision::text,'')||'|'||coalesce(last_error,'') FROM people_lifecycle_cases WHERE id='case-in'",
        )
        .await;
        let after_effects = scalar_text(
            &pool,
            "SELECT (SELECT count(*)::text FROM company_package_grants WHERE company_id='company' AND package_id='people' AND package_version=1 AND state='active')||'|'||(SELECT count(*)::text FROM hr_engagements WHERE id='eng-in' AND position_id IS NOT NULL)",
        )
        .await;
        assert_eq!(
            after, before,
            "enforced no-grant run must not change the case"
        );
        assert_eq!(
            after_effects, before_effects,
            "enforced no-grant run must not claim or apply effects"
        );
        eprintln!(
            "enforced no-grant processed={} unchanged={}",
            empty
                .as_ref()
                .map(|count| count.to_string())
                .unwrap_or_else(|_| "err".to_owned()),
            after == before && after_effects == before_effects
        );
        assert_eq!(
            empty.unwrap(),
            0,
            "enforced worker without a grant must claim no cases"
        );
        assert_eq!(
            scalar_text(
                &pool,
                "SELECT status FROM people_lifecycle_cases WHERE id='case-in'"
            )
            .await,
            "scheduled"
        );
        assert_eq!(
            scalar_text(
                &pool,
                "SELECT attempts::text FROM people_lifecycle_cases WHERE id='case-in'"
            )
            .await,
            "0"
        );
        assert_eq!(
            scalar_text(
                &pool,
                "SELECT count(*)::text FROM hr_engagements WHERE id='eng-in' AND position_id='pos-in'"
            )
            .await,
            "0"
        );
        sqlx::raw_sql(
            "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) VALUES('company','people',1,'active',0,NULL,1,'fixture','fixture',1);
             INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) VALUES('event-people-enforced','company','people','fixture','fixture',NULL,'{\"companyId\":\"company\",\"packageId\":\"people\",\"packageVersion\":1,\"state\":\"active\",\"startsAt\":0,\"endsAt\":null,\"version\":1,\"reason\":\"fixture\",\"evidence\":\"fixture\"}',1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            scalar_text(
                &pool,
                "SELECT count(*)::text FROM company_package_grants WHERE company_id='company' AND package_id='people' AND package_version=1 AND state='active'"
            )
            .await,
            "1"
        );
        let allowed = run_once(pool.clone(), holding, NOW).await;
        eprintln!(
            "enforced active-grant processed={}",
            allowed
                .as_ref()
                .map(|count| count.to_string())
                .unwrap_or_else(|_| "err".to_owned())
        );
        assert_eq!(allowed.unwrap(), 1);
        assert_eq!(
            scalar_text(
                &pool,
                "SELECT status FROM people_lifecycle_cases WHERE id='case-in'"
            )
            .await,
            "completed"
        );
        assert_eq!(
            scalar_text(
                &pool,
                "SELECT count(*)::text FROM hr_engagements WHERE id='eng-in' AND position_id='pos-in'"
            )
            .await,
            "1"
        );
        assert_eq!(
            scalar_text(
                &pool,
                "SELECT (SELECT count(*)::text FROM company_package_grants WHERE company_id='company' AND package_id='people' AND package_version=1 AND state='active')||'|'||(SELECT count(*)::text FROM hr_engagements WHERE id='eng-in' AND position_id IS NOT NULL)"
            )
            .await,
            "1|1"
        );
    })
    .await;
}
