use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PoolLimits,
    TransactionOptions, connect_pool, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use erpx_projects_server::public::project_read::{
    PgProjectRead, ProjectReadScope, read_project_milestones, read_visible_project,
    read_visible_projects,
};
use erpx_projects_server::public::project_wbs::{
    PgProjectWbsRead, ProjectReadActor, ProjectWbs, project_wbs,
};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

fn denied_business<T: std::fmt::Debug>(result: Result<T, BusinessError>, code: &str) {
    let error = result.unwrap_err();
    assert_eq!(error.code, code);
}

fn denied_wbs<T: std::fmt::Debug>(
    result: Result<T, PgTransactionError<BusinessError>>,
    code: &str,
    kind: FailureKind,
) {
    match result.unwrap_err() {
        PgTransactionError::Business(error) => {
            assert_eq!(error.code, code);
            assert_eq!(error.kind, kind);
        }
        other => panic!("expected a business failure, got {other:?}"),
    }
}

fn denied_persistence<T: std::fmt::Debug>(
    result: Result<T, PgTransactionError<BusinessError>>,
    code: &str,
) {
    match result.unwrap_err() {
        PgTransactionError::Persistence(error) => assert_eq!(error.code, code),
        other => panic!("expected a persistence failure, got {other:?}"),
    }
}

fn wbs_actor(user: &str, company: &str) -> ProjectReadActor {
    ProjectReadActor {
        user_id: user.into(),
        company_id: CompanyId::new(company).unwrap(),
        branch_id: None,
        department_id: None,
        permissions: vec!["records.read".into()],
        modules: vec!["projects".into()],
        expires_at: NOW.get() + 60_000,
    }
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
        "INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status) VALUES \
         ('company','owner','principal-owner','person-owner','active'),\
         ('company','member-user','principal-member','person-member','active'),\
         ('company','other','principal-other','person-other','active'),\
         ('foreign','owner','principal-foreign','person-foreign','active');\
         INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) VALUES \
         ('person-owner','owner','company','Project Owner','TH','fixture',10,10),\
         ('person-member','member-user','company','Project Member','TH','fixture',10,10);\
         INSERT INTO staff_projects(id,company_id,branch_id,department_id,title,description,owner_user_id,version,created_at,updated_at,lifecycle_status) VALUES \
         ('project-owned','company','branch','department','Owned project','Bounded project source','owner',4,10,300,'active'),\
         ('project-member','company',NULL,NULL,'Member project','Bounded member source','owner',1,10,200,'active'),\
         ('project-hidden','company',NULL,NULL,'Hidden project','Bounded hidden source','other',1,10,100,'active'),\
         ('project-foreign','foreign',NULL,NULL,'Foreign project','Bounded foreign source','owner',1,10,10,'active');\
         INSERT INTO staff_project_members(project_id,user_id,added_by,created_at) VALUES \
         ('project-member','member-user','owner',10);\
         INSERT INTO staff_project_milestones(id,company_id,project_id,title,description,due_at,owner_user_id,state,version,created_by,completed_at,created_at,updated_at,parent_milestone_id,ordinal_position) VALUES \
         ('m-root','company','project-owned','Programme','Root package',2000,'owner','planned',1,'owner',NULL,10,10,NULL,0),\
         ('m-child','company','project-owned','Delivery','Child package',1000,'owner','planned',1,'owner',NULL,10,10,'m-root',1),\
         ('m-second','company','project-owned','Acceptance','Successor package',3000,'owner','planned',1,'owner',NULL,10,10,'m-root',2),\
         ('m-done','company','project-owned','Completed predecessor','Completed package',500,'owner','completed',1,'owner',600,10,10,NULL,3),\
         ('m-next','company','project-owned','Next package','Dependent package',4000,'owner','planned',1,'owner',NULL,10,10,NULL,4),\
         ('m-member','company','project-member','Member package','Member-only package',1000,'owner','planned',1,'owner',NULL,10,10,NULL,0),\
         ('m-hidden','company','project-hidden','Hidden package','Hidden-only package',1000,'other','planned',1,'other',NULL,10,10,NULL,0),\
         ('m-foreign','foreign','project-foreign','Foreign package','Foreign-only package',1000,'owner','planned',1,'owner',NULL,10,10,NULL,0);\
         INSERT INTO staff_project_milestone_dependencies(company_id,project_id,predecessor_milestone_id,successor_milestone_id,created_by,created_at) VALUES \
         ('company','project-owned','m-child','m-second','owner',10),\
         ('company','project-owned','m-done','m-next','owner',10);",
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
        let name = format!("erpx_dev_rust_projexit_{token}");
        let lease = format!("erpx-rust-projects-exit-test:{token}");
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

async fn read_wbs(
    pool: &DatabasePool,
    actor: ProjectReadActor,
    project_id: &str,
) -> Result<ProjectWbs, PgTransactionError<BusinessError>> {
    let project_id = project_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let project_id = project_id.clone();
            Box::pin(async move {
                let mut repository = PgProjectWbsRead::new(connection);
                project_wbs(&actor, &mut repository, &project_id, NOW).await
            })
        })
        .await
}

fn project_ids(rows: &[erpx_projects_server::public::project_read::ProjectRow]) -> Vec<&str> {
    rows.iter().map(|row| row.id.as_str()).collect()
}

#[test]
fn projects_list_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            seed(&pool).await;
            let repository = PgProjectRead::new(pool.clone());
            let owned = read_visible_projects("company", "owner", false, &repository)
                .await
                .unwrap();
            assert_eq!(project_ids(&owned), vec!["project-owned", "project-member"]);
            assert_eq!(owned[0].company_id, "company");
            assert_eq!(owned[0].title, "Owned project");
            assert_eq!(owned[0].owner_user_id, "owner");
            assert_eq!(owned[0].lifecycle_status, "active");
            assert_eq!(owned[0].version, 4);
            assert_eq!(owned[0].updated_at, 300);
            assert_eq!(owned[0].branch_id.as_deref(), Some("branch"));
            assert_eq!(owned[1].title, "Member project");
            let reread = read_visible_projects("company", "owner", false, &repository)
                .await
                .unwrap();
            assert_eq!(reread, owned);
            let member = read_visible_projects("company", "member-user", false, &repository)
                .await
                .unwrap();
            assert_eq!(project_ids(&member), vec!["project-member"]);
            let other = read_visible_projects("company", "other", false, &repository)
                .await
                .unwrap();
            assert_eq!(project_ids(&other), vec!["project-hidden"]);
            let foreign = read_visible_projects("foreign", "owner", false, &repository)
                .await
                .unwrap();
            assert_eq!(project_ids(&foreign), vec!["project-foreign"]);
            assert_eq!(foreign[0].company_id, "foreign");
            assert!(owned.iter().all(|row| row.company_id == "company"));
            assert!(member.iter().all(|row| row.company_id == "company"));
            assert!(foreign.iter().all(|row| row.company_id == "foreign"));
            let ghost = read_visible_projects("ghost", "owner", false, &repository)
                .await
                .unwrap();
            assert!(ghost.is_empty());
            let stranger = read_visible_projects("company", "stranger-user", false, &repository)
                .await
                .unwrap();
            assert!(stranger.is_empty());
            let project_count: i64 = sqlx::query_scalar("SELECT count(*) FROM staff_projects")
                .fetch_one(pool.raw())
                .await
                .unwrap();
            let milestone_count: i64 =
                sqlx::query_scalar("SELECT count(*) FROM staff_project_milestones")
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
            let foreign_updated_at: i64 = sqlx::query_scalar(
                "SELECT updated_at FROM staff_projects WHERE id='project-foreign'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            let foreign_member =
                read_visible_projects("foreign", "member-user", false, &repository)
                    .await
                    .unwrap();
            assert!(foreign_member.is_empty());
            assert_eq!(
                sqlx::query_scalar::<_, i64>("SELECT count(*) FROM staff_projects")
                    .fetch_one(pool.raw())
                    .await
                    .unwrap(),
                project_count
            );
            assert_eq!(
                sqlx::query_scalar::<_, i64>("SELECT count(*) FROM staff_project_milestones")
                    .fetch_one(pool.raw())
                    .await
                    .unwrap(),
                milestone_count
            );
            assert_eq!(
                sqlx::query_scalar::<_, i64>(
                    "SELECT updated_at FROM staff_projects WHERE id='project-foreign'"
                )
                .fetch_one(pool.raw())
                .await
                .unwrap(),
                foreign_updated_at
            );
            match read_visible_projects("", "owner", false, &repository).await {
                Err(error) => {
                    assert_eq!(error.code, "PROJECT_READ_SCOPE_INVALID");
                    assert_eq!(error.kind, FailureKind::InvalidInput);
                }
                Ok(_) => panic!("blank company must fail invalid"),
            }
            match read_visible_projects("company", "", false, &repository).await {
                Err(error) => assert_eq!(error.code, "PROJECT_READ_SCOPE_INVALID"),
                Ok(_) => panic!("blank user must fail invalid"),
            }
            sqlx::query(
                "UPDATE staff_projects SET title='Hidden project renamed',updated_at=400 WHERE id='project-hidden'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let after = read_visible_projects("company", "other", false, &repository)
                .await
                .unwrap();
            assert_eq!(project_ids(&after), vec!["project-hidden"]);
            assert_eq!(after[0].title, "Hidden project renamed");
            assert_eq!(after[0].updated_at, 400);
            let owned_after = read_visible_projects("company", "owner", false, &repository)
                .await
                .unwrap();
            assert_eq!(
                project_ids(&owned_after),
                vec!["project-owned", "project-member"]
            );
        })
    });
}

#[test]
fn project_detail_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            seed(&pool).await;
            let repository = PgProjectRead::new(pool.clone());
            let scope = ProjectReadScope::new("company", "owner", "project-owned").unwrap();
            let detail = read_visible_project(&scope, &repository).await.unwrap();
            let detail = detail.expect("owned project must be visible");
            assert_eq!(detail.id, "project-owned");
            assert_eq!(detail.company_id, "company");
            assert_eq!(detail.title, "Owned project");
            assert_eq!(detail.description, "Bounded project source");
            assert_eq!(detail.owner_user_id, "owner");
            assert_eq!(detail.lifecycle_status, "active");
            assert_eq!(detail.version, 4);
            assert_eq!(detail.updated_at, 300);
            let reread = read_visible_project(&scope, &repository).await.unwrap();
            assert_eq!(reread.as_ref(), Some(&detail));
            let member_scope =
                ProjectReadScope::new("company", "member-user", "project-member").unwrap();
            let member = read_visible_project(&member_scope, &repository)
                .await
                .unwrap()
                .expect("member project must be visible to its member");
            assert_eq!(member.id, "project-member");
            assert_eq!(member.owner_user_id, "owner");
            let missing_scope =
                ProjectReadScope::new("company", "owner", "project-missing").unwrap();
            assert_eq!(
                read_visible_project(&missing_scope, &repository)
                    .await
                    .unwrap(),
                None
            );
            let hidden_scope = ProjectReadScope::new("company", "owner", "project-hidden").unwrap();
            assert_eq!(
                read_visible_project(&hidden_scope, &repository)
                    .await
                    .unwrap(),
                None
            );
            let foreign_scope =
                ProjectReadScope::new("company", "owner", "project-foreign").unwrap();
            assert_eq!(
                read_visible_project(&foreign_scope, &repository)
                    .await
                    .unwrap(),
                None
            );
            let company_scope = ProjectReadScope::new("foreign", "owner", "project-owned").unwrap();
            assert_eq!(
                read_visible_project(&company_scope, &repository)
                    .await
                    .unwrap(),
                None
            );
            let own_foreign = ProjectReadScope::new("foreign", "owner", "project-foreign").unwrap();
            let own = read_visible_project(&own_foreign, &repository)
                .await
                .unwrap()
                .expect("foreign project must be visible to its foreign owner");
            assert_eq!(own.company_id, "foreign");
            match ProjectReadScope::new("", "owner", "project-owned") {
                Err(error) => {
                    assert_eq!(error.code, "PROJECT_READ_SCOPE_INVALID");
                    assert_eq!(error.kind, FailureKind::InvalidInput);
                }
                Ok(_) => panic!("blank company scope must fail invalid"),
            }
            sqlx::query(
                "UPDATE staff_projects SET title='Owned project renamed',updated_at=500 WHERE id='project-owned'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let after = read_visible_project(&scope, &repository)
                .await
                .unwrap()
                .expect("owned project must stay visible after the update");
            assert_eq!(after.title, "Owned project renamed");
            assert_eq!(after.updated_at, 500);
            assert_eq!(after.version, 4);
            assert_eq!(after.description, "Bounded project source");
        })
    });
}

#[test]
fn milestones_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            seed(&pool).await;
            let repository = PgProjectRead::new(pool.clone());
            let scope = ProjectReadScope::new("company", "owner", "project-owned").unwrap();
            let rows = read_project_milestones(&scope, &repository, NOW)
                .await
                .unwrap();
            assert!(rows.is_owner);
            assert!(!rows.can_write);
            let ids: Vec<&str> = rows.milestones.iter().map(|row| row.id.as_str()).collect();
            assert_eq!(
                ids,
                vec!["m-done", "m-child", "m-root", "m-second", "m-next"]
            );
            let child = rows
                .milestones
                .iter()
                .find(|row| row.id == "m-child")
                .unwrap();
            assert_eq!(child.title, "Delivery");
            assert_eq!(child.state, "planned");
            assert_eq!(child.due_at, 1000);
            assert_eq!(child.owner_name.as_deref(), Some("Project Owner"));
            assert!(child.is_overdue);
            assert_eq!(child.parent_milestone_id.as_deref(), Some("m-root"));
            let second = rows
                .milestones
                .iter()
                .find(|row| row.id == "m-second")
                .unwrap();
            assert_eq!(second.depends_on_ids, vec!["m-child"]);
            assert_eq!(second.depends_on_titles, vec!["Delivery"]);
            assert_eq!(second.blocked_by_titles, vec!["Delivery"]);
            assert_eq!(second.blocked_by_count, 1);
            let done = rows
                .milestones
                .iter()
                .find(|row| row.id == "m-done")
                .unwrap();
            assert_eq!(done.state, "completed");
            assert!(!done.is_overdue);
            assert_eq!(done.completed_at, Some(600));
            let next = rows
                .milestones
                .iter()
                .find(|row| row.id == "m-next")
                .unwrap();
            assert_eq!(next.depends_on_ids, vec!["m-done"]);
            assert!(next.blocked_by_titles.is_empty());
            assert_eq!(next.blocked_by_count, 0);
            let reread = read_project_milestones(&scope, &repository, NOW)
                .await
                .unwrap();
            assert_eq!(
                serde_json::to_string(&reread.milestones).unwrap(),
                serde_json::to_string(&rows.milestones).unwrap()
            );
            assert_eq!(reread.is_owner, rows.is_owner);
            assert_eq!(reread.can_write, rows.can_write);
            let member_scope =
                ProjectReadScope::new("company", "member-user", "project-member").unwrap();
            let member_rows = read_project_milestones(&member_scope, &repository, NOW)
                .await
                .unwrap();
            assert_eq!(member_rows.milestones.len(), 1);
            assert_eq!(member_rows.milestones[0].id, "m-member");
            assert!(!member_rows.is_owner);
            let foreign_scope =
                ProjectReadScope::new("foreign", "owner", "project-foreign").unwrap();
            let foreign_rows = read_project_milestones(&foreign_scope, &repository, NOW)
                .await
                .unwrap();
            assert_eq!(foreign_rows.milestones.len(), 1);
            assert_eq!(foreign_rows.milestones[0].id, "m-foreign");
            assert!(foreign_rows.is_owner);
            let missing_scope =
                ProjectReadScope::new("company", "owner", "project-missing").unwrap();
            match read_project_milestones(&missing_scope, &repository, NOW).await {
                Err(error) => {
                    assert_eq!(error.code, "PROJECT_NOT_FOUND");
                    assert_eq!(error.kind, FailureKind::NotFound);
                }
                Ok(_) => panic!("missing project milestones must fail not found"),
            }
            let hidden_scope = ProjectReadScope::new("company", "owner", "project-hidden").unwrap();
            denied_business(
                read_project_milestones(&hidden_scope, &repository, NOW).await,
                "PROJECT_NOT_FOUND",
            );
            let foreign_project_scope =
                ProjectReadScope::new("company", "owner", "project-foreign").unwrap();
            denied_business(
                read_project_milestones(&foreign_project_scope, &repository, NOW).await,
                "PROJECT_NOT_FOUND",
            );
            let company_under_foreign =
                ProjectReadScope::new("foreign", "owner", "project-owned").unwrap();
            denied_business(
                read_project_milestones(&company_under_foreign, &repository, NOW).await,
                "PROJECT_NOT_FOUND",
            );
            let ghost_scope = ProjectReadScope::new("ghost", "owner", "project-owned").unwrap();
            denied_business(
                read_project_milestones(&ghost_scope, &repository, NOW).await,
                "PROJECT_NOT_FOUND",
            );
            sqlx::query(
                "UPDATE staff_project_milestones SET title='Delivery renamed' WHERE id='m-child'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let after = read_project_milestones(&scope, &repository, NOW)
                .await
                .unwrap();
            let renamed = after
                .milestones
                .iter()
                .find(|row| row.id == "m-child")
                .unwrap();
            assert_eq!(renamed.title, "Delivery renamed");
            assert_eq!(renamed.due_at, 1000);
            let second_after = after
                .milestones
                .iter()
                .find(|row| row.id == "m-second")
                .unwrap();
            assert_eq!(second_after.depends_on_titles, vec!["Delivery renamed"]);
        })
    });
}

#[test]
fn wbs_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            seed(&pool).await;
            let owned = read_wbs(&pool, wbs_actor("owner", "company"), "project-owned")
                .await
                .unwrap();
            assert_eq!(owned.project.id, "project-owned");
            assert_eq!(owned.project.company_id, "company");
            assert_eq!(owned.project.title, "Owned project");
            assert_eq!(owned.project.owner_user_id, "owner");
            assert_eq!(owned.project.lifecycle_status, "active");
            assert_eq!(owned.project.version, 4);
            assert!(owned.project.is_owner);
            assert!(!owned.project.is_member);
            let ids: Vec<&str> = owned.milestones.iter().map(|row| row.id.as_str()).collect();
            assert_eq!(
                ids,
                vec!["m-done", "m-child", "m-root", "m-second", "m-next"]
            );
            assert_eq!(
                owned.milestones[0].owner_name.as_deref(),
                Some("Project Owner")
            );
            assert!(!owned.milestones[0].is_overdue);
            let child = owned
                .milestones
                .iter()
                .find(|row| row.id == "m-child")
                .unwrap();
            assert!(child.is_overdue);
            let second = owned
                .milestones
                .iter()
                .find(|row| row.id == "m-second")
                .unwrap();
            assert_eq!(second.depends_on_ids, vec!["m-child"]);
            assert_eq!(second.blocked_by_titles, vec!["Delivery"]);
            assert_eq!(second.blocked_by_count, 1);
            let next = owned
                .milestones
                .iter()
                .find(|row| row.id == "m-next")
                .unwrap();
            assert!(next.blocked_by_titles.is_empty());
            assert_eq!(next.blocked_by_count, 0);
            let reread = read_wbs(&pool, wbs_actor("owner", "company"), "project-owned")
                .await
                .unwrap();
            assert_eq!(
                serde_json::to_string(&reread).unwrap(),
                serde_json::to_string(&owned).unwrap()
            );
            let member = read_wbs(&pool, wbs_actor("member-user", "company"), "project-member")
                .await
                .unwrap();
            assert_eq!(member.project.id, "project-member");
            assert!(!member.project.is_owner);
            assert!(member.project.is_member);
            assert_eq!(member.milestones.len(), 1);
            assert_eq!(member.milestones[0].id, "m-member");
            let foreign = read_wbs(&pool, wbs_actor("owner", "foreign"), "project-foreign")
                .await
                .unwrap();
            assert_eq!(foreign.project.company_id, "foreign");
            assert_eq!(foreign.milestones.len(), 1);
            assert_eq!(foreign.milestones[0].id, "m-foreign");
            let mut no_permission = wbs_actor("owner", "company");
            no_permission.permissions.clear();
            match read_wbs(&pool, no_permission, "project-owned").await {
                Err(PgTransactionError::Business(error)) => {
                    assert_eq!(error.code, "PERMISSION_REQUIRED");
                    assert_eq!(error.kind, FailureKind::Forbidden);
                }
                other => panic!("expected the permission failure, got {other:?}"),
            }
            let mut wrong_module = wbs_actor("owner", "company");
            wrong_module.modules = vec!["finance".into()];
            match read_wbs(&pool, wrong_module, "project-owned").await {
                Err(PgTransactionError::Business(error)) => {
                    assert_eq!(error.code, "MODULE_FORBIDDEN");
                    assert_eq!(error.kind, FailureKind::Forbidden);
                }
                other => panic!("expected the module failure, got {other:?}"),
            }
            let mut expired = wbs_actor("owner", "company");
            expired.expires_at = NOW.get();
            match read_wbs(&pool, expired, "project-owned").await {
                Err(PgTransactionError::Business(error)) => {
                    assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
                    assert_eq!(error.kind, FailureKind::Conflict);
                }
                other => panic!("expected the expiry failure, got {other:?}"),
            }
            denied_wbs(
                read_wbs(&pool, wbs_actor("owner", "company"), "project-missing").await,
                "PROJECT_NOT_FOUND",
                FailureKind::NotFound,
            );
            denied_wbs(
                read_wbs(&pool, wbs_actor("owner", "company"), "project-hidden").await,
                "PROJECT_NOT_FOUND",
                FailureKind::NotFound,
            );
            denied_wbs(
                read_wbs(&pool, wbs_actor("owner", "company"), "project-foreign").await,
                "PROJECT_NOT_FOUND",
                FailureKind::NotFound,
            );
            denied_wbs(
                read_wbs(&pool, wbs_actor("owner", "foreign"), "project-owned").await,
                "PROJECT_NOT_FOUND",
                FailureKind::NotFound,
            );
            denied_wbs(
                read_wbs(&pool, wbs_actor("owner", "ghost"), "project-owned").await,
                "PROJECT_NOT_FOUND",
                FailureKind::NotFound,
            );
            let mut connection = pool.raw().acquire().await.unwrap();
            denied_persistence(
                PgProjectWbsRead::new(&mut connection)
                    .project(
                        &CompanyId::new("company").unwrap(),
                        "project-owned",
                        "owner",
                    )
                    .await,
                "PROJECT_WBS_READ_TRANSACTION_REQUIRED",
            );
            drop(connection);
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection
                .begin_with("BEGIN ISOLATION LEVEL READ COMMITTED")
                .await
                .unwrap();
            denied_persistence(
                PgProjectWbsRead::new(&mut transaction)
                    .project(
                        &CompanyId::new("company").unwrap(),
                        "project-owned",
                        "owner",
                    )
                    .await,
                "PROJECT_WBS_READ_SERIALIZABLE_REQUIRED",
            );
            transaction.rollback().await.unwrap();
            drop(connection);
            sqlx::query(
                "UPDATE staff_projects SET title='Owned project renamed',updated_at=500 WHERE id='project-owned'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let after = read_wbs(&pool, wbs_actor("owner", "company"), "project-owned")
                .await
                .unwrap();
            assert_eq!(after.project.title, "Owned project renamed");
            assert_eq!(after.project.updated_at, 500);
            assert_eq!(after.project.version, 4);
            assert_eq!(after.milestones.len(), 5);
        })
    });
}
