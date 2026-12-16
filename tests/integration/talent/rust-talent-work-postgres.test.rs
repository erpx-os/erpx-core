//! DB-gated PostgreSQL proof for the Talent work-queue port
//! (`PgTalentWork` over the registered `talent_rd_work_applications`
//! plan), executed on the caller's serializable unit exactly as the
//! Work Projection binding will invoke it.
//!
//! Fixture DDL is owner-local and minimal: the registered plan joins
//! `talent_applications`/`talent_requisitions`/`talent_candidates`
//! and the `assignments` IAM witness behind the two owner IAM
//! functions. Asserts scope filtering (Company/branch/department), the open-only
//! status filter, owner-eligibility witness (revoked owner), row
//! order, exact presentation fields, the deny→empty convention and
//! the empty-source case. Skips when `ERPX_TEST_ADMIN_URL` is absent.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_platform_runtime_server::public::postgres::{
    PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, HoldingId, RecordId, UserId,
};
use erpx_talent_server::public::requisition::TalentActor;
use erpx_talent_server::public::talent_work::{PgTalentWork, TalentWorkRow, talent_work};
use sqlx::AssertSqlSafe;

const NOW: i64 = 1_800_000_000_000;

const DDL: &str = "\
CREATE TABLE assignments(id text primary key,user_id text not null,role text,modules_json text,company_id text not null,branch_id text,valid_from bigint not null,valid_until bigint not null,revoked_at bigint,version bigint,scope_kind text,scope_node_id text,parent_id text,source text,source_id text);\
CREATE FUNCTION iam_assignment_active(text,bigint) RETURNS boolean LANGUAGE sql AS $$ SELECT EXISTS(SELECT 1 FROM assignments a WHERE a.id=$1 AND a.revoked_at IS NULL AND $2>=a.valid_from AND $2<a.valid_until) $$;\
CREATE FUNCTION iam_principal_active(text,text,bigint) RETURNS boolean LANGUAGE sql AS $$ SELECT EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=$1 AND a.company_id=$2 AND a.revoked_at IS NULL AND $3>=a.valid_from AND $3<a.valid_until) $$;\
CREATE TABLE talent_requisitions(id text primary key,company_id text not null,branch_id text,department_id text,job_title text,version bigint,status text,updated_at bigint);\
CREATE TABLE talent_candidates(id text primary key,company_id text not null,legal_name text,status text,version bigint,updated_at bigint);\
CREATE TABLE talent_applications(id text primary key,company_id text not null,requisition_id text,candidate_id text,owner_id text,version bigint,status text,updated_at bigint,requisition_version bigint,created_by text,created_at bigint);\
INSERT INTO assignments VALUES \
 ('as-recruiter','recruiter','people_manager','[]','company-1','branch-1',0,9000000000000,NULL,1,'branch','branch-1',NULL,'manual',NULL),\
 ('as-revoked','revoked-owner','people_manager','[]','company-1','branch-1',0,9000000000000,1,1,'branch','branch-1',NULL,'manual',NULL),\
 ('as-reviewer','reviewer','people_manager','[]','company-1','branch-1',0,9000000000000,NULL,1,'branch','branch-1',NULL,'manual',NULL);\
INSERT INTO talent_requisitions VALUES \
 ('req-1','company-1','branch-1','dept-1','Service specialist',2,'open',100),\
 ('req-2','company-1','branch-2',NULL,'Other branch role',2,'open',100);\
INSERT INTO talent_candidates VALUES \
 ('cand-1','company-1','Anong Candidate','active',1,100),\
 ('cand-2','company-1','Boon Candidate','active',1,100);\
INSERT INTO talent_applications VALUES \
 ('app-1','company-1','req-1','cand-1','recruiter',1,'applied',100,2,'recruiter',1),\
 ('app-2','company-1','req-1','cand-2','revoked-owner',2,'interview',90,2,'reviewer',1),\
 ('app-3','company-1','req-1','cand-1','recruiter',2,'accepted',110,2,'recruiter',1),\
 ('app-4','company-1','req-2','cand-2','recruiter',1,'applied',95,2,'recruiter',1),\
 ('app-5','company-1','req-1','cand-2','recruiter',2,'selected',105,2,'recruiter',1),\
 ('app-6','company-1','req-1','cand-1','recruiter',2,'offered',85,2,'recruiter',1);";

fn actor(user: &str, company: &str, branch: Option<&str>, permissions: &[&str]) -> TalentActor {
    TalentActor {
        user_id: UserId::new(user).unwrap(),
        holding_id: HoldingId::new("h001").unwrap(),
        company_id: CompanyId::new(company).unwrap(),
        branch_id: branch.map(|value| RecordId::new(value).unwrap()),
        department_id: None,
        assignment_id: AssignmentId::new(format!("as-{user}")).unwrap(),
        role: Some("people_manager".into()),
        authority_revision: Some(3),
        assignment_version: Some(1),
        permissions: permissions
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        expires_at: NOW + 60_000,
    }
}

fn scoped_actor(
    user: &str,
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
    permissions: &[&str],
) -> TalentActor {
    TalentActor {
        department_id: department.map(|value| RecordId::new(value).unwrap()),
        ..actor(user, company, branch, permissions)
    }
}

fn reviewer() -> TalentActor {
    actor(
        "recruiter",
        "company-1",
        Some("branch-1"),
        &["records.read", "records.review"],
    )
}

async fn read(
    pool: &erpx_platform_runtime_server::public::postgres::DatabasePool,
    who: TalentActor,
) -> Vec<TalentWorkRow> {
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let who = who.clone();
            Box::pin(async move {
                let mut repository = PgTalentWork::new(connection);
                talent_work(&mut repository, &who, NOW)
                    .await
                    .map_err(PgTransactionError::from)
            })
        })
        .await
        .unwrap_or_else(|error| match error {
            PgTransactionError::Business(inner) => panic!("talent work business error: {inner:?}"),
            PgTransactionError::Persistence(inner) => {
                panic!("talent work persistence error: {inner:?}")
            }
        })
}

#[tokio::test(flavor = "multi_thread")]
async fn work_rows_scope_eligibility_and_presentation_on_one_unit() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping Talent work postgres: ERPX_TEST_ADMIN_URL absent");
        return;
    }
    fixture::with_database(2, |pool| async move {
        sqlx::raw_sql(AssertSqlSafe(DDL.to_owned()))
            .execute(pool.raw())
            .await
            .unwrap();

        // Branch-scoped reviewer: open rows only (terminal app-3
        // excluded; selected/offered included), updated_at DESC,
        // other-branch app-4 excluded.
        let rows = read(&pool, reviewer()).await;
        assert_eq!(
            rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            ["app-5", "app-1", "app-2", "app-6"]
        );
        let by_id = |id: &str| rows.iter().find(|row| row.id == id).unwrap();
        let applied = by_id("app-1");
        assert_eq!(applied.candidate_name, "Anong Candidate");
        assert_eq!(applied.job_title, "Service specialist");
        assert_eq!(applied.status, "applied");
        assert_eq!(applied.updated_at, 100);
        assert!(applied.owner_eligible);
        assert_eq!(applied.presentation().title, "Talent · Anong Candidate");
        assert_eq!(
            applied.presentation().detail,
            "Service specialist · applied"
        );
        assert_eq!(applied.presentation().href, "/talent/app-1");
        assert_eq!(applied.queue("recruiter"), "todo");
        assert!(applied.can_act("recruiter"));

        let stuck = by_id("app-2");
        assert_eq!(stuck.status, "interview");
        assert!(!stuck.owner_eligible);
        assert_eq!(
            stuck.blocker(),
            Some("Owner is no longer eligible; a Talent reviewer must reassign this application.")
        );
        assert_eq!(stuck.next_action(), "Record proposal");
        assert_eq!(stuck.relationship("reviewer"), "team");

        // Selected/offered rows pass the plan's open filter and take
        // the retained "Complete offer" next action.
        assert_eq!(by_id("app-5").status, "selected");
        assert_eq!(by_id("app-5").next_action(), "Complete offer");
        assert_eq!(by_id("app-6").status, "offered");
        assert_eq!(by_id("app-6").next_action(), "Complete offer");
        assert_eq!(by_id("app-6").queue("recruiter"), "todo");

        // Unscoped (holding) actor sees the other branch's open row too.
        let holding = actor(
            "recruiter",
            "company-1",
            None,
            &["records.read", "records.review"],
        );
        let rows = read(&pool, holding).await;
        assert_eq!(
            rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            ["app-5", "app-1", "app-4", "app-2", "app-6"]
        );

        // Department scope comes from the retained plan's binds:
        // dept-1 keeps only req-1 rows (with or without a branch),
        // dept-2 sees none.
        let dept = scoped_actor(
            "recruiter",
            "company-1",
            Some("branch-1"),
            Some("dept-1"),
            &["records.read", "records.review"],
        );
        assert_eq!(
            read(&pool, dept)
                .await
                .iter()
                .map(|row| row.id.as_str())
                .collect::<Vec<_>>(),
            ["app-5", "app-1", "app-2", "app-6"]
        );
        let dept_unbranched = scoped_actor(
            "recruiter",
            "company-1",
            None,
            Some("dept-1"),
            &["records.read", "records.review"],
        );
        assert_eq!(
            read(&pool, dept_unbranched)
                .await
                .iter()
                .map(|row| row.id.as_str())
                .collect::<Vec<_>>(),
            ["app-5", "app-1", "app-2", "app-6"]
        );
        let wrong_dept = scoped_actor(
            "recruiter",
            "company-1",
            Some("branch-1"),
            Some("dept-2"),
            &["records.read", "records.review"],
        );
        assert!(read(&pool, wrong_dept).await.is_empty());

        // Deny (no records.review) arrives as an empty queue, not an error.
        let claimant = actor(
            "recruiter",
            "company-1",
            Some("branch-1"),
            &["records.read"],
        );
        assert!(read(&pool, claimant).await.is_empty());

        // Foreign company scope is empty.
        let foreign = actor(
            "recruiter",
            "company-2",
            Some("branch-1"),
            &["records.read", "records.review"],
        );
        assert!(read(&pool, foreign).await.is_empty());
    })
    .await;
}
