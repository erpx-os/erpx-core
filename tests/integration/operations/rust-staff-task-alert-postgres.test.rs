//! Native `staff_task_alert_worker::run_once` over leased PostgreSQL.
//! Ports the alert cases from `staff-task-alerts.test.ts` (direct SQL seeds
//! replace the TS `expenseFixture`/`saveTask` path). Purchase-scope and
//! deferred-recheck cases are `#[ignore]`d: the composition worker's
//! `AlertSources` implements only the Operations rollout gate and project
//! owner lookup, not the TS `work-task-alert-purchases` scopes or the
//! `PROJECT_ALERT_*`/`WORK_ALERT_*` deferred rechecks, so those assertions
//! encode the TS contract until that worker lane lands. Unignore them
//! together; do not delete the TS fixture while they stay ignored.
//! Register as a `[[test]]` target in `platform/composition/Cargo.toml`
//! (`autotests = false` there), beside the other composition PG suites.
#![allow(dead_code)]
#[path = "../../support/operations/rust-operations-database.rs"]
mod fixture;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::ConnectOptions;
use std::str::FromStr;

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}
fn key() -> String {
    uuid::Uuid::new_v4().to_string()
}
fn hex() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

async fn migrate(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let migrations = load_migrations(&root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
}

fn workspace_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// Child `staff_task_alert_worker_fixture` example binary, mirroring
/// `tests/support/operations/staff-task-alert-fixture.ts`.
fn worker_fixture() -> std::path::PathBuf {
    let target = match std::env::var_os("CARGO_TARGET_DIR") {
        Some(value) if std::path::Path::new(&value).is_absolute() => {
            std::path::PathBuf::from(value)
        }
        Some(value) => workspace_root().join(value),
        None => workspace_root().join("target"),
    };
    target.join("debug/examples/staff_task_alert_worker_fixture")
}

/// Builds the fixture example when `cargo test` did not already produce
/// it (mirrors `ensureBuilt` in the TS fixture); cargo's build lock
/// serializes concurrent sweeps that race the first build.
async fn ensure_worker_built(binary: &std::path::Path) {
    if !binary.exists() {
        let _ = tokio::process::Command::new("cargo")
            .args([
                "build",
                "--locked",
                "-p",
                "erpx-platform-composition",
                "--example",
                "staff_task_alert_worker_fixture",
            ])
            .current_dir(workspace_root())
            .output()
            .await;
    }
}

/// One `run_once` sweep in the child fixture process: `NODE_ENV` and the
/// package-enforcement vars are process-global, so they reach the worker
/// through the child's environment instead of mutating this process's
/// environment (the workspace forbids `unsafe_code`, and `set_var` is
/// unsafe in edition 2024). No lock is held across the child wait, so
/// sweeps stay `Send` and may run concurrently.
async fn sweep_env(
    pool: &DatabasePool,
    now: i64,
    production: bool,
    extra: &[(&str, &str)],
) -> Result<(u64, u64), BusinessError> {
    let unavailable = || {
        BusinessError::new(
            FailureKind::Unavailable,
            "STAFF_TASK_ALERTS_UNAVAILABLE",
            "The scheduled Staff Work alert sweep is unavailable.",
        )
    };
    let database: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(pool.raw())
        .await
        .unwrap();
    let url = sqlx::postgres::PgConnectOptions::from_str(
        &std::env::var("ERPX_TEST_ADMIN_URL")
            .expect("ERPX_TEST_ADMIN_URL required for isolated native Postgres tests"),
    )
    .expect("invalid test admin URL")
    .database(&database)
    .to_url_lossy()
    .to_string();
    let binary = worker_fixture();
    ensure_worker_built(&binary).await;
    let mut command = tokio::process::Command::new(&binary);
    command
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("ERPX_STAFF_TASK_ALERT_DATABASE_URL", &url)
        .env("ERPX_STAFF_TASK_ALERT_NOW", now.to_string())
        .stdin(std::process::Stdio::null());
    if production {
        command.env("NODE_ENV", "production");
    }
    for (name, value) in extra {
        command.env(name, value);
    }
    let output = command.output().await.map_err(|_| unavailable())?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let shaped = stderr
            .trim()
            .lines()
            .last()
            .and_then(|line| serde_json::from_str::<serde_json::Value>(line).ok());
        if let Some(shaped) = shaped {
            let code = shaped.get("code").and_then(|value| value.as_str());
            let message = shaped.get("message").and_then(|value| value.as_str());
            if let (Some(code), Some(message)) = (code, message) {
                // `BusinessError` fields are `&'static str`; leak the
                // child's exact strings (error paths only).
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    Box::leak(code.to_owned().into_boxed_str()),
                    Box::leak(message.to_owned().into_boxed_str()),
                ));
            }
        }
        return Err(unavailable());
    }
    let shaped: serde_json::Value =
        serde_json::from_slice(&output.stdout).map_err(|_| unavailable())?;
    Ok((
        shaped.get("dueSoon").and_then(|value| value.as_u64()).unwrap_or(0),
        shaped
            .get("overdue")
            .and_then(|value| value.as_u64())
            .unwrap_or(0),
    ))
}
async fn sweep(pool: &DatabasePool, now: i64) -> Result<(u64, u64), BusinessError> {
    sweep_env(pool, now, false, &[]).await
}

struct CreateTaskInput<'a> {
    company: &'a str,
    id: &'a str,
    due_at: Option<i64>,
    creator: &'a str,
    assignee: &'a str,
    project_id: Option<&'a str>,
    now: i64,
}

async fn create_task(pool: &DatabasePool, input: CreateTaskInput<'_>) {
    sqlx::query(
        "INSERT INTO staff_tasks(id,company_id,title,description,creator_user_id,\
         assignee_user_id,due_at,project_id,start_approvers_json,completion_approvers_json,\
         state,version,created_at,updated_at) VALUES($1,$2,'Review receiving exception','',\
         $3,$4,$5,$6,'[]','[]','ready',1,$7,$7)",
    )
    .bind(input.id)
    .bind(input.company)
    .bind(input.creator)
    .bind(input.assignee)
    .bind(input.due_at)
    .bind(input.project_id)
    .bind(input.now)
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn notices(
    pool: &DatabasePool,
    company: &str,
    task_id: &str,
) -> Vec<(String, String, String)> {
    sqlx::query_as(
        "SELECT user_id,record_type,message FROM staff_notifications \
         WHERE company_id=$1 AND record_id=$2 ORDER BY user_id,message",
    )
    .bind(company)
    .bind(task_id)
    .fetch_all(pool.raw())
    .await
    .unwrap()
}
async fn notice_count(pool: &DatabasePool, task_id: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM staff_notifications WHERE record_id=$1")
        .bind(task_id)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

/// Minimal membership seed mirroring `fixtures/expenses/company.ts` member():
/// holding-scope assignment plus active person/engagement.
async fn member(pool: &DatabasePool, company: &str, user: &str, role: &str) -> String {
    let assignment = format!("grant-{user}");
    sqlx::query(
        "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,\
         valid_until,scope_kind) VALUES($1,$2,$3,'[]',$4,0,9999999999999,'holding')",
    )
    .bind(&assignment)
    .bind(user)
    .bind(role)
    .bind(company)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,\
         created_at,updated_at) VALUES($1,$2,$3,$4,'TH','fixture',1,1)",
    )
    .bind(format!("person-{user}"))
    .bind(user)
    .bind(company)
    .bind(user)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,\
         status,start_date,job_title,currency,created_by,created_at,updated_at) VALUES\
         ($1,$2,$3,'employee','salaried','active','2020-01-01','Team','THB','fixture',1,1)",
    )
    .bind(format!("eng-{user}"))
    .bind(format!("person-{user}"))
    .bind(company)
    .execute(pool.raw())
    .await
    .unwrap();
    assignment
}

async fn grant(
    pool: &DatabasePool,
    company: &str,
    package: &str,
    state: &str,
    ends_at: Option<i64>,
    now: i64,
) {
    sqlx::query(
        "INSERT INTO company_package_grants(company_id,package_id,package_version,state,\
         starts_at,ends_at,version,reason,evidence,updated_at) VALUES($1,$2,1,$3,0,$4,1,\
         'Native queued task source','test:task-alerts',$5) ON CONFLICT(company_id,package_id) \
         DO UPDATE SET state=EXCLUDED.state,ends_at=EXCLUDED.ends_at,\
         version=company_package_grants.version+1,updated_at=EXCLUDED.updated_at",
    )
    .bind(company)
    .bind(package)
    .bind(state)
    .bind(ends_at)
    .bind(now)
    .execute(pool.raw())
    .await
    .unwrap();
}
async fn grant_packages(pool: &DatabasePool, company: &str) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT package_id FROM company_package_grants WHERE company_id=$1 ORDER BY package_id",
    )
    .bind(company)
    .fetch_all(pool.raw())
    .await
    .unwrap()
}

/// Deferred constraint trigger on the alert insert, as in the TS cases: the
/// mutation (or sleep) runs at commit/flush, after the notice is staged.
async fn deferred_trigger(pool: &DatabasePool, name: &str, body: &str, when: &str) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "CREATE SEQUENCE {name}_fired; \
         CREATE FUNCTION {name}() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN PERFORM nextval('{name}_fired'); {body}; RETURN NEW; END $$; \
         CREATE CONSTRAINT TRIGGER {name} AFTER INSERT ON staff_notifications \
         DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN ({when}) \
         EXECUTE FUNCTION {name}()"
    )))
    .execute(pool.raw())
    .await
    .unwrap();
}
async fn drop_trigger(pool: &DatabasePool, name: &str) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "DROP TRIGGER {name} ON staff_notifications; DROP FUNCTION {name}(); \
         DROP SEQUENCE {name}_fired"
    )))
    .execute(pool.raw())
    .await
    .unwrap();
}
async fn fired(pool: &DatabasePool, name: &str) -> bool {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT is_called FROM {name}_fired"
    )))
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

#[tokio::test]
async fn no_due_date_sends_no_alert() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let now = now_ms();
        let (company, id) = (format!("task-alert-{}", key()), format!("task-{}", key()));
        create_task(
            &pool,
            CreateTaskInput {
                company: &company,
                id: &id,
                due_at: None,
                creator: "user-creator",
                assignee: "user-assignee",
                project_id: None,
                now,
            },
        )
        .await;
        assert_eq!(sweep(&pool, now + 7 * 86_400_000).await.unwrap(), (0, 0));
        assert_eq!(notice_count(&pool, &id).await, 0);
    })
    .await;
}

#[tokio::test]
async fn due_soon_reminder_is_deduplicated_to_assignee() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let now = now_ms();
        let (company, id) = (format!("task-alert-{}", key()), format!("task-{}", key()));
        create_task(
            &pool,
            CreateTaskInput {
                company: &company,
                id: &id,
                due_at: Some(now + 3_600_000),
                creator: "user-creator",
                assignee: "user-assignee",
                project_id: None,
                now,
            },
        )
        .await;
        assert_eq!(sweep(&pool, now).await.unwrap(), (1, 0));
        assert_eq!(sweep(&pool, now + 1_800_000).await.unwrap(), (0, 0));
        assert_eq!(
            notices(&pool, &company, &id).await,
            vec![(
                "user-assignee".to_owned(),
                "staff_task_alert".to_owned(),
                "Task due within 24 hours: Review receiving exception.".to_owned()
            )]
        );
    })
    .await;
}

#[tokio::test]
async fn production_gate_holds_alerts_until_operations_rollout() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let now = now_ms();
        let (company, id) = (format!("task-alert-{}", key()), format!("task-{}", key()));
        create_task(
            &pool,
            CreateTaskInput {
                company: &company,
                id: &id,
                due_at: Some(now + 3_600_000),
                creator: "user-creator",
                assignee: "user-assignee",
                project_id: None,
                now,
            },
        )
        .await;
        assert_eq!(sweep_env(&pool, now, true, &[]).await.unwrap(), (0, 0));
        sqlx::query(
            "INSERT INTO company_feature_rollouts(company_id,module_id,rollout_state,version,\
             reason,changed_by,changed_at) VALUES($1,'operations','pilot',1,\
             'Test scheduled alerts','test',$2)",
        )
        .bind(&company)
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(sweep_env(&pool, now, true, &[]).await.unwrap(), (1, 0));
    })
    .await;
}

#[tokio::test]
async fn overdue_escalates_to_creator_delegate_and_project_owner_once() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let now = now_ms();
        let (company, id) = (format!("task-alert-{}", key()), format!("task-{}", key()));
        let project = format!("project-{}", key());
        create_task(
            &pool,
            CreateTaskInput {
                company: &company,
                id: &id,
                due_at: Some(now + 3_600_000),
                creator: "user-creator",
                assignee: "user-assignee",
                project_id: Some(&project),
                now,
            },
        )
        .await;
        sqlx::query(
            "INSERT INTO staff_projects(id,company_id,title,owner_user_id,created_at,updated_at) \
             VALUES($1,$2,'Receiving controls','user-owner',$3,$3)",
        )
        .bind(&project)
        .bind(&company)
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO staff_task_delegations(id,company_id,task_id,delegator_user_id,\
             delegate_user_id,starts_at,expires_at,reason,created_at,updated_at) VALUES\
             ($1,$2,$3,'user-creator','user-delegate',$4,$5,'Coverage',$6,$6)",
        )
        .bind(format!("delegation-{}", key()))
        .bind(&company)
        .bind(&id)
        .bind(now - 1000)
        .bind(now + 86_400_000)
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(sweep(&pool, now).await.unwrap(), (2, 0));
        assert_eq!(sweep(&pool, now + 7_200_000).await.unwrap(), (0, 4));
        assert_eq!(sweep(&pool, now + 10_800_000).await.unwrap(), (0, 0));
        let users: Vec<String> = notices(&pool, &company, &id)
            .await
            .into_iter()
            .map(|row| row.0)
            .collect();
        assert_eq!(
            users,
            vec![
                "user-assignee",
                "user-assignee",
                "user-creator",
                "user-delegate",
                "user-delegate",
                "user-owner"
            ]
        );
    })
    .await;
}

/// Expiring-grant phase of the TS work case (staff-task-alerts.test.ts:198):
/// a deferred sleep pushes wall time past `ends_at`, yet the queued notice
/// still delivers exactly once (existing delivery settles as draining).
#[tokio::test]
async fn expiring_work_grant_still_delivers_queued_alert_once() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let now = now_ms();
        let company = format!("task-alert-{}", key());
        let id = format!("task-{}", key());
        member(&pool, &company, "user-assignee", "employee").await;
        grant(&pool, &company, "work", "active", Some(now + 5000), now).await;
        create_task(
            &pool,
            CreateTaskInput {
                company: &company,
                id: &id,
                due_at: Some(now + 60_000),
                creator: "user-creator",
                assignee: "user-assignee",
                project_id: None,
                now,
            },
        )
        .await;
        let name = format!("work_alert_expiry_{}", hex());
        deferred_trigger(
            &pool,
            &name,
            "PERFORM pg_sleep(5.2)",
            &format!("NEW.record_id='{id}' AND NEW.user_id='user-assignee'"),
        )
        .await;
        assert_eq!(sweep(&pool, now).await.unwrap(), (1, 0));
        assert!(fired(&pool, &name).await);
        drop_trigger(&pool, &name).await;
        let ends_at: i64 = sqlx::query_scalar(
            "SELECT ends_at FROM company_package_grants WHERE company_id=$1 AND package_id='work'",
        )
        .bind(&company)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert!(ends_at < now_ms());
        assert_eq!(sweep(&pool, now).await.unwrap(), (0, 0));
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT user_id,record_id FROM staff_notifications \
             WHERE record_type='staff_task_alert' AND record_id=$1",
        )
        .bind(&id)
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(rows, vec![("user-assignee".to_owned(), id.clone())]);
    })
    .await;
}

struct ProjectFixture {
    company: String,
    owner: String,
    claimant: String,
    claimant_assignment: String,
    project: String,
    task: String,
}

/// TS `taskProjectFixture`: queued Project task owned by owner, assigned to
/// claimant, due in 60s.
async fn project_fixture(pool: &DatabasePool, now: i64) -> ProjectFixture {
    let company = format!("task-alert-{}", key());
    let owner = format!("user-owner-{company}");
    let claimant = format!("user-claimant-{company}");
    member(pool, &company, &owner, "holding_owner").await;
    let claimant_assignment = member(pool, &company, &claimant, "employee").await;
    let project = format!("project-{}", key());
    sqlx::query(
        "INSERT INTO staff_projects(id,company_id,title,owner_user_id,created_at,updated_at) \
         VALUES($1,$2,'Queued purchased Project owner',$3,$4,$4)",
    )
    .bind(&project)
    .bind(&company)
    .bind(&owner)
    .bind(now)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query("INSERT INTO staff_project_members(project_id,user_id,added_by,created_at) VALUES($1,$2,$3,$4)")
        .bind(&project)
        .bind(&claimant)
        .bind(&owner)
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
    let task = format!("task-{}", key());
    sqlx::query(
        "INSERT INTO staff_tasks(id,company_id,title,description,creator_user_id,\
         assignee_user_id,due_at,project_id,start_approvers_json,completion_approvers_json,\
         state,version,created_at,updated_at) VALUES($1,$2,'Actual queued Project delivery','',\
         $3,$4,$5,$6,'[]','[]','ready',1,$7,$7)",
    )
    .bind(&task)
    .bind(&company)
    .bind(&owner)
    .bind(&claimant)
    .bind(now + 60_000)
    .bind(&project)
    .bind(now)
    .execute(pool.raw())
    .await
    .unwrap();
    ProjectFixture {
        company,
        owner,
        claimant,
        claimant_assignment,
        project,
        task,
    }
}

const PROJECT_ENFORCED: &[(&str, &str)] = &[("ERPX_PROJECTS_PACKAGE_ENFORCEMENT", "enforced")];
const WORK_ENFORCED: &[(&str, &str)] = &[
    ("ERPX_APPS_PACKAGE_ENFORCEMENT", "enforced"),
    ("ERPX_PEOPLE_PACKAGE_ENFORCEMENT", "enforced"),
];

/// TS staff-task-alerts.test.ts:128 — unpurchased Project tasks are filtered
/// before the 500-row limit; ordinary Work keeps its original owner.
#[tokio::test]
#[ignore = "native worker lacks Projects purchase scope; see file header"]
async fn project_tasks_filter_before_limit_until_granted() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let now = now_ms();
        let f = project_fixture(&pool, now).await;
        sqlx::query(
            "INSERT INTO staff_tasks(id,company_id,branch_id,department_id,title,description,\
             creator_user_id,assignee_user_id,due_at,project_id,start_approvers_json,\
             completion_approvers_json,state,version,created_at,updated_at) \
             SELECT 'task-unlicensed-'||$1||'-'||n,company_id,branch_id,department_id,title,\
             description,creator_user_id,'not-current-recipient',$2,project_id,'[]','[]','ready',1,\
             created_at,updated_at FROM staff_tasks CROSS JOIN generate_series(1,501) n WHERE id=$3",
        )
        .bind(hex())
        .bind(now + 1000)
        .bind(&f.task)
        .execute(pool.raw())
        .await
        .unwrap();
        let ordinary_company = format!("task-alert-{}", key());
        let ordinary = format!("task-{}", key());
        create_task(&pool, CreateTaskInput { company: &ordinary_company, id: &ordinary, due_at: Some(now + 2000), creator: "user-creator", assignee: "user-assignee", project_id: None, now }).await;
        assert_eq!(sweep_env(&pool, now, false, PROJECT_ENFORCED).await.unwrap(), (1, 0));
        assert_eq!(notice_count(&pool, &ordinary).await, 1);
        let foreign: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM staff_notifications WHERE record_type='staff_task_alert' \
             AND company_id=$1 AND record_id<>$2",
        )
        .bind(&f.company)
        .bind(&ordinary)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(foreign, 0);
        grant(&pool, &f.company, "projects", "active", None, now).await;
        assert_eq!(sweep_env(&pool, now, false, PROJECT_ENFORCED).await.unwrap(), (1, 0));
        let claimant_rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT user_id,record_id FROM staff_notifications WHERE record_type='staff_task_alert' \
             AND record_id=$1 AND user_id=$2",
        )
        .bind(&f.task)
        .bind(&f.claimant)
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(claimant_rows.len(), 1);
        let company_rows: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM staff_notifications WHERE record_type='staff_task_alert' AND company_id=$1",
        )
        .bind(&f.company)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(company_rows, 1);
    })
    .await;
}

/// TS staff-task-alerts.test.ts:133 — draining Project tasks alert only
/// currently authorized source recipients (overdue goes to project owner).
#[tokio::test]
#[ignore = "native worker lacks Projects purchase scope; see file header"]
async fn draining_project_task_alerts_only_current_owner_after_revoke() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let now = now_ms();
        let f = project_fixture(&pool, now).await;
        grant(&pool, &f.company, "projects", "active", None, now).await;
        let enforced = [
            ("ERPX_PROJECTS_PACKAGE_ENFORCEMENT", "enforced"),
            ("ERPX_PEOPLE_PACKAGE_ENFORCEMENT", "enforced"),
        ];
        assert_eq!(
            sweep_env(&pool, now, false, &enforced).await.unwrap(),
            (1, 0)
        );
        grant(&pool, &f.company, "projects", "draining", None, now).await;
        sqlx::query("UPDATE assignments SET revoked_at=$1,version=version+1 WHERE id=$2")
            .bind(now)
            .bind(&f.claimant_assignment)
            .execute(pool.raw())
            .await
            .unwrap();
        assert_eq!(
            sweep_env(&pool, now + 120_000, false, &enforced)
                .await
                .unwrap(),
            (0, 1)
        );
        let overdue: Vec<String> = sqlx::query_scalar(
            "SELECT user_id FROM staff_notifications WHERE record_id=$1 \
             AND id LIKE 'staff-task-alert-overdue-%'",
        )
        .bind(&f.task)
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(overdue, vec![f.owner.clone()]);
        assert_eq!(
            sweep_env(&pool, now + 180_000, false, &enforced)
                .await
                .unwrap(),
            (0, 0)
        );
        assert_eq!(grant_packages(&pool, &f.company).await, vec!["projects"]);
    })
    .await;
}

/// TS staff-task-alerts.test.ts:136-142 — deferred source/authority/purchase
/// mutations roll back the whole sweep and reject with the TS codes.
#[tokio::test]
#[ignore = "native worker lacks deferred alert recheck; see file header"]
async fn project_deferred_changes_roll_back_and_reject() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let now = now_ms();
        let f = project_fixture(&pool, now).await;
        grant(&pool, &f.company, "projects", "active", None, now).await;
        let cases: [(&str, String, &str); 3] = [
            (
                "source",
                format!(
                    "UPDATE staff_tasks SET project_id=NULL WHERE id='{}'",
                    f.task
                ),
                "PROJECT_ALERT_SOURCE_CHANGED",
            ),
            (
                "authority",
                format!(
                    "UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='{}'",
                    f.claimant_assignment
                ),
                "PROJECT_ALERT_AUTHORITY_CHANGED",
            ),
            (
                "purchase",
                format!(
                    "UPDATE company_package_grants SET package_version=999 \
                     WHERE company_id='{}' AND package_id='projects'",
                    f.company
                ),
                "23514",
            ),
        ];
        for (suffix, mutation, code) in cases {
            let name = format!("project_alert_{suffix}_{}", hex());
            deferred_trigger(
                &pool,
                &name,
                &mutation,
                &format!(
                    "NEW.record_id='{}' AND NEW.user_id='{}'",
                    f.task, f.claimant
                ),
            )
            .await;
            let delivery = sweep_env(&pool, now, false, PROJECT_ENFORCED).await;
            drop_trigger(&pool, &name).await;
            let error = delivery.unwrap_err();
            assert_eq!(error.code, code, "{suffix}");
            if suffix == "purchase" {
                assert!(
                    error
                        .message
                        .contains("PACKAGE_HISTORY_CURRENT_AUDIT_REQUIRED")
                );
            }
            let project_id: Option<String> =
                sqlx::query_scalar("SELECT project_id FROM staff_tasks WHERE id=$1")
                    .bind(&f.task)
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
            assert_eq!(project_id.as_deref(), Some(f.project.as_str()));
            let revoked_at: Option<i64> =
                sqlx::query_scalar("SELECT revoked_at FROM assignments WHERE id=$1")
                    .bind(&f.claimant_assignment)
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
            assert_eq!(revoked_at, None);
            let version: i64 = sqlx::query_scalar(
                "SELECT package_version FROM company_package_grants \
                 WHERE company_id=$1 AND package_id='projects'",
            )
            .bind(&f.company)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(version, 1);
            assert_eq!(notice_count(&pool, &f.task).await, 0);
        }
        assert_eq!(
            sweep_env(&pool, now, false, PROJECT_ENFORCED)
                .await
                .unwrap(),
            (1, 0)
        );
        assert_eq!(
            sweep_env(&pool, now, false, PROJECT_ENFORCED)
                .await
                .unwrap(),
            (0, 0)
        );
    })
    .await;
}

struct WorkFixture {
    company: String,
    owner: String,
    claimant: String,
    claimant_assignment: String,
    task: String,
}

/// TS `ordinaryAlertFixture`: queued ordinary Work task, modules-empty actors.
async fn work_fixture(pool: &DatabasePool, now: i64) -> WorkFixture {
    let company = format!("task-alert-{}", key());
    let owner = format!("user-owner-{company}");
    let claimant = format!("user-claimant-{company}");
    member(pool, &company, &owner, "holding_owner").await;
    let claimant_assignment = member(pool, &company, &claimant, "employee").await;
    let task = format!("task-{}", key());
    sqlx::query(
        "INSERT INTO staff_tasks(id,company_id,title,description,creator_user_id,\
         assignee_user_id,due_at,start_approvers_json,completion_approvers_json,state,version,\
         created_at,updated_at) VALUES($1,$2,'Actual ordinary queued Work delivery','',$3,$4,$5,\
         '[]','[]','ready',1,$6,$6)",
    )
    .bind(&task)
    .bind(&company)
    .bind(&owner)
    .bind(&claimant)
    .bind(now + 60_000)
    .bind(now)
    .execute(pool.raw())
    .await
    .unwrap();
    WorkFixture {
        company,
        owner,
        claimant,
        claimant_assignment,
        task,
    }
}

/// TS staff-task-alerts.test.ts:184 — unpurchased ordinary sources filter
/// before 500; draining keeps only current authority (overdue to owner).
#[tokio::test]
#[ignore = "native worker lacks Work purchase scope; see file header"]
async fn work_tasks_filter_before_limit_until_granted_and_draining() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let now = now_ms();
        let f = work_fixture(&pool, now).await;
        let missing_company = format!("task-alert-{}", key());
        let missing = format!("task-{}", key());
        create_task(&pool, CreateTaskInput { company: &missing_company, id: &missing, due_at: Some(now + 1000), creator: "user-creator", assignee: "user-assignee", project_id: None, now }).await;
        sqlx::query(
            "INSERT INTO staff_tasks(id,company_id,title,description,creator_user_id,\
             assignee_user_id,due_at,start_approvers_json,completion_approvers_json,state,version,\
             created_at,updated_at) SELECT 'task-work-missing-'||$1||'-'||n,company_id,title,\
             description,creator_user_id,assignee_user_id,due_at,'[]','[]','ready',1,created_at,\
             updated_at FROM staff_tasks CROSS JOIN generate_series(1,501) n WHERE id=$2",
        )
        .bind(hex())
        .bind(&missing)
        .execute(pool.raw())
        .await
        .unwrap();
        assert_eq!(sweep_env(&pool, now, false, WORK_ENFORCED).await.unwrap(), (0, 0));
        grant(&pool, &f.company, "work", "active", None, now).await;
        assert_eq!(sweep_env(&pool, now, false, WORK_ENFORCED).await.unwrap(), (1, 0));
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT user_id,record_id FROM staff_notifications WHERE record_type='staff_task_alert'",
        )
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(rows, vec![(f.claimant.clone(), f.task.clone())]);
        grant(&pool, &f.company, "work", "draining", None, now).await;
        sqlx::query("UPDATE assignments SET revoked_at=$1,version=version+1 WHERE id=$2")
            .bind(now)
            .bind(&f.claimant_assignment)
            .execute(pool.raw())
            .await
            .unwrap();
        assert_eq!(sweep_env(&pool, now + 120_000, false, WORK_ENFORCED).await.unwrap(), (0, 1));
        let overdue: Vec<String> = sqlx::query_scalar(
            "SELECT user_id FROM staff_notifications WHERE record_type='staff_task_alert' \
             AND id LIKE 'staff-task-alert-overdue-%'",
        )
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(overdue, vec![f.owner.clone()]);
        assert_eq!(sweep_env(&pool, now + 120_000, false, WORK_ENFORCED).await.unwrap(), (0, 0));
        assert_eq!(grant_packages(&pool, &f.company).await, vec!["work"]);
    })
    .await;
}

/// TS staff-task-alerts.test.ts:189 — Project tasks stay on the Projects
/// foundation without Work or People grants.
#[tokio::test]
#[ignore = "native worker lacks Projects purchase scope; see file header"]
async fn project_task_alerts_without_work_or_people_grants() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let now = now_ms();
        let f = project_fixture(&pool, now).await;
        grant(&pool, &f.company, "projects", "active", None, now).await;
        let enforced = [
            ("ERPX_PROJECTS_PACKAGE_ENFORCEMENT", "enforced"),
            ("ERPX_APPS_PACKAGE_ENFORCEMENT", "enforced"),
            ("ERPX_PEOPLE_PACKAGE_ENFORCEMENT", "enforced"),
        ];
        assert_eq!(sweep_env(&pool, now, false, &enforced).await.unwrap(), (1, 0));
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT record_id,user_id FROM staff_notifications WHERE record_type='staff_task_alert'",
        )
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(rows, vec![(f.task.clone(), f.claimant.clone())]);
        assert_eq!(grant_packages(&pool, &f.company).await, vec!["projects"]);
    })
    .await;
}

async fn work_snapshot(pool: &DatabasePool, task: &str, assignment: &str, company: &str) -> String {
    sqlx::query_scalar(
        "SELECT jsonb_build_object('task',(SELECT to_jsonb(t) FROM staff_tasks t WHERE id=$1),\
         'assignment',(SELECT to_jsonb(a) FROM assignments a WHERE id=$2),\
         'notices',(SELECT jsonb_agg(to_jsonb(n) ORDER BY id) FROM staff_notifications n \
         WHERE record_id=$1),'grants',(SELECT jsonb_agg(to_jsonb(g) ORDER BY package_id) \
         FROM company_package_grants g WHERE company_id=$3))::text",
    )
    .bind(task)
    .bind(assignment)
    .bind(company)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

/// TS staff-task-alerts.test.ts:192-199 (deferred half) — source/authority
/// mutations after staging reject and roll back the full snapshot.
#[tokio::test]
#[ignore = "native worker lacks deferred alert recheck; see file header"]
async fn work_deferred_changes_roll_back_full_snapshot() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let now = now_ms();
        let f = work_fixture(&pool, now).await;
        grant(&pool, &f.company, "work", "active", None, now).await;
        let cases: [(String, String, &str); 2] = [
            (
                format!("work_alert_source_{}", hex()),
                format!(
                    "UPDATE staff_tasks SET title='Late unrelated source body' WHERE id='{}'",
                    f.task
                ),
                "WORK_ALERT_SOURCE_CHANGED",
            ),
            (
                format!("work_alert_authority_{}", hex()),
                format!(
                    "UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='{}'",
                    f.claimant_assignment
                ),
                "WORK_ALERT_AUTHORITY_CHANGED",
            ),
        ];
        for (name, mutation, code) in cases {
            deferred_trigger(
                &pool,
                &name,
                &mutation,
                &format!(
                    "NEW.record_id='{}' AND NEW.user_id='{}'",
                    f.task, f.claimant
                ),
            )
            .await;
            let before = work_snapshot(&pool, &f.task, &f.claimant_assignment, &f.company).await;
            let delivery = sweep_env(&pool, now, false, &WORK_ENFORCED[..1]).await;
            assert_eq!(delivery.unwrap_err().code, code);
            assert_eq!(
                work_snapshot(&pool, &f.task, &f.claimant_assignment, &f.company).await,
                before
            );
            assert!(fired(&pool, &name).await);
            drop_trigger(&pool, &name).await;
        }
        assert_eq!(
            sweep_env(&pool, now, false, &WORK_ENFORCED[..1])
                .await
                .unwrap(),
            (1, 0)
        );
        assert_eq!(
            sweep_env(&pool, now, false, &WORK_ENFORCED[..1])
                .await
                .unwrap(),
            (0, 0)
        );
    })
    .await;
}

async fn table_snapshot(pool: &DatabasePool) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    for table in [
        "staff_tasks",
        "staff_project_members",
        "staff_notifications",
        "command_receipts",
        "audit_events",
        "outbox_events",
    ] {
        let rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT to_jsonb(r)::text FROM {table} r ORDER BY 1"
        )))
        .fetch_all(pool.raw())
        .await
        .unwrap();
        out.push(rows);
    }
    out
}

/// TS staff-task-alerts.test.ts:202-209 — nonparticipant conversation origins
/// filter before 500; deferred member removal rejects with full rollback,
/// then the included participant delivers on native retry.
#[tokio::test]
#[ignore = "native worker lacks Work purchase/social scope; see file header"]
async fn conversation_origin_case_filters_and_rejects_after_deferred_removal() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        let now = now_ms();
        let company = format!("task-alert-{}", key());
        let owner = format!("user-owner-{company}");
        let head = format!("user-head-{company}");
        member(&pool, &company, &owner, "holding_owner").await;
        member(&pool, &company, &head, "employee").await;
        grant(&pool, &company, "work", "active", None, now).await;
        grant(&pool, &company, "projects", "active", None, now).await;
        let enforced = [
            ("ERPX_APPS_PACKAGE_ENFORCEMENT", "enforced"),
            ("ERPX_PROJECTS_PACKAGE_ENFORCEMENT", "enforced"),
            ("ERPX_PEOPLE_PACKAGE_ENFORCEMENT", "enforced"),
        ];
        let project = format!("project-{}", key());
        sqlx::query(
            "INSERT INTO staff_projects(id,company_id,title,owner_user_id,created_at,updated_at) \
             VALUES($1,$2,'Actual included conversation queued authority',$3,$4,$4)",
        )
        .bind(&project)
        .bind(&company)
        .bind(&owner)
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query("INSERT INTO staff_project_members(project_id,user_id,added_by,created_at) VALUES($1,$2,$3,$4)")
            .bind(&project)
            .bind(&head)
            .bind(&owner)
            .bind(now)
            .execute(pool.raw())
            .await
            .unwrap();
        let post = format!("post-{}", key());
        sqlx::query(
            "INSERT INTO social_posts(id,kind,author_id,author_name,company_id,branch_id,\
             department_id,body,state,version,last_command_id,created_at,updated_at,audience_kind,\
             purpose) VALUES($1,'team',$2,$3,$4,NULL,NULL,'Actual Project source queued Task',\
             'published',1,$5,$6,$6,'company','update')",
        )
        .bind(&post)
        .bind(&owner)
        .bind(&owner)
        .bind(&company)
        .bind(key())
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO social_post_sources(post_id,ordinal,source_kind,source_id) \
             VALUES($1,0,'staff_project',$2)",
        )
        .bind(&post)
        .bind(&project)
        .execute(pool.raw())
        .await
        .unwrap();
        let task = format!("task-{}", key());
        sqlx::query(
            "INSERT INTO staff_tasks(id,company_id,title,description,creator_user_id,\
             assignee_user_id,due_at,start_approvers_json,completion_approvers_json,state,version,\
             created_at,updated_at) VALUES($1,$2,'Actual included source deadline','',$3,$4,$5,\
             '[]','[]','ready',1,$6,$6)",
        )
        .bind(&task)
        .bind(&company)
        .bind(&owner)
        .bind(&head)
        .bind(now + 60_000)
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO social_task_origins(post_id,task_id,source_version,source_hash,\
             created_by,created_at) VALUES($1,$2,1,'actual-origin-hash',$3,$4)",
        )
        .bind(&post)
        .bind(&task)
        .bind(&owner)
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
        let unrelated = format!("project-{}", key());
        sqlx::query(
            "INSERT INTO staff_projects(id,company_id,title,owner_user_id,created_at,updated_at) \
             VALUES($1,$2,'Actual unrelated legacy conversation sources',$3,$4,$4)",
        )
        .bind(&unrelated)
        .bind(&company)
        .bind(&owner)
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
        let prefix = hex();
        sqlx::query(
            "INSERT INTO staff_tasks(id,company_id,branch_id,department_id,title,description,\
             creator_user_id,assignee_user_id,due_at,start_approvers_json,completion_approvers_json,\
             state,version,created_at,updated_at) SELECT 'task-orphan-social-'||$1||'-'||n,company_id,\
             branch_id,department_id,title,description,creator_user_id,assignee_user_id,$2,'[]','[]',\
             'ready',1,created_at,updated_at FROM staff_tasks CROSS JOIN generate_series(1,501) n \
             WHERE id=$3",
        )
        .bind(&prefix)
        .bind(now + 1000)
        .bind(&task)
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO social_posts(id,kind,author_id,author_name,company_id,branch_id,\
             department_id,body,state,version,last_command_id,created_at,updated_at,audience_kind,purpose) \
             SELECT 'nonparticipant-post-'||t.id,p.kind,p.author_id,p.author_name,p.company_id,\
             p.branch_id,p.department_id,p.body,p.state,p.version,p.last_command_id,p.created_at,\
             p.updated_at,p.audience_kind,p.purpose FROM staff_tasks t CROSS JOIN social_posts p \
             WHERE t.id LIKE $1 AND p.id=$2",
        )
        .bind(format!("task-orphan-social-{prefix}-%"))
        .bind(&post)
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO social_post_sources(post_id,ordinal,source_kind,source_id) \
             SELECT 'nonparticipant-post-'||id,0,'staff_project',$1 FROM staff_tasks WHERE id LIKE $2",
        )
        .bind(&unrelated)
        .bind(format!("task-orphan-social-{prefix}-%"))
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO social_task_origins(post_id,task_id,source_version,source_hash,created_by,created_at) \
             SELECT 'nonparticipant-post-'||id,id,1,'actual-populated-legacy-origin',creator_user_id,created_at \
             FROM staff_tasks WHERE id LIKE $1",
        )
        .bind(format!("task-orphan-social-{prefix}-%"))
        .execute(pool.raw())
        .await
        .unwrap();
        let name = format!("work_alert_conversation_{}", hex());
        deferred_trigger(
            &pool,
            &name,
            &format!("DELETE FROM staff_project_members WHERE project_id='{project}' AND user_id='{head}'"),
            &format!("NEW.record_id='{task}' AND NEW.user_id='{head}'"),
        )
        .await;
        let before = table_snapshot(&pool).await;
        let delivery = sweep_env(&pool, now, false, &enforced).await;
        assert_eq!(delivery.unwrap_err().code, "WORK_ALERT_AUTHORITY_CHANGED");
        assert_eq!(table_snapshot(&pool).await, before);
        assert!(fired(&pool, &name).await);
        drop_trigger(&pool, &name).await;
        sqlx::query("DELETE FROM staff_project_members WHERE project_id=$1 AND user_id=$2")
            .bind(&project)
            .bind(&head)
            .execute(pool.raw())
            .await
            .unwrap();
        assert_eq!(sweep_env(&pool, now, false, &enforced).await.unwrap(), (0, 0));
        sqlx::query("INSERT INTO staff_project_members(project_id,user_id,added_by,created_at) VALUES($1,$2,$3,$4)")
            .bind(&project)
            .bind(&head)
            .bind(&owner)
            .bind(now)
            .execute(pool.raw())
            .await
            .unwrap();
        assert_eq!(sweep_env(&pool, now, false, &enforced).await.unwrap(), (1, 0));
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT record_id,user_id FROM staff_notifications WHERE record_type='staff_task_alert'",
        )
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(rows, vec![(task.clone(), head.clone())]);
        assert_eq!(sweep_env(&pool, now, false, &enforced).await.unwrap(), (0, 0));
        let mut packages = grant_packages(&pool, &company).await;
        packages.sort();
        assert_eq!(packages, vec!["projects", "work"]);
    })
    .await;
}
