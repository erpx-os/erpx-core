use erpx_platform_runtime_server::public::postgres::{
    connect_pool, load_migrations, migrate_database, DatabaseConfig, DatabasePool, MigrationTrack,
    PgTransactionError, PgUnitOfWork, PoolLimits, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, HoldingId, RecordId, UserId,
};
use erpx_talent_server::public::candidate::{candidate_privacy_workspace, PgTalentCandidates};
use erpx_talent_server::public::requisition::{
    requisition_detail, requisition_workspace, PgTalentRequisitions, TalentActor,
};
use erpx_talent_server::public::talent_workspace::{
    talent_workspace, PgTalentWorkspace, TalentWorkspace,
};
use sqlx::{postgres::PgConnectOptions, AssertSqlSafe, Connection, PgConnection, Row};
use std::{
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

const NOW: i64 = 1_800_000_000_000;

fn denied_business<T>(
    result: Result<T, PgTransactionError<BusinessError>>,
    code: &str,
    kind: FailureKind,
) {
    match result {
        Err(PgTransactionError::Business(error)) => {
            assert_eq!(error.code, code);
            assert_eq!(error.kind, kind);
        }
        Err(PgTransactionError::Persistence(_)) => panic!("expected a business failure"),
        Ok(_) => panic!("expected a business failure"),
    }
}

fn actor(
    user: &str,
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
    assignment: &str,
    role: &str,
    permissions: &[&str],
) -> TalentActor {
    TalentActor {
        user_id: UserId::new(user).unwrap(),
        holding_id: HoldingId::new("h001").unwrap(),
        company_id: CompanyId::new(company).unwrap(),
        branch_id: branch.map(|value| RecordId::new(value).unwrap()),
        department_id: department.map(|value| RecordId::new(value).unwrap()),
        assignment_id: AssignmentId::new(assignment).unwrap(),
        role: Some(role.into()),
        authority_revision: Some(1),
        assignment_version: Some(1),
        permissions: permissions
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        expires_at: NOW + 600_000,
    }
}

fn recruiter() -> TalentActor {
    actor(
        "recruiter",
        "company",
        Some("branch"),
        None,
        "assignment-recruiter",
        "people_manager",
        &["records.read", "records.write", "records.review"],
    )
}

fn holding_recruiter() -> TalentActor {
    actor(
        "holding-user",
        "company",
        None,
        None,
        "assignment-holding",
        "people_manager",
        &["records.read", "records.write", "records.review"],
    )
}

fn legal_actor() -> TalentActor {
    actor(
        "legal-a",
        "company",
        None,
        None,
        "assignment-legal-a",
        "holding_owner",
        &[
            "records.read",
            "records.write",
            "records.review",
            "legal.hold",
            "legal.hold.release",
            "legal.destroy",
            "people.manage",
        ],
    )
}

fn foreign_recruiter() -> TalentActor {
    actor(
        "foreign-user",
        "foreign",
        Some("foreign-branch"),
        None,
        "assignment-foreign",
        "people_manager",
        &["records.read", "records.write", "records.review"],
    )
}

fn foreign_legal() -> TalentActor {
    actor(
        "foreign-legal",
        "foreign",
        None,
        None,
        "assignment-foreign-legal",
        "holding_owner",
        &["records.read", "legal.hold", "people.manage"],
    )
}

async fn migrate(pool: &DatabasePool) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
}

async fn seed(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy,version) VALUES \
         ('company','recruiter','local:recruiter','active','local',1),\
         ('company','reviewer','local:reviewer','active','local',1),\
         ('company','holding-user','local:holding-user','active','local',1),\
         ('company','branch2-user','local:branch2-user','active','local',1),\
         ('company','revoked','local:revoked','active','local',1),\
         ('company','legal-a','local:legal-a','active','local',1),\
         ('company','legal-revoked','local:legal-revoked','active','local',1),\
         ('foreign','foreign-user','local:foreign-user','active','local',1),\
         ('foreign','foreign-legal','local:foreign-legal','active','local',1);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,scope_kind,scope_node_id,source) VALUES \
         ('assignment-recruiter','recruiter','people_manager','[]','company','branch',0,9000000000000,NULL,'branch','branch','manual'),\
         ('assignment-reviewer','reviewer','people_manager','[]','company','branch',0,9000000000000,NULL,'branch','branch','manual'),\
         ('assignment-holding','holding-user','people_manager','[]','company',NULL,0,9000000000000,NULL,'holding','company','manual'),\
         ('assignment-branch2','branch2-user','people_manager','[]','company','other-branch',0,9000000000000,NULL,'branch','other-branch','manual'),\
         ('assignment-revoked','revoked','people_manager','[]','company','branch',0,9000000000000,1,'branch','branch','manual'),\
         ('assignment-legal-a','legal-a','holding_owner','[]','company',NULL,0,9000000000000,NULL,'holding','company','manual'),\
         ('assignment-legal-revoked','legal-revoked','holding_owner','[]','company',NULL,0,9000000000000,1,'holding','company','manual'),\
         ('assignment-foreign','foreign-user','people_manager','[]','foreign','foreign-branch',0,9000000000000,NULL,'branch','foreign-branch','manual'),\
         ('assignment-foreign-legal','foreign-legal','holding_owner','[]','foreign',NULL,0,9000000000000,NULL,'holding','foreign','manual');\
         INSERT INTO talent_requisitions(id,company_id,branch_id,department_id,job_title,openings,target_start_date,description,status,created_by,reviewed_by,version,created_at,updated_at) VALUES \
         ('req-a','company','branch','dept-1','Synthetic Engineer',1,'2027-02-01','Synthetic role','open','recruiter','reviewer',2,1,300),\
         ('req-b','company','branch',NULL,'Support Engineer',2,'2027-03-01','Support role','open','recruiter',NULL,1,1,200),\
         ('req-other','company','other-branch',NULL,'Other Branch Engineer',1,'2027-04-01','Other branch role','draft','recruiter',NULL,1,1,250),\
         ('req-f','foreign','foreign-branch',NULL,'Foreign Engineer',1,'2027-02-01','Foreign role','open','foreign-user',NULL,2,1,100);\
         INSERT INTO talent_requisition_events(id,requisition_id,version,action,actor_id,reason,status,created_at) VALUES \
         ('req-a-ev-1','req-a',1,'create','recruiter','Hiring need drafted','draft',1),\
         ('req-a-ev-2','req-a',2,'approve','reviewer','Headcount reviewed','approved',2);\
         INSERT INTO talent_candidates(id,company_id,legal_name,email,phone,consent_evidence,consented_at,retention_until,status,created_by,version,created_at,updated_at,privacy_hold,privacy_requested_by) VALUES \
         ('cand-a','company','Anong Synthetic','anong@example.test','0812345678','Signed consent',1,'2027-01-01','active','recruiter',2,1,300,true,'legal-a'),\
         ('cand-b','company','Boon Synthetic','boon@example.test',NULL,'Signed consent',1,'2027-06-01','active','recruiter',1,1,200,false,NULL),\
         ('cand-f','foreign','Foreign Candidate','foreign@example.test',NULL,'Signed consent',1,'2027-01-01','active','foreign-user',1,1,100,false,NULL);\
         INSERT INTO talent_candidate_privacy_events(id,candidate_id,company_id,action,candidate_version,actor_id,reason,command_id,created_at) VALUES \
         ('pe-a-1','cand-a','company','hold',2,'legal-a','Preservation hold','probe-hold-1',5);\
         INSERT INTO talent_applications(id,company_id,requisition_id,requisition_version,candidate_id,status,owner_id,created_by,version,created_at,updated_at) VALUES \
         ('app-a','company','req-a',2,'cand-a','applied','recruiter','recruiter',1,1,300),\
         ('app-b','company','req-b',1,'cand-b','interview','recruiter','recruiter',1,1,200),\
         ('app-c','company','req-a',2,'cand-b','selected','revoked','recruiter',2,1,250),\
         ('app-f','foreign','req-f',2,'cand-f','applied','foreign-user','foreign-user',1,1,100);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn with_database<F, Fut>(test: F)
where
    F: FnOnce(DatabasePool) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    sqlx::test_block_on(async move {
        let admin_url = std::env::var("ERPX_TEST_ADMIN_URL")
            .expect("ERPX_TEST_ADMIN_URL required for isolated native Postgres tests");
        let admin_options = PgConnectOptions::from_str(&admin_url).expect("invalid test admin URL");
        assert_eq!(admin_options.get_host(), "127.0.0.1");
        assert!(matches!(admin_options.get_port(), 5432 | 49152));
        assert_eq!(admin_options.get_database(), Some("postgres"));
        assert_eq!(admin_options.get_username(), "erpx_test_admin");
        let mut admin = PgConnection::connect_with(&admin_options)
            .await
            .expect("test administrator unavailable");
        static NEXT_DATABASE: AtomicU64 = AtomicU64::new(0);
        let token = format!(
            "{}{}{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT_DATABASE.fetch_add(1, Ordering::SeqCst)
        );
        let name = format!("erpx_dev_rust_recruitexit_{token}");
        let lease = format!("erpx-rust-recruit-exit-test:{token}");
        sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE DATABASE \"{name}\" TEMPLATE template0"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        sqlx::raw_sql(AssertSqlSafe(format!(
            "REVOKE CONNECT ON DATABASE \"{name}\" FROM PUBLIC; COMMENT ON DATABASE \"{name}\" IS '{lease}'"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let config = DatabaseConfig::from_options(admin_options.clone().database(&name)).unwrap();
        let pool = connect_pool(
            &config,
            PoolLimits {
                max_connections: 2,
                acquire_timeout: Duration::from_secs(5),
            },
        )
        .await
        .unwrap();
        test(pool.clone()).await;
        pool.close().await;
        let ownership = sqlx::query(
            "SELECT pg_get_userbyid(datdba)::text owner,shobj_description(oid,'pg_database') lease FROM pg_database WHERE datname=$1",
        )
        .bind(&name)
        .fetch_one(&mut admin)
        .await
        .unwrap();
        assert_eq!(ownership.get::<String, _>("owner"), "erpx_test_admin");
        assert_eq!(ownership.get::<String, _>("lease"), lease);
        for attempt in 0..30 {
            match sqlx::raw_sql(AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
                .execute(&mut admin)
                .await
            {
                Ok(_) => break,
                Err(error)
                    if error.as_database_error().and_then(|e| e.code()).as_deref()
                        == Some("55006")
                        && attempt < 29 =>
                {
                    std::thread::sleep(Duration::from_millis(100))
                }
                Err(error) => panic!(
                    "owned test database cleanup failed (SQLSTATE {:?})",
                    error.as_database_error().and_then(|e| e.code())
                ),
            }
        }
    });
}

async fn req_list(
    pool: &DatabasePool,
    who: TalentActor,
) -> Result<serde_json::Value, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let who = who.clone();
            Box::pin(async move {
                let mut repository = PgTalentRequisitions::new(connection);
                requisition_workspace(&mut repository, &who, NOW).await
            })
        })
        .await
}

async fn req_detail(
    pool: &DatabasePool,
    who: TalentActor,
    id: &str,
) -> Result<serde_json::Value, PgTransactionError<BusinessError>> {
    let id = id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let who = who.clone();
            let id = id.clone();
            Box::pin(async move {
                let mut repository = PgTalentRequisitions::new(connection);
                requisition_detail(&mut repository, &who, &id, NOW).await
            })
        })
        .await
}

async fn ws(
    pool: &DatabasePool,
    who: TalentActor,
) -> Result<TalentWorkspace, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let who = who.clone();
            Box::pin(async move {
                let mut repository = PgTalentWorkspace::new(connection);
                talent_workspace(&mut repository, &who, NOW)
                    .await
                    .map_err(PgTransactionError::from)
            })
        })
        .await
}

async fn privacy(
    pool: &DatabasePool,
    who: TalentActor,
    id: &str,
) -> Result<serde_json::Value, PgTransactionError<BusinessError>> {
    let id = id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let who = who.clone();
            let id = id.clone();
            Box::pin(async move {
                let mut repository = PgTalentCandidates::new(connection);
                candidate_privacy_workspace(&mut repository, &who, &id, NOW).await
            })
        })
        .await
}

fn text<'a>(row: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    row.get(key).and_then(|v| v.as_str())
}

fn number(row: &serde_json::Value, key: &str) -> Option<i64> {
    row.get(key).and_then(|v| v.as_i64())
}

fn row_ids(rows: &[serde_json::Value]) -> Vec<&str> {
    rows.iter()
        .map(|row| row.get("id").and_then(|v| v.as_str()).unwrap())
        .collect()
}

fn list_of<'a>(value: &'a serde_json::Value, key: &str) -> &'a Vec<serde_json::Value> {
    value.get(key).and_then(|v| v.as_array()).unwrap()
}

fn expired(mut who: TalentActor) -> TalentActor {
    who.expires_at = NOW;
    who
}

#[test]
fn requisitions_list_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            seed(&pool).await;
            let first = req_list(&pool, recruiter()).await.unwrap();
            assert_eq!(
                row_ids(list_of(&first, "requisitions")),
                vec!["req-a", "req-b"]
            );
            let lead = &list_of(&first, "requisitions")[0];
            assert_eq!(text(lead, "company_id"), Some("company"));
            assert_eq!(text(lead, "branch_id"), Some("branch"));
            assert_eq!(text(lead, "department_id"), Some("dept-1"));
            assert_eq!(text(lead, "job_title"), Some("Synthetic Engineer"));
            assert_eq!(number(lead, "openings"), Some(1));
            assert_eq!(text(lead, "target_start_date"), Some("2027-02-01"));
            assert_eq!(text(lead, "status"), Some("open"));
            assert_eq!(text(lead, "created_by"), Some("recruiter"));
            assert_eq!(text(lead, "reviewed_by"), Some("reviewer"));
            assert_eq!(number(lead, "version"), Some(2));
            assert_eq!(number(lead, "updated_at"), Some(300));
            assert_eq!(lead["canApprove"], false);
            assert_eq!(lead["canClose"], true);
            let reread = req_list(&pool, recruiter()).await.unwrap();
            assert_eq!(reread, first);
            let holding = req_list(&pool, holding_recruiter()).await.unwrap();
            assert_eq!(
                row_ids(list_of(&holding, "requisitions")),
                vec!["req-a", "req-other", "req-b"]
            );
            let foreign = req_list(&pool, foreign_recruiter()).await.unwrap();
            assert_eq!(row_ids(list_of(&foreign, "requisitions")), vec!["req-f"]);
            assert_eq!(
                text(&list_of(&foreign, "requisitions")[0], "company_id"),
                Some("foreign")
            );
            denied_business(
                req_list(
                    &pool,
                    actor(
                        "recruiter",
                        "company",
                        Some("branch"),
                        None,
                        "assignment-recruiter",
                        "people_manager",
                        &["records.read"],
                    ),
                )
                .await,
                "TALENT_PRIVACY_FORBIDDEN",
                FailureKind::Forbidden,
            );
            denied_business(
                req_list(
                    &pool,
                    actor(
                        "recruiter",
                        "company",
                        Some("branch"),
                        None,
                        "assignment-recruiter",
                        "people_manager",
                        &[],
                    ),
                )
                .await,
                "TALENT_PRIVACY_FORBIDDEN",
                FailureKind::Forbidden,
            );
            denied_business(
                req_list(&pool, expired(recruiter())).await,
                "WORK_CONTEXT_CHANGED",
                FailureKind::Conflict,
            );
            denied_business(
                req_list(
                    &pool,
                    actor(
                        "revoked",
                        "company",
                        Some("branch"),
                        None,
                        "assignment-revoked",
                        "people_manager",
                        &["records.read", "records.write", "records.review"],
                    ),
                )
                .await,
                "TALENT_ACCESS_CHANGED",
                FailureKind::Forbidden,
            );
            denied_business(
                req_list(
                    &pool,
                    actor(
                        "recruiter",
                        "ghost",
                        Some("branch"),
                        None,
                        "assignment-recruiter",
                        "people_manager",
                        &["records.read", "records.write", "records.review"],
                    ),
                )
                .await,
                "TALENT_ACCESS_CHANGED",
                FailureKind::Forbidden,
            );
            sqlx::raw_sql(
                "UPDATE talent_requisitions SET job_title='Synthetic Engineer II',updated_at=400 WHERE id='req-a'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let renamed = req_list(&pool, recruiter()).await.unwrap();
            assert_eq!(
                row_ids(list_of(&renamed, "requisitions")),
                vec!["req-a", "req-b"]
            );
            assert_eq!(
                text(&list_of(&renamed, "requisitions")[0], "job_title"),
                Some("Synthetic Engineer II")
            );
            assert_eq!(
                number(&list_of(&renamed, "requisitions")[0], "version"),
                Some(2)
            );
        })
    });
}

#[test]
fn requisition_detail_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            seed(&pool).await;
            let first = req_detail(&pool, recruiter(), "req-a").await.unwrap();
            let requisition = &first["requisition"];
            assert_eq!(text(requisition, "id"), Some("req-a"));
            assert_eq!(text(requisition, "company_id"), Some("company"));
            assert_eq!(text(requisition, "branch_id"), Some("branch"));
            assert_eq!(text(requisition, "department_id"), Some("dept-1"));
            assert_eq!(text(requisition, "job_title"), Some("Synthetic Engineer"));
            assert_eq!(number(requisition, "openings"), Some(1));
            assert_eq!(text(requisition, "description"), Some("Synthetic role"));
            assert_eq!(text(requisition, "status"), Some("open"));
            assert_eq!(text(requisition, "reviewed_by"), Some("reviewer"));
            assert_eq!(number(requisition, "version"), Some(2));
            let events = list_of(&first, "events");
            assert_eq!(events.len(), 2);
            assert_eq!(number(&events[0], "version"), Some(1));
            assert_eq!(text(&events[0], "action"), Some("create"));
            assert_eq!(text(&events[0], "status"), Some("draft"));
            assert_eq!(number(&events[1], "version"), Some(2));
            assert_eq!(text(&events[1], "action"), Some("approve"));
            assert_eq!(text(&events[1], "actor_id"), Some("reviewer"));
            assert_eq!(text(&events[1], "status"), Some("approved"));
            let reread = req_detail(&pool, recruiter(), "req-a").await.unwrap();
            assert_eq!(reread, first);
            let foreign_owned = req_detail(&pool, foreign_recruiter(), "req-f")
                .await
                .unwrap();
            assert_eq!(text(&foreign_owned["requisition"], "id"), Some("req-f"));
            assert!(list_of(&foreign_owned, "events").is_empty());
            denied_business(
                req_detail(
                    &pool,
                    actor(
                        "recruiter",
                        "company",
                        Some("branch"),
                        None,
                        "assignment-recruiter",
                        "people_manager",
                        &["records.read"],
                    ),
                    "req-a",
                )
                .await,
                "TALENT_PRIVACY_FORBIDDEN",
                FailureKind::Forbidden,
            );
            denied_business(
                req_detail(&pool, expired(recruiter()), "req-a").await,
                "WORK_CONTEXT_CHANGED",
                FailureKind::Conflict,
            );
            denied_business(
                req_detail(
                    &pool,
                    actor(
                        "revoked",
                        "company",
                        Some("branch"),
                        None,
                        "assignment-revoked",
                        "people_manager",
                        &["records.read", "records.write", "records.review"],
                    ),
                    "req-a",
                )
                .await,
                "TALENT_ACCESS_CHANGED",
                FailureKind::Forbidden,
            );
            for (who, id) in [
                (recruiter(), "req-missing"),
                (recruiter(), ""),
                (recruiter(), "req-f"),
                (foreign_recruiter(), "req-a"),
                (
                    actor(
                        "branch2-user",
                        "company",
                        Some("other-branch"),
                        None,
                        "assignment-branch2",
                        "people_manager",
                        &["records.read", "records.write", "records.review"],
                    ),
                    "req-a",
                ),
            ] {
                denied_business(
                    req_detail(&pool, who, id).await,
                    "TALENT_REQUISITION_NOT_FOUND",
                    FailureKind::NotFound,
                );
            }
            let event_update = sqlx::raw_sql(
                "UPDATE talent_requisition_events SET reason='rewritten' WHERE id='req-a-ev-1'",
            )
            .execute(pool.raw())
            .await;
            assert_eq!(
                event_update
                    .unwrap_err()
                    .as_database_error()
                    .and_then(|e| e.code())
                    .as_deref(),
                Some("23514")
            );
            sqlx::raw_sql(
                "UPDATE talent_requisitions SET description='Synthetic role revised' WHERE id='req-a'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let revised = req_detail(&pool, recruiter(), "req-a").await.unwrap();
            assert_eq!(
                text(&revised["requisition"], "description"),
                Some("Synthetic role revised")
            );
            assert_eq!(number(&revised["requisition"], "version"), Some(2));
            assert_eq!(list_of(&revised, "events"), list_of(&first, "events"));
        })
    });
}

#[test]
fn workspace_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            seed(&pool).await;
            let first = ws(&pool, recruiter()).await.unwrap();
            assert_eq!(first.actor_id, "recruiter");
            assert!(first.can_review);
            assert_eq!(
                first
                    .requisitions
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["req-a", "req-b"]
            );
            assert_eq!(
                first
                    .candidates
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["cand-a", "cand-b"]
            );
            let lead_candidate = &first.candidates[0];
            assert_eq!(lead_candidate.legal_name, "Anong Synthetic");
            assert_eq!(lead_candidate.email, "anong@example.test");
            assert_eq!(lead_candidate.retention_until, "2027-01-01");
            assert_eq!(lead_candidate.status, "active");
            assert_eq!(lead_candidate.version, 2);
            assert_eq!(
                first
                    .applications
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["app-a", "app-c", "app-b"]
            );
            let lead_application = &first.applications[0];
            assert_eq!(lead_application.company_id, "company");
            assert_eq!(lead_application.requisition_id, "req-a");
            assert_eq!(lead_application.candidate_id, "cand-a");
            assert_eq!(lead_application.status, "applied");
            assert_eq!(lead_application.owner_id, "recruiter");
            assert_eq!(lead_application.job_title, "Synthetic Engineer");
            assert_eq!(lead_application.candidate_name, "Anong Synthetic");
            assert!(lead_application.owner_eligible);
            let revoked_owned = &first.applications[1];
            assert_eq!(revoked_owned.id, "app-c");
            assert_eq!(revoked_owned.owner_id, "revoked");
            assert_eq!(revoked_owned.status, "selected");
            assert!(!revoked_owned.owner_eligible);
            assert_eq!(
                first
                    .people
                    .iter()
                    .map(|row| (row.id.as_str(), row.name.as_str()))
                    .collect::<Vec<_>>(),
                vec![
                    ("branch2-user", "branch2-user"),
                    ("holding-user", "holding-user"),
                    ("legal-a", "legal-a"),
                    ("recruiter", "recruiter"),
                    ("reviewer", "reviewer"),
                ]
            );
            let reread = ws(&pool, recruiter()).await.unwrap();
            assert_eq!(reread, first);
            let dept = ws(
                &pool,
                actor(
                    "recruiter",
                    "company",
                    Some("branch"),
                    Some("dept-1"),
                    "assignment-recruiter",
                    "people_manager",
                    &["records.read", "records.write", "records.review"],
                ),
            )
            .await
            .unwrap();
            assert_eq!(
                dept.requisitions
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["req-a"]
            );
            assert_eq!(
                dept.applications
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["app-a", "app-c"]
            );
            assert_eq!(dept.candidates.len(), 2);
            let holding = ws(&pool, holding_recruiter()).await.unwrap();
            assert_eq!(
                holding
                    .requisitions
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["req-a", "req-other", "req-b"]
            );
            let foreign = ws(&pool, foreign_recruiter()).await.unwrap();
            assert_eq!(
                foreign
                    .requisitions
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["req-f"]
            );
            assert_eq!(
                foreign
                    .candidates
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["cand-f"]
            );
            assert_eq!(
                foreign
                    .applications
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["app-f"]
            );
            assert_eq!(
                foreign
                    .people
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["foreign-legal", "foreign-user"]
            );
            let ghost = ws(
                &pool,
                actor(
                    "recruiter",
                    "ghost",
                    Some("branch"),
                    None,
                    "assignment-recruiter",
                    "people_manager",
                    &["records.read", "records.write", "records.review"],
                ),
            )
            .await
            .unwrap();
            assert!(ghost.requisitions.is_empty());
            assert!(ghost.candidates.is_empty());
            assert!(ghost.applications.is_empty());
            assert!(ghost.people.is_empty());
            denied_business(
                ws(
                    &pool,
                    actor(
                        "recruiter",
                        "company",
                        Some("branch"),
                        None,
                        "assignment-recruiter",
                        "people_manager",
                        &["records.read"],
                    ),
                )
                .await,
                "TALENT_PRIVACY_FORBIDDEN",
                FailureKind::Forbidden,
            );
            denied_business(
                ws(
                    &pool,
                    actor(
                        "recruiter",
                        "company",
                        Some("branch"),
                        None,
                        "assignment-recruiter",
                        "people_manager",
                        &[],
                    ),
                )
                .await,
                "TALENT_PRIVACY_FORBIDDEN",
                FailureKind::Forbidden,
            );
            denied_business(
                ws(&pool, expired(recruiter())).await,
                "WORK_CONTEXT_CHANGED",
                FailureKind::Conflict,
            );
            sqlx::raw_sql(
                "UPDATE talent_candidates SET legal_name='Anong Renamed' WHERE id='cand-a'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let renamed = ws(&pool, recruiter()).await.unwrap();
            assert_eq!(renamed.candidates[0].legal_name, "Anong Renamed");
            assert_eq!(renamed.candidates[0].email, "anong@example.test");
            assert_eq!(renamed.applications[0].candidate_name, "Anong Renamed");
            assert_eq!(renamed.applications[0].id, "app-a");
            assert_eq!(renamed.applications[1], first.applications[1]);
            assert_eq!(renamed.requisitions, first.requisitions);
            assert_eq!(renamed.people, first.people);
        })
    });
}

#[test]
fn candidate_privacy_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            seed(&pool).await;
            let first = privacy(&pool, legal_actor(), "cand-a").await.unwrap();
            let candidate = &first["candidate"];
            assert_eq!(text(candidate, "id"), Some("cand-a"));
            assert_eq!(text(candidate, "status"), Some("active"));
            assert_eq!(number(candidate, "version"), Some(2));
            assert_eq!(text(candidate, "retentionUntil"), Some("2027-01-01"));
            assert_eq!(candidate["privacyHold"], true);
            assert_eq!(first["actions"]["hold"], false);
            assert_eq!(first["actions"]["release"], true);
            assert_eq!(first["actions"]["withdraw"], true);
            assert_eq!(first["actions"]["erase"], false);
            assert!(first.get("purchase").is_none());
            let history = list_of(&first, "history");
            assert_eq!(history.len(), 1);
            assert_eq!(text(&history[0], "id"), Some("pe-a-1"));
            assert_eq!(text(&history[0], "action"), Some("hold"));
            assert_eq!(number(&history[0], "candidateVersion"), Some(2));
            assert_eq!(number(&history[0], "createdAt"), Some(5));
            let reread = privacy(&pool, legal_actor(), "cand-a").await.unwrap();
            assert_eq!(reread, first);
            let foreign_owned = privacy(&pool, foreign_legal(), "cand-f").await.unwrap();
            assert_eq!(text(&foreign_owned["candidate"], "id"), Some("cand-f"));
            assert_eq!(text(&foreign_owned["candidate"], "status"), Some("active"));
            assert_eq!(foreign_owned["candidate"]["privacyHold"], false);
            assert_eq!(foreign_owned["actions"]["hold"], true);
            assert!(list_of(&foreign_owned, "history").is_empty());
            denied_business(
                privacy(
                    &pool,
                    actor(
                        "legal-a",
                        "company",
                        Some("branch"),
                        None,
                        "assignment-legal-a",
                        "holding_owner",
                        &["records.read", "legal.hold"],
                    ),
                    "cand-a",
                )
                .await,
                "COMPANY_HR_SCOPE_REQUIRED",
                FailureKind::Forbidden,
            );
            denied_business(
                privacy(
                    &pool,
                    actor(
                        "recruiter",
                        "company",
                        None,
                        None,
                        "assignment-holding",
                        "people_manager",
                        &["records.read", "records.review"],
                    ),
                    "cand-a",
                )
                .await,
                "CANDIDATE_PRIVACY_FORBIDDEN",
                FailureKind::Forbidden,
            );
            denied_business(
                privacy(
                    &pool,
                    actor(
                        "legal-a",
                        "company",
                        None,
                        None,
                        "assignment-legal-a",
                        "holding_owner",
                        &[],
                    ),
                    "cand-a",
                )
                .await,
                "CANDIDATE_PRIVACY_FORBIDDEN",
                FailureKind::Forbidden,
            );
            denied_business(
                privacy(&pool, expired(legal_actor()), "cand-a").await,
                "WORK_CONTEXT_CHANGED",
                FailureKind::Conflict,
            );
            denied_business(
                privacy(
                    &pool,
                    actor(
                        "legal-revoked",
                        "company",
                        None,
                        None,
                        "assignment-legal-revoked",
                        "holding_owner",
                        &["records.read", "legal.hold"],
                    ),
                    "cand-a",
                )
                .await,
                "TALENT_ACCESS_CHANGED",
                FailureKind::Forbidden,
            );
            for (who, id) in [
                (legal_actor(), "cand-missing"),
                (legal_actor(), "cand-f"),
                (foreign_legal(), "cand-a"),
                (legal_actor(), ""),
            ] {
                denied_business(
                    privacy(&pool, who, id).await,
                    "CANDIDATE_NOT_FOUND",
                    FailureKind::NotFound,
                );
            }
            sqlx::raw_sql(
                "UPDATE talent_candidates SET retention_until='2028-01-01' WHERE id='cand-a'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let revised = privacy(&pool, legal_actor(), "cand-a").await.unwrap();
            assert_eq!(
                text(&revised["candidate"], "retentionUntil"),
                Some("2028-01-01")
            );
            assert_eq!(number(&revised["candidate"], "version"), Some(2));
            assert_eq!(revised["actions"], first["actions"]);
            assert_eq!(list_of(&revised, "history"), list_of(&first, "history"));
        })
    });
}
