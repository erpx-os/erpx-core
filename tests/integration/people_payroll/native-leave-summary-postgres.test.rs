#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_people_payroll_server::public::native_r3_leave_summary::{
    LeaveSummaryQuery, PgLeaveSummaryRead, leave_summary,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use std::path::Path;

const NOW: i64 = 1_800_000_000_000;

async fn setup(pool: &DatabasePool) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        r#"
        INSERT INTO organization_nodes(id,kind,slug,display_name,company_id)
          VALUES('company','company','company','Company','company');
        INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at)
          VALUES('person','user','company','Leave employee','TH','active','fixture',1,1);
        INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at)
          VALUES('engagement','person','company','employee','salaried','active','2026-01-01','Staff','THB','fixture',1,1);
        INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,scope_kind)
          VALUES('assignment','user','employee','[]','company',0,9999999999999,'holding');
        INSERT INTO leave_types(id,company_id,code,name,tracked,effective_from,created_by,created_at,updated_at)
          VALUES('annual','company','annual','Annual leave',true,'2026-01-01','fixture',1,1);
        INSERT INTO leave_policy_versions(id,company_id,policy_key,version,name,status,effective_from,timezone,created_by,created_at)
          VALUES('policy','company','annual',1,'Company leave','active','2026-01-01','Asia/Bangkok','fixture',1);
        INSERT INTO leave_policy_rules(policy_version_id,leave_type_id,grant_kind,grant_units)
          VALUES('policy','annual','annual',10);
        INSERT INTO leave_policy_assignments(id,company_id,engagement_id,policy_version_id,effective_from,created_by,created_at)
          VALUES('policy-assignment','company','engagement','policy','2026-01-01','fixture',1);
        INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at)
          VALUES('company','people',1,'active',0,NULL,1,'fixture','fixture',1),
                ('company','people-workforce',1,'active',0,NULL,1,'fixture','fixture',1);
        INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
          VALUES('event-people','company','people','fixture','fixture',NULL,
                 '{"companyId":"company","packageId":"people","packageVersion":1,"state":"active","startsAt":0,"endsAt":null,"version":1,"reason":"fixture","evidence":"fixture"}',1),
                ('event-workforce','company','people-workforce','fixture','fixture',NULL,
                 '{"companyId":"company","packageId":"people-workforce","packageVersion":1,"state":"active","startsAt":0,"endsAt":null,"version":1,"reason":"fixture","evidence":"fixture"}',1);
        "#,
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn query(mode: PackageEnforcementMode, assignment: &str) -> LeaveSummaryQuery {
    LeaveSummaryQuery::try_new_authorized(
        "company",
        "user",
        assignment,
        None,
        None,
        NOW,
        mode,
    )
    .unwrap()
}

#[tokio::test]
async fn disabled_mode_reads_the_summary_and_omits_purchase() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let reader = PgLeaveSummaryRead::with_mode(pool, PackageEnforcementMode::Disabled);
        let summary = leave_summary(&reader, &query(PackageEnforcementMode::Disabled, ""))
            .await
            .unwrap();
        assert_eq!(summary.balances[0].available, 0.0);
        assert_eq!(summary.purchase, None);
    })
    .await;
}

#[tokio::test]
async fn enforced_mode_returns_purchase_controls_for_an_active_grant() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let reader = PgLeaveSummaryRead::with_mode(pool, PackageEnforcementMode::Enforced);
        let summary = leave_summary(&reader, &query(PackageEnforcementMode::Enforced, "assignment"))
            .await
            .unwrap();
        let purchase = summary.purchase.expect("purchase controls");
        assert!(purchase.new_work);
        assert!(purchase.settle_existing);
        assert!(purchase.history);
        assert!(!purchase.revision.is_empty());
    })
    .await;
}

#[tokio::test]
async fn enforced_mode_refuses_a_changed_or_revoked_assignment() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        sqlx::query("UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='assignment'")
            .execute(pool.raw())
            .await
            .unwrap();
        let reader = PgLeaveSummaryRead::with_mode(pool, PackageEnforcementMode::Enforced);
        let error = leave_summary(&reader, &query(PackageEnforcementMode::Enforced, "assignment"))
            .await
            .unwrap_err();
        assert_eq!(error.code, "PEOPLE_ACCESS_CHANGED");
    })
    .await;
}

#[tokio::test]
async fn enforced_mode_refuses_a_package_without_the_workforce_grant() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        for statement in [
            "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id) VALUES('fresh','company','fresh','Fresh','fresh')",
            "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,scope_kind) VALUES('fresh-assignment','fresh-user','employee','[]','fresh',0,9999999999999,'holding')",
        ] {
            sqlx::query(statement).execute(pool.raw()).await.unwrap();
        }
        let reader = PgLeaveSummaryRead::with_mode(pool, PackageEnforcementMode::Enforced);
        let query = LeaveSummaryQuery::try_new_authorized(
            "fresh",
            "fresh-user",
            "fresh-assignment",
            None,
            None,
            NOW,
            PackageEnforcementMode::Enforced,
        )
        .unwrap();
        let error = leave_summary(&reader, &query).await.unwrap_err();
        assert!(
            error.code == "PACKAGE_REQUIRED" || error.code == "PACKAGE_INACTIVE",
            "unexpected {}",
            error.code
        );
    })
    .await;
}
