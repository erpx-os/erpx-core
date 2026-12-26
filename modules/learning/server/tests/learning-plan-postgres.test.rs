use erpx_learning_server::public::learning_http::{
    LearningPlanExecutePort, LearningPlanExecuteRequest,
};
use erpx_learning_server::public::learning_plan_execute::{
    PgLearningPlanExecutor, execute_plan_statement, execute_scope_statement,
};
use erpx_learning_server::public::native_plan_sql::{
    LEARNING_GUARD_SENSITIVE_ATTACHMENT_ASSIGNMENT_VERSION,
    LEARNING_GUARD_SENSITIVE_ATTACHMENT_COURSE_VERSION,
    LEARNING_LOCK_PEOPLE_EVALUATION_SOURCES,
    LEARNING_WR_SENSITIVE_ATTACHMENT_ASSIGNMENT_VERSION,
    LEARNING_WR_SENSITIVE_ATTACHMENT_COURSE_VERSION,
};
use erpx_learning_server::public::record_scope::{
    LearningRecordScopeActor, LearningSourceScopeSurface, learning_source_read_scope_for_surface,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PoolLimits, connect_pool, load_migrations,
    migrate_database,
};
use erpx_platform_shared_server::public::FailureKind;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::future::Future;
use std::str::FromStr;
use std::time::Duration;

async fn with_database<F, Fut>(test: F)
where
    F: FnOnce(DatabasePool) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    let admin_url = std::env::var("ERPX_TEST_ADMIN_URL")
        .expect("ERPX_TEST_ADMIN_URL required for isolated native Postgres tests");
    let admin_options = PgConnectOptions::from_str(&admin_url).expect("invalid test admin URL");
    assert!(
        ["127.0.0.1", "host.docker.internal"].contains(&admin_options.get_host()),
        "test admin must be local"
    );
    assert_eq!(admin_options.get_port(), 5432);
    assert_eq!(admin_options.get_database(), Some("postgres"));
    assert_eq!(admin_options.get_username(), "erpx_test_admin");
    let mut admin =
        PgConnection::connect_with(&admin_options).await.expect("test administrator unavailable");
    let role = sqlx::query(
        "SELECT current_user::text AS role,rolsuper,rolcreatedb,rolcreaterole FROM pg_roles WHERE rolname=current_user",
    )
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert_eq!(role.get::<String, _>("role"), "erpx_test_admin");
    assert!(!role.get::<bool, _>("rolsuper"));
    assert!(role.get::<bool, _>("rolcreatedb"));
    assert!(!role.get::<bool, _>("rolcreaterole"));
    let token = uuid::Uuid::new_v4().simple().to_string();
    let name = format!("erpx_dev_rust_{token}");
    let lease = format!("erpx-rust-test:{token}");
    sqlx::raw_sql(AssertSqlSafe(format!(
        "CREATE DATABASE \"{name}\" TEMPLATE template0"
    )))
    .execute(&mut admin)
    .await
    .unwrap();
    let setup = async {
        sqlx::raw_sql(AssertSqlSafe(format!(
            "REVOKE CONNECT ON DATABASE \"{name}\" FROM PUBLIC; COMMENT ON DATABASE \"{name}\" IS '{lease}'"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let config = DatabaseConfig::from_options(admin_options.clone().database(&name)).unwrap();
        connect_pool(
            &config,
            PoolLimits {
                max_connections: 4,
                acquire_timeout: Duration::from_secs(5),
            },
        )
        .await
        .unwrap()
    }
    .await;
    let test_pool = setup.clone();
    let result = tokio::spawn(async move { test(test_pool).await }).await;
    setup.close().await;
    let ownership = sqlx::query(
        "SELECT pg_get_userbyid(datdba)::text owner,shobj_description(oid,'pg_database') lease FROM pg_database WHERE datname=$1",
    )
    .bind(&name)
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert!(name.starts_with("erpx_dev_rust_"));
    assert_eq!(ownership.get::<String, _>("owner"), "erpx_test_admin");
    assert_eq!(
        ownership.get::<String, _>("lease"),
        lease,
        "refusing to drop a database without our exact lease"
    );
    for attempt in 0..30 {
        match sqlx::raw_sql(AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
            .execute(&mut admin)
            .await
        {
            Ok(_) => break,
            Err(error)
                if error.as_database_error().and_then(|e| e.code()).as_deref() == Some("55006")
                    && attempt < 29 =>
            {
                tokio::time::sleep(Duration::from_millis(100)).await
            }
            Err(error) => panic!(
                "owned test database cleanup failed (SQLSTATE {:?})",
                error.as_database_error().and_then(|e| e.code())
            ),
        }
    }
    if let Err(error) = result {
        if error.is_panic() {
            std::panic::resume_unwind(error.into_panic());
        }
        panic!("native database test was cancelled");
    }
}

async fn setup(pool: &DatabasePool) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite).await.unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files).await.unwrap();
    sqlx::raw_sql(concat!(
        "INSERT INTO learning_courses(id,company_id,title,description,provider,duration_minutes,required_for,status,created_by,reviewed_by,reviewed_at,version,created_at,updated_at) VALUES ",
        "('course-1','company','Safe equipment operation','Practical procedure.','Internal academy',90,'equipment_operator','published','author','reviewer',1700000000000,3,1700000000000,1700000000000),",
        "('course-foreign','foreign','Foreign course','Foreign procedure.','Foreign academy',30,NULL,'published','foreign-author','foreign-reviewer',1700000000000,3,1700000000000,1700000000000);",
        "INSERT INTO learning_assignments(id,company_id,branch_id,department_id,course_id,course_version,learner_id,due_date,status,created_by,version,created_at,updated_at) VALUES ",
        "('assignment-1','company','branch-1','department-1','course-1',3,'person-learner','2027-01-01','assigned','author',5,1700000000000,1700000000000);",
        "INSERT INTO workspace_records(module_id,id,section_id,title,description,status,fields_json,company_id,created_by,updated_by,created_at,updated_at) VALUES ",
        "('learning','course-1','learning','Safe equipment operation','','approved','{}','company','author','author',1700000000000,1700000000000),",
        "('finance','record-1','finance','Finance record','','approved','{}','company','author','author',1700000000000,1700000000000);",
        "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) VALUES ",
        "('notif-learning','company','learner','learning_course','course-1',3,'Learning assigned',1700000000000),",
        "('notif-other','company','learner','note','record-1',1,'Other',1700000000000);"
    ))
    .execute(pool.raw())
    .await
    .unwrap();
}

fn denied_actor() -> LearningRecordScopeActor {
    LearningRecordScopeActor {
        company_id: "company".to_string(),
        branch_id: Some("branch-1".to_string()),
        department_id: None,
        assignment_id: "assignment-1".to_string(),
        user_id: "learner".to_string(),
        role: "employee".to_string(),
        permissions: Vec::new(),
        modules: vec!["learning".to_string()],
        history_courses: false,
        history_assignments: false,
        history_results: false,
        history_certificates: false,
        scheduled: "TRUE".to_string(),
    }
}

fn scope_values(surface: LearningSourceScopeSurface) -> (String, Vec<Value>) {
    let (sql, binds) = learning_source_read_scope_for_surface(&denied_actor(), surface);
    let values = binds
        .iter()
        .map(|bind| match bind {
            Some(text) => json!(text),
            None => Value::Null,
        })
        .collect();
    (sql, values)
}

fn ids(rows: &Value) -> Vec<String> {
    rows.as_array()
        .expect("rows array")
        .iter()
        .map(|row| row["id"].as_str().expect("id").to_string())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn plan_lock_guard_write_and_scope_execute_against_postgres() {
    with_database(|pool| async move {
        setup(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();

        let locked = execute_plan_statement(
            &mut connection,
            LEARNING_LOCK_PEOPLE_EVALUATION_SOURCES,
            &[],
        )
        .await
        .unwrap();
        assert_eq!(locked, json!([{"locked": true}]));

        let headers = HeaderMap::new();
        let executor = PgLearningPlanExecutor::new(pool.clone());
        let locked = executor
            .execute_plan(LearningPlanExecuteRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                kind: LEARNING_LOCK_PEOPLE_EVALUATION_SOURCES,
                values: &[],
            })
            .await
            .unwrap();
        assert_eq!(locked, json!([{"locked": true}]));

        let allowed = execute_plan_statement(
            &mut connection,
            LEARNING_GUARD_SENSITIVE_ATTACHMENT_COURSE_VERSION,
            &[json!("course-1"), json!("company"), json!(3)],
        )
        .await
        .unwrap();
        assert_eq!(allowed, json!([{"allowed": true}]));

        let foreign = execute_plan_statement(
            &mut connection,
            LEARNING_GUARD_SENSITIVE_ATTACHMENT_COURSE_VERSION,
            &[json!("course-1"), json!("foreign"), json!(3)],
        )
        .await
        .unwrap();
        assert_eq!(foreign, json!([{"allowed": false}]));

        let stale = execute_plan_statement(
            &mut connection,
            LEARNING_GUARD_SENSITIVE_ATTACHMENT_ASSIGNMENT_VERSION,
            &[json!("assignment-1"), json!("company"), json!(4)],
        )
        .await
        .unwrap();
        assert_eq!(stale, json!([{"allowed": false}]));

        let written = execute_plan_statement(
            &mut connection,
            LEARNING_WR_SENSITIVE_ATTACHMENT_COURSE_VERSION,
            &[json!(1_800_000_000_000_i64), json!("course-1"), json!(3)],
        )
        .await
        .unwrap();
        assert_eq!(written, json!([{"affected": 1}]));
        let row = sqlx::query(
            "SELECT version,updated_at FROM learning_courses WHERE id='course-1'",
        )
        .fetch_one(&mut *connection)
        .await
        .unwrap();
        assert_eq!(row.get::<i64, _>("version"), 4);
        assert_eq!(row.get::<i64, _>("updated_at"), 1_800_000_000_000);

        let replay = execute_plan_statement(
            &mut connection,
            LEARNING_WR_SENSITIVE_ATTACHMENT_COURSE_VERSION,
            &[json!(1_800_000_000_001_i64), json!("course-1"), json!(3)],
        )
        .await
        .unwrap_err();
        assert_eq!(replay.kind, FailureKind::NotFound);
        assert_eq!(replay.code, "NOT_FOUND");
        let row = sqlx::query("SELECT version FROM learning_courses WHERE id='course-1'")
            .fetch_one(&mut *connection)
            .await
            .unwrap();
        assert_eq!(row.get::<i64, _>("version"), 4);

        let missing = execute_plan_statement(
            &mut connection,
            LEARNING_WR_SENSITIVE_ATTACHMENT_ASSIGNMENT_VERSION,
            &[json!(1_800_000_000_002_i64), json!("assignment-missing"), json!(5)],
        )
        .await
        .unwrap_err();
        assert_eq!(missing.code, "NOT_FOUND");

        let assigned = execute_plan_statement(
            &mut connection,
            LEARNING_WR_SENSITIVE_ATTACHMENT_ASSIGNMENT_VERSION,
            &[json!(1_800_000_000_003_i64), json!("assignment-1"), json!(5)],
        )
        .await
        .unwrap();
        assert_eq!(assigned, json!([{"affected": 1}]));

        let (sql, values) = scope_values(LearningSourceScopeSurface::Records);
        let rows = execute_scope_statement(&mut connection, "records", &sql, &values)
            .await
            .unwrap();
        assert_eq!(ids(&rows), ["record-1"]);

        let (sql, values) = scope_values(LearningSourceScopeSurface::Staff);
        let rows = execute_scope_statement(&mut connection, "staff", &sql, &values)
            .await
            .unwrap();
        assert_eq!(ids(&rows), ["record-1"]);

        let (sql, values) = scope_values(LearningSourceScopeSurface::Inbox);
        let rows = execute_scope_statement(&mut connection, "inbox", &sql, &values)
            .await
            .unwrap();
        assert_eq!(ids(&rows), ["record-1"]);
    })
    .await;
}
