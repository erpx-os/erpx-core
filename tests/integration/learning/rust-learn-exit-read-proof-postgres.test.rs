use erpx_learning_server::public::learning::{
    LearningActor, PgLearning, learning_detail, learning_workspace,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PoolLimits,
    TransactionOptions, connect_pool, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, HoldingId, RecordId, UserId,
};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

const NOW: i64 = 1_800_000_000_000;

fn denied(result: Result<Value, BusinessError>, code: &str, kind: FailureKind) {
    let error = result.unwrap_err();
    assert_eq!(error.code, code);
    assert_eq!(error.kind, kind);
}

fn business<T>(result: Result<T, PgTransactionError<BusinessError>>) -> Result<T, BusinessError> {
    match result {
        Ok(value) => Ok(value),
        Err(PgTransactionError::Business(error)) => Err(error),
        Err(other) => panic!("expected an owner business result, got {other:?}"),
    }
}

fn actor(
    user: &str,
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
    permissions: &[&str],
) -> LearningActor {
    LearningActor {
        user_id: UserId::new(user).unwrap(),
        holding_id: HoldingId::new("h001").unwrap(),
        company_id: CompanyId::new(company).unwrap(),
        branch_id: branch.map(|value| RecordId::new(value).unwrap()),
        department_id: department.map(|value| RecordId::new(value).unwrap()),
        assignment_id: AssignmentId::new(format!("assignment-{user}")).unwrap(),
        role: Some("employee".into()),
        authority_revision: Some(3),
        assignment_version: Some(1),
        permissions: permissions
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        modules: vec!["learning".into()],
        expires_at: NOW + 300_000,
    }
}

fn reviewer() -> LearningActor {
    actor(
        "reviewer",
        "company",
        None,
        None,
        &["records.read", "records.write", "records.review"],
    )
}

fn learner() -> LearningActor {
    actor(
        "learner",
        "company",
        None,
        None,
        &["records.read", "records.write"],
    )
}

fn foreign() -> LearningActor {
    actor(
        "foreign-reviewer",
        "foreign",
        None,
        None,
        &["records.read", "records.write", "records.review"],
    )
}

fn scoped(mut who: LearningActor, branch: &str, department: &str) -> LearningActor {
    who.branch_id = Some(RecordId::new(branch).unwrap());
    who.department_id = Some(RecordId::new(department).unwrap());
    who
}

fn expired(mut who: LearningActor) -> LearningActor {
    who.expires_at = NOW;
    who
}

fn no_module(mut who: LearningActor) -> LearningActor {
    who.modules = vec!["finance".into()];
    who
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
         ('company','learner','local:learner','active','local',1),\
         ('company','peer','local:peer','active','local',1),\
         ('company','reviewer','local:reviewer','active','local',1),\
         ('company','author','local:author','active','local',1),\
         ('foreign','foreign-reviewer','local:foreign-reviewer','active','local',1);\
         INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at) VALUES \
         ('person-learner','learner','company','Learner','TH','active','fixture',0,0),\
         ('person-peer','peer','company','Peer Learner','TH','active','fixture',0,0),\
         ('person-ineligible','ineligible','company','Ineligible Worker','TH','active','fixture',0,0),\
         ('person-outside','outside','company','Outside Worker','TH','active','fixture',0,0),\
         ('person-reviewer','reviewer','company','Reviewer','TH','active','fixture',0,0),\
         ('person-author','author','company','Author','TH','active','fixture',0,0),\
         ('person-foreign','foreign-reviewer','foreign','Foreign Reviewer','TH','active','fixture',0,0);\
         INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) VALUES \
         ('engagement-learner','person-learner','company','branch','department','employee','salaried','active','2020-01-01','Learner','THB','fixture',0,0),\
         ('engagement-peer','person-peer','company','branch','other-department','employee','salaried','active','2020-01-01','Peer','THB','fixture',0,0),\
         ('engagement-ineligible','person-ineligible','company','branch','department','employee','salaried','active','2020-01-01','Worker','THB','fixture',0,0),\
         ('engagement-outside','person-outside','company','other-branch','outside','employee','salaried','active','2020-01-01','Outside','THB','fixture',0,0),\
         ('engagement-reviewer','person-reviewer','company','branch','department','employee','salaried','active','2020-01-01','Reviewer','THB','fixture',0,0),\
         ('engagement-author','person-author','company','branch','department','employee','salaried','active','2020-01-01','Author','THB','fixture',0,0),\
         ('engagement-foreign','person-foreign','foreign','branch','department','employee','salaried','active','2020-01-01','Reviewer','THB','fixture',0,0);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,scope_kind,parent_id,source) VALUES \
         ('assignment-learner','learner','employee','[\"learning\"]','company',NULL,0,9000000000000,'holding',NULL,'manual'),\
         ('assignment-peer','peer','employee','[\"learning\"]','company',NULL,0,9000000000000,'holding',NULL,'manual'),\
         ('assignment-reviewer','reviewer','employee','[\"learning\"]','company',NULL,0,9000000000000,'holding',NULL,'manual'),\
         ('assignment-author','author','employee','[\"learning\"]','company',NULL,0,9000000000000,'holding',NULL,'manual'),\
         ('assignment-foreign-reviewer','foreign-reviewer','employee','[\"learning\"]','foreign',NULL,0,9000000000000,'holding',NULL,'manual');\
         INSERT INTO learning_courses(id,company_id,title,description,provider,duration_minutes,required_for,status,created_by,reviewed_by,reviewed_at,version,created_at,updated_at) VALUES \
         ('course-required','company','Safe equipment operation','Practical operating and emergency-stop procedure.','Internal academy',90,'equipment_operator','published','author','reviewer',1799999990000,2,1799999700000,1799999990000),\
         ('course-plain','company','General Company induction','General Company induction and policy review.','Internal academy',45,NULL,'published','author','reviewer',1799999980000,2,1799999700000,1799999980000),\
         ('course-draft','company','Draft course','Draft course awaiting independent review.','Internal academy',30,NULL,'draft','author',NULL,NULL,1,1799999700000,1799999970000),\
         ('course-foreign','foreign','Foreign course','Foreign ineligible course description.','Foreign academy',30,NULL,'published','foreign-author','foreign-reviewer',1799999990000,2,1799999700000,1799999990000);\
         INSERT INTO learning_assignments(id,company_id,branch_id,department_id,course_id,course_version,learner_id,due_date,status,attendance,score_bps,result_evidence,completion_reason,created_by,version,created_at,updated_at) VALUES \
         ('asg-learner','company','branch','department','course-required',2,'learner','2026-11-30','completed','attended',9500,'Provider result SIM-9500','Course and assessment completed','reviewer',3,1799999700000,1799999990000),\
         ('asg-peer','company','branch','other-department','course-plain',2,'peer','2026-11-30','assigned',NULL,NULL,NULL,NULL,'reviewer',1,1799999700000,1799999980000),\
         ('asg-other','company','other-branch','outside','course-required',2,'outside','2026-11-30','assigned',NULL,NULL,NULL,NULL,'reviewer',1,1799999700000,1799999970000),\
         ('asg-foreign','foreign','branch','department','course-foreign',2,'foreign-reviewer','2026-11-30','assigned',NULL,NULL,NULL,NULL,'foreign-reviewer',1,1799999700000,1799999990000);\
         INSERT INTO learning_assignment_events(id,assignment_id,version,action,actor_id,reason,status,created_at) VALUES \
         ('event-learner-1','asg-learner',1,'create','reviewer','Required before operating production equipment','assigned',1799999800000),\
         ('event-learner-2','asg-learner',2,'start','learner','Learner opened the assigned course','in_progress',1799999900000),\
         ('event-learner-3','asg-learner',3,'complete','learner','Course and assessment completed','completed',1799999990000),\
         ('event-peer-1','asg-peer',1,'create','reviewer','Required induction for peer learner','assigned',1799999800000);\
         INSERT INTO learning_eligibility_handoffs(id,assignment_id,company_id,person_id,eligibility_code,source_assignment_version,status,created_at) VALUES \
         ('handoff-1','asg-learner','company','person-learner','ELIG-1',3,'open',1799999990000);\
         INSERT INTO learning_certificates(id,handoff_id,company_id,person_id,assignment_id,source_assignment_version,eligibility_code,valid_from,expires_on,completion_kind,evidence_ref,issued_by,created_at) VALUES \
         ('certificate-1','handoff-1','company','person-learner','asg-learner',3,'ELIG-1','2026-11-04','2028-11-04','completed','Provider result SIM-9500','reviewer',1799999990000);",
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
        assert!(
            matches!(admin_options.get_port(), 5432 | 49152),
            "only the shared or ERPX macOS development PostgreSQL port is authorized"
        );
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
        let name = format!("erpx_dev_rust_learnexit_{token}");
        let lease = format!("erpx-rust-learn-exit-test:{token}");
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

async fn run_workspace(
    pool: &DatabasePool,
    who: LearningActor,
    personal: bool,
) -> Result<Value, BusinessError> {
    business(
        PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let who = who.clone();
                Box::pin(async move {
                    let mut repository = PgLearning::new(connection);
                    learning_workspace(&mut repository, &who, personal, NOW).await
                })
            })
            .await,
    )
}

async fn run_detail(
    pool: &DatabasePool,
    who: LearningActor,
    id: &str,
) -> Result<Value, BusinessError> {
    let id = id.to_owned();
    business(
        PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let who = who.clone();
                let id = id.clone();
                Box::pin(async move {
                    let mut repository = PgLearning::new(connection);
                    learning_detail(&mut repository, &who, &id, NOW).await
                })
            })
            .await,
    )
}

fn ids(value: &Value, key: &str) -> Vec<String> {
    value[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn workspace_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            seed(&pool).await;
            let first = run_workspace(&pool, reviewer(), false).await.unwrap();
            assert_eq!(
                ids(&first, "courses"),
                ["course-required", "course-plain", "course-draft"]
            );
            let lead = &first["courses"][0];
            assert_eq!(lead["title"], "Safe equipment operation");
            assert_eq!(lead["provider"], "Internal academy");
            assert_eq!(lead["duration_minutes"], 90);
            assert_eq!(lead["required_for"], "equipment_operator");
            assert_eq!(lead["status"], "published");
            assert_eq!(lead["version"], 2);
            assert_eq!(first["courses"][2]["status"], "draft");
            assert_eq!(
                ids(&first, "assignments"),
                ["asg-learner", "asg-peer", "asg-other"]
            );
            assert_eq!(first["assignments"][0]["learner_name"], "Learner");
            assert_eq!(first["assignments"][0]["learner_eligible"], 1);
            assert_eq!(
                first["assignments"][0]["course_title"],
                "Safe equipment operation"
            );
            assert_eq!(first["assignments"][2]["learner_name"], "Outside Worker");
            assert_eq!(first["assignments"][2]["learner_eligible"], 0);
            assert_eq!(
                ids(&first, "people"),
                [
                    "author",
                    "ineligible",
                    "learner",
                    "outside",
                    "peer",
                    "reviewer"
                ]
            );
            assert_eq!(first["canWrite"], true);
            assert_eq!(first["canReview"], true);
            assert_eq!(first["actorId"], "reviewer");
            assert!(!first.as_object().unwrap().contains_key("purchases"));
            let personal_learner = run_workspace(&pool, learner(), true).await.unwrap();
            assert_eq!(ids(&personal_learner, "assignments"), ["asg-learner"]);
            let personal_reviewer = run_workspace(&pool, reviewer(), true).await.unwrap();
            assert!(
                personal_reviewer["assignments"]
                    .as_array()
                    .unwrap()
                    .is_empty()
            );
            let dept = scoped(reviewer(), "branch", "department");
            let scoped_workspace = run_workspace(&pool, dept, false).await.unwrap();
            assert_eq!(ids(&scoped_workspace, "assignments"), ["asg-learner"]);
            assert_eq!(
                ids(&scoped_workspace, "people"),
                ["author", "ineligible", "learner", "reviewer"]
            );
            let foreign_workspace = run_workspace(&pool, foreign(), false).await.unwrap();
            assert_eq!(ids(&foreign_workspace, "courses"), ["course-foreign"]);
            assert_eq!(ids(&foreign_workspace, "assignments"), ["asg-foreign"]);
            assert_eq!(ids(&foreign_workspace, "people"), ["foreign-reviewer"]);
            let ghost = actor("ghost", "ghost", None, None, &["records.read"]);
            let ghost_workspace = run_workspace(&pool, ghost, false).await.unwrap();
            assert!(ghost_workspace["courses"].as_array().unwrap().is_empty());
            assert!(
                ghost_workspace["assignments"]
                    .as_array()
                    .unwrap()
                    .is_empty()
            );
            assert!(ghost_workspace["people"].as_array().unwrap().is_empty());
            denied(
                run_workspace(
                    &pool,
                    actor("reviewer", "company", None, None, &["records.write"]),
                    false,
                )
                .await,
                "LEARNING_PERMISSION_REQUIRED",
                FailureKind::Forbidden,
            );
            denied(
                run_workspace(&pool, no_module(reviewer()), false).await,
                "MODULE_FORBIDDEN",
                FailureKind::Forbidden,
            );
            denied(
                run_workspace(&pool, expired(reviewer()), false).await,
                "WORK_CONTEXT_CHANGED",
                FailureKind::Conflict,
            );
            let second = run_workspace(&pool, reviewer(), false).await.unwrap();
            assert_eq!(second, first);
            sqlx::query(
                "UPDATE learning_courses SET title='General induction renamed',updated_at=1799999995000 WHERE id='course-plain'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let reread = run_workspace(&pool, reviewer(), false).await.unwrap();
            assert_eq!(reread["courses"][0]["id"], "course-plain");
            assert_eq!(reread["courses"][0]["title"], "General induction renamed");
            assert_eq!(reread["courses"][0]["version"], 2);
            let mut expected_assignments = first["assignments"].clone();
            expected_assignments[1]["course_title"] =
                Value::String("General induction renamed".to_owned());
            assert_eq!(reread["assignments"], expected_assignments);
            assert_eq!(reread["people"], first["people"]);
        })
    });
}

#[test]
fn detail_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            seed(&pool).await;
            let first = run_detail(&pool, learner(), "asg-learner").await.unwrap();
            let assignment = &first["assignment"];
            assert_eq!(assignment["id"], "asg-learner");
            assert_eq!(assignment["course_id"], "course-required");
            assert_eq!(assignment["course_title"], "Safe equipment operation");
            assert_eq!(assignment["learner_id"], "learner");
            assert_eq!(assignment["learner_name"], "Learner");
            assert_eq!(assignment["learner_eligible"], 1);
            assert_eq!(assignment["status"], "completed");
            assert_eq!(assignment["attendance"], "attended");
            assert_eq!(assignment["score_bps"], 9500);
            assert_eq!(assignment["version"], 3);
            let history = first["history"].as_array().unwrap();
            assert_eq!(history.len(), 3);
            let actions: Vec<&str> = history
                .iter()
                .map(|row| row["action"].as_str().unwrap())
                .collect();
            assert_eq!(actions, ["create", "start", "complete"]);
            let versions: Vec<i64> = history
                .iter()
                .map(|row| row["version"].as_i64().unwrap())
                .collect();
            assert_eq!(versions, [1, 2, 3]);
            assert_eq!(history[2]["status"], "completed");
            assert_eq!(first["handoff"]["id"], "handoff-1");
            assert_eq!(first["handoff"]["eligibility_code"], "ELIG-1");
            assert_eq!(first["handoff"]["person_id"], "person-learner");
            assert_eq!(first["handoff"]["source_assignment_version"], 3);
            assert_eq!(first["certificate"]["id"], "certificate-1");
            assert_eq!(first["certificate"]["handoff_id"], "handoff-1");
            assert_eq!(first["certificate"]["eligibility_code"], "ELIG-1");
            assert_eq!(first["certificate"]["valid_from"], "2026-11-04");
            assert_eq!(first["certificate"]["expires_on"], "2028-11-04");
            assert_eq!(first["certificate"]["completion_kind"], "completed");
            assert!(first["certificate"]["revocation_id"].is_null());
            assert!(first["benefitContinuation"].is_null());
            assert_eq!(
                ids(&first, "courses"),
                ["course-required", "course-plain", "course-draft"]
            );
            let peer = run_detail(&pool, reviewer(), "asg-peer").await.unwrap();
            assert_eq!(peer["assignment"]["id"], "asg-peer");
            assert_eq!(peer["assignment"]["learner_name"], "Peer Learner");
            assert_eq!(peer["history"].as_array().unwrap().len(), 1);
            assert!(peer["handoff"].is_null());
            assert!(peer["certificate"].is_null());
            denied(
                run_detail(
                    &pool,
                    actor("learner", "company", None, None, &["records.write"]),
                    "asg-learner",
                )
                .await,
                "LEARNING_PERMISSION_REQUIRED",
                FailureKind::Forbidden,
            );
            denied(
                run_detail(&pool, no_module(learner()), "asg-learner").await,
                "MODULE_FORBIDDEN",
                FailureKind::Forbidden,
            );
            denied(
                run_detail(&pool, expired(learner()), "asg-learner").await,
                "WORK_CONTEXT_CHANGED",
                FailureKind::Conflict,
            );
            for missing in ["asg-missing", ""] {
                denied(
                    run_detail(&pool, reviewer(), missing).await,
                    "LEARNING_ASSIGNMENT_NOT_FOUND",
                    FailureKind::NotFound,
                );
            }
            denied(
                run_detail(&pool, reviewer(), "asg-foreign").await,
                "LEARNING_ASSIGNMENT_NOT_FOUND",
                FailureKind::NotFound,
            );
            denied(
                run_detail(&pool, foreign(), "asg-learner").await,
                "LEARNING_ASSIGNMENT_NOT_FOUND",
                FailureKind::NotFound,
            );
            denied(
                run_detail(
                    &pool,
                    scoped(reviewer(), "branch", "department"),
                    "asg-other",
                )
                .await,
                "LEARNING_ASSIGNMENT_NOT_FOUND",
                FailureKind::NotFound,
            );
            let second = run_detail(&pool, learner(), "asg-learner").await.unwrap();
            assert_eq!(second, first);
            sqlx::query(
                "UPDATE learning_assignments SET result_evidence='Exit proof evidence',score_bps=9100 WHERE id='asg-learner'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let reread = run_detail(&pool, learner(), "asg-learner").await.unwrap();
            assert_eq!(
                reread["assignment"]["result_evidence"],
                "Exit proof evidence"
            );
            assert_eq!(reread["assignment"]["score_bps"], 9100);
            assert_eq!(reread["assignment"]["version"], 3);
            assert_eq!(reread["history"], first["history"]);
            assert_eq!(reread["certificate"], first["certificate"]);
            let event_error = sqlx::query(
                "UPDATE learning_assignment_events SET reason='tampered' WHERE id='event-learner-1'",
            )
            .execute(pool.raw())
            .await
            .unwrap_err();
            assert_eq!(
                event_error
                    .as_database_error()
                    .and_then(|e| e.code())
                    .as_deref(),
                Some("23514")
            );
        })
    });
}
