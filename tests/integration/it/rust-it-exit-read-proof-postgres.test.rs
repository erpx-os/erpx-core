use erpx_identity_access_server::public::assignment::{
    AssignmentActor, PgIdentityAssignments, assignment_workspace,
};
use erpx_people_payroll_server::public::native_r3_people_access::{
    AccessActor, PeopleAccessDataPort, access_detail, access_entries, forbidden,
};
use erpx_platform_composition::people_access_data::PeopleAccessData;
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

fn denied<T: std::fmt::Debug>(
    result: Result<T, PgTransactionError<BusinessError>>,
    code: &str,
    kind: FailureKind,
) {
    match result {
        Err(PgTransactionError::Business(error)) => {
            assert_eq!(error.code, code);
            assert_eq!(error.kind, kind);
        }
        Err(PgTransactionError::Persistence(error)) => {
            panic!("expected business {code}, got {error:?}")
        }
        Ok(_) => panic!("expected business {code}"),
    }
}

fn denied_business<T: std::fmt::Debug>(
    result: Result<T, BusinessError>,
    code: &str,
    kind: FailureKind,
) {
    let error = result.unwrap_err();
    assert_eq!(error.code, code);
    assert_eq!(error.kind, kind);
}

fn access_actor(
    company: &str,
    user: &str,
    assignment: &str,
    permissions: &[&str],
    scope_kind: &str,
    scope_node: Option<&str>,
) -> AccessActor {
    AccessActor {
        company_id: company.into(),
        user_id: user.into(),
        assignment_id: assignment.into(),
        permissions: permissions
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        scope_kind: scope_kind.into(),
        scope_node_id: scope_node.map(ToOwned::to_owned),
    }
}

fn holding_access_actor() -> AccessActor {
    access_actor(
        "company",
        "actor",
        "assignment-actor",
        &["iam.read"],
        "holding",
        None,
    )
}

fn assignment_actor(
    user: &str,
    session: &str,
    assignment: &str,
    company: &str,
    scope_kind: &str,
    scope_node: Option<&str>,
    role: &str,
    role_revision: i64,
    identity_version: i64,
    authority_revision: i64,
    permissions: &[&str],
) -> AssignmentActor {
    AssignmentActor {
        user_id: UserId::new(user.to_owned()).unwrap(),
        session_id: RecordId::new(session.to_owned()).unwrap(),
        holding_id: HoldingId::new("h001").unwrap(),
        company_id: CompanyId::new(company.to_owned()).unwrap(),
        branch_id: None,
        department_id: None,
        assignment_id: AssignmentId::new(assignment.to_owned()).unwrap(),
        scope_kind: scope_kind.into(),
        scope_node_id: scope_node.map(|value| RecordId::new(value.to_owned()).unwrap()),
        role: Some(role.into()),
        role_revision: Some(role_revision),
        assignment_version: Some(1),
        identity_version: Some(identity_version),
        authority_revision: Some(authority_revision),
        permissions: permissions
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        person_user_ids: vec![UserId::new(user.to_owned()).unwrap()],
        platform: false,
        emergency_until: None,
        expires_at: NOW + 100_000_000_000,
    }
}

fn holding_assignment_actor() -> AssignmentActor {
    assignment_actor(
        "actor",
        "session-1",
        "assignment-actor",
        "company",
        "holding",
        None,
        "it_admin",
        99,
        2,
        9,
        &["iam.read"],
    )
}

async fn migrate(pool: &DatabasePool, track: MigrationTrack) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations/postgres");
    let files = load_migrations(root, track).await.unwrap();
    migrate_database(pool, track, &files).await.unwrap();
}

async fn seed_holding(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
         ('company','company','company','Company',NULL,'company',NULL,'active',1),\
         ('branch','branch','branch','Bangkok branch','company','company',NULL,'active',1),\
         ('other-branch','branch','other-branch','Other branch','company','company',NULL,'active',1),\
         ('foreign','company','foreign','Foreign',NULL,'foreign',NULL,'active',1),\
         ('foreign-branch','branch','foreign-branch','Foreign branch','foreign','foreign',NULL,'active',1);\
         INSERT INTO hr_pay_groups(id,company_id,name,country_code,currency,frequency,timezone,created_by,created_at,updated_at) VALUES \
         ('group','company','Monthly','TH','THB','monthly','Asia/Bangkok','user',0,0),\
         ('foreign-group','foreign','Foreign monthly','US','USD','monthly','UTC','user',0,0);\
         INSERT INTO hr_people(id,user_id,company_id,legal_name,preferred_name,email,country_code,status,version,created_by,created_at,updated_at,merged_into_id) VALUES \
         ('person-actor','actor','company','Ada Synthetic','Ada','ada@example.test','TH','active',1,'user',0,0,NULL),\
         ('person-target','target','company','Target Person','Target','target@example.test','TH','active',1,'user',0,0,NULL),\
         ('person-two',NULL,'company','Second Person','Second',NULL,'TH','active',1,'user',0,0,NULL),\
         ('foreign-person','foreign','foreign','Foreign Person','Foreign',NULL,'US','active',1,'user',0,0,NULL);\
         INSERT INTO hr_engagements(id,person_id,company_id,branch_id,worker_type,employment_type,status,start_date,job_title,currency,pay_group_id,created_by,created_at,updated_at) VALUES \
         ('engagement-actor','person-actor','company','branch','employee','salaried','active','2026-01-01','Engineer','THB','group','user',0,0),\
         ('engagement-target','person-target','company','branch','employee','salaried','active','2026-01-01','Engineer','THB','group','user',0,0),\
         ('engagement-two','person-two','company','other-branch','employee','salaried','active','2026-01-01','Engineer','THB','group','user',0,0),\
         ('foreign-engagement','foreign-person','foreign','foreign-branch','employee','salaried','active','2026-01-01','Foreign','USD','foreign-group','user',0,0);\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
         ('*','it_admin','IT administrator',true,99,'active'),\
         ('*','holding_owner','Holding owner',true,1,'active'),\
         ('*','employee','Employee',true,1,'active') \
         ON CONFLICT(company_id,id) DO UPDATE SET published_revision=excluded.published_revision,status='active';\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
         ('*','it_admin',99,'[\"iam.read\",\"iam.manage\"]','[\"iam.read\",\"iam.manage\"]','[\"holding\",\"branch\",\"department\"]','system',0),\
         ('*','holding_owner',1,'[\"iam.read\",\"iam.manage\"]','[\"iam.read\",\"iam.manage\"]','[\"holding\"]','system',0),\
         ('*','employee',1,'[\"iam.self\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0) \
         ON CONFLICT(company_id,role_id,revision) DO NOTHING;\
         INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES \
         ('company','actor','local:actor',NULL,'active','local',2),\
         ('company','target','local:target',NULL,'active','local',1),\
         ('company','owner','local:owner',NULL,'active','local',1),\
         ('company','branchmgr','local:branchmgr',NULL,'active','local',1),\
         ('company','revokeduser','local:revokeduser',NULL,'active','local',1),\
         ('foreign','foreign','local:foreign',NULL,'active','local',1);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
         ('assignment-actor','actor','it_admin','[]','company',NULL,0,2000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
         ('assignment-target','target','employee','[]','company',NULL,0,2000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
         ('assignment-owner','owner','holding_owner','[]','company',NULL,0,2000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
         ('assignment-branchmgr','branchmgr','it_admin','[]','company','branch',0,2000000000000,NULL,1,'branch','branch-1',NULL,'manual',NULL),\
         ('assignment-branch','target','employee','[]','company','branch',0,2000000000000,NULL,1,'branch','branch-1',NULL,'manual',NULL),\
         ('assignment-revoked','revokeduser','employee','[]','company',NULL,0,2000000000000,100,2,'holding',NULL,NULL,'manual',NULL),\
         ('assignment-foreign','foreign','it_admin','[]','foreign',NULL,0,2000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
         INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES \
         ('session-1','actor','company','assignment-actor',1,9,1900000000000,0),\
         ('session-branch','branchmgr','company','assignment-branchmgr',1,3,1900000000000,0),\
         ('session-revoked','revokeduser','company','assignment-revoked',2,1,1900000000000,0),\
         ('session-foreign','foreign','foreign','assignment-foreign',1,1,1900000000000,0);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_control(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO \"user\"(id,name,email,\"emailVerified\",\"createdAt\",\"updatedAt\") VALUES \
         ('actor','Ada Synthetic','ada@example.test',1,100,100),\
         ('target','Target User','target@example.test',1,100,100),\
         ('owner','Owner User','owner@example.test',1,100,100),\
         ('branchmgr','Branch Manager','branchmgr@example.test',1,100,100),\
         ('revokeduser','Revoked User','revokeduser@example.test',1,100,100),\
         ('foreign','Foreign User','foreign@example.test',1,100,100);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn setup(holding: &DatabasePool, control: &DatabasePool) {
    migrate(holding, MigrationTrack::HoldingWrite).await;
    migrate(control, MigrationTrack::Control).await;
    seed_holding(holding).await;
    seed_control(control).await;
}

async fn entries(
    holding: &DatabasePool,
    control: &DatabasePool,
    actor: AccessActor,
    node: Option<&str>,
    q: &str,
    cursor: Option<&str>,
) -> Result<Value, BusinessError> {
    if !actor.has("iam.read") {
        return Err(forbidden());
    }
    let port = PeopleAccessData::bind(holding.clone(), control.clone());
    let data = port.data(&actor).await?;
    access_entries(&data, node, q, cursor)
}

async fn detail(
    holding: &DatabasePool,
    control: &DatabasePool,
    actor: AccessActor,
    id: &str,
) -> Result<Value, BusinessError> {
    if !actor.has("iam.read") {
        return Err(forbidden());
    }
    let port = PeopleAccessData::bind(holding.clone(), control.clone());
    let data = port.data(&actor).await?;
    access_detail(&data, id)
}

async fn workspace(
    pool: &DatabasePool,
    actor: AssignmentActor,
) -> Result<Value, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run::<Value, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            Box::pin(async move {
                let mut repository = PgIdentityAssignments::new(connection);
                assignment_workspace(&mut repository, &actor, NOW).await
            })
        })
        .await
}

fn derived(workspace: &Value, id: &str) -> Option<Value> {
    workspace["assignments"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["id"] == id).cloned())
}

fn item_ids(page: &Value) -> Vec<String> {
    page["items"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row["id"].as_str().map(ToOwned::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn with_databases<F, Fut>(test: F)
where
    F: FnOnce(DatabasePool, DatabasePool) -> Fut,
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
        let mut pools = Vec::new();
        for (prefix, label) in [
            ("erpx_dev_rust_itexit_", "erpx-rust-it-exit-test"),
            ("erpx_dev_rust_itexitctl_", "erpx-rust-it-exit-control-test"),
        ] {
            let name = format!("{prefix}{token}");
            let lease = format!("{label}:{token}");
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
            let config =
                DatabaseConfig::from_options(admin_options.clone().database(&name)).unwrap();
            let pool = connect_pool(
                &config,
                PoolLimits {
                    max_connections: 4,
                    acquire_timeout: Duration::from_secs(5),
                },
            )
            .await
            .unwrap();
            pools.push((name, lease, pool));
        }
        let mut pools = pools.into_iter();
        let (_, _, holding) = pools.next().unwrap();
        let (_, _, control) = pools.next().unwrap();
        test(holding.clone(), control.clone()).await;
        holding.close().await;
        control.close().await;
        for (name, lease, _) in [
            (
                format!("erpx_dev_rust_itexit_{token}"),
                format!("erpx-rust-it-exit-test:{token}"),
                (),
            ),
            (
                format!("erpx_dev_rust_itexitctl_{token}"),
                format!("erpx-rust-it-exit-control-test:{token}"),
                (),
            ),
        ] {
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
        }
    });
}

#[test]
fn entries_read_allowed_denied_missing_and_reread() {
    with_databases(|holding, control| {
        Box::pin(async move {
            setup(&holding, &control).await;
            let allowed = holding_access_actor();
            let first = entries(&holding, &control, allowed.clone(), None, "", None)
                .await
                .unwrap();
            let ids = item_ids(&first);
            for id in [
                "person:person-actor",
                "person:person-target",
                "person:person-two",
            ] {
                assert!(ids.iter().any(|seen| seen == id), "missing {id}");
            }
            assert!(!ids.iter().any(|seen| seen.contains("foreign")));
            assert_eq!(first["total"].as_i64().unwrap(), ids.len() as i64);
            assert_eq!(first["nextCursor"], Value::Null);
            let target = first["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["id"] == "person:person-target")
                .unwrap();
            assert_eq!(target["kind"], "person");
            assert_eq!(target["label"], "Target Person");
            assert_eq!(target["email"], "target@example.test");
            assert_eq!(target["userId"], "target");
            assert_eq!(target["personId"], "person-target");
            assert_eq!(target["status"], "active");
            assert_eq!(target["accessStatus"], "Active ERPX access");
            let reread = entries(&holding, &control, allowed.clone(), None, "", None)
                .await
                .unwrap();
            assert_eq!(reread, first);
            let searched = entries(&holding, &control, allowed.clone(), None, "target", None)
                .await
                .unwrap();
            assert_eq!(item_ids(&searched), ["person:person-target"]);
            let branch_actor = access_actor(
                "company",
                "branchmgr",
                "assignment-branchmgr",
                &["iam.read"],
                "branch",
                Some("branch"),
            );
            let branch = entries(&holding, &control, branch_actor, None, "", None)
                .await
                .unwrap();
            let branch_ids = item_ids(&branch);
            assert!(branch_ids.iter().any(|seen| seen == "person:person-target"));
            assert!(branch_ids.iter().any(|seen| seen == "person:person-actor"));
            assert!(!branch_ids.iter().any(|seen| seen == "person:person-two"));
            denied_business(
                entries(
                    &holding,
                    &control,
                    access_actor("company", "actor", "assignment-actor", &[], "holding", None),
                    None,
                    "",
                    None,
                )
                .await,
                "PERMISSION_REQUIRED",
                FailureKind::Forbidden,
            );
            denied_business(
                entries(
                    &holding,
                    &control,
                    access_actor(
                        "company",
                        "actor",
                        "assignment-actor",
                        &["people.read"],
                        "holding",
                        None,
                    ),
                    None,
                    "",
                    None,
                )
                .await,
                "PERMISSION_REQUIRED",
                FailureKind::Forbidden,
            );
            denied_business(
                entries(
                    &holding,
                    &control,
                    allowed.clone(),
                    Some("bogus-node"),
                    "",
                    None,
                )
                .await,
                "ACCESS_OBJECT_NOT_FOUND",
                FailureKind::NotFound,
            );
            for foreign_node in ["foreign", "foreign-branch"] {
                denied_business(
                    entries(
                        &holding,
                        &control,
                        allowed.clone(),
                        Some(foreign_node),
                        "",
                        None,
                    )
                    .await,
                    "ACCESS_OBJECT_NOT_FOUND",
                    FailureKind::NotFound,
                );
            }
            let after_denied = entries(&holding, &control, allowed.clone(), None, "", None)
                .await
                .unwrap();
            assert_eq!(after_denied, first);
            denied_business(
                entries(
                    &holding,
                    &control,
                    allowed.clone(),
                    None,
                    "",
                    Some("bogus!!"),
                )
                .await,
                "INVALID_CURSOR",
                FailureKind::InvalidInput,
            );
            let foreign_actor = access_actor(
                "foreign",
                "foreign",
                "assignment-foreign",
                &["iam.read"],
                "holding",
                None,
            );
            let foreign = entries(&holding, &control, foreign_actor, None, "", None)
                .await
                .unwrap();
            assert_eq!(item_ids(&foreign), ["person:foreign-person"]);
            denied_business(
                entries(
                    &holding,
                    &control,
                    access_actor(
                        "ghost",
                        "ghost",
                        "assignment-ghost",
                        &["iam.read"],
                        "holding",
                        None,
                    ),
                    None,
                    "",
                    None,
                )
                .await,
                "ACCESS_OBJECT_NOT_FOUND",
                FailureKind::NotFound,
            );
            sqlx::query(
                "UPDATE hr_people SET legal_name='Target Person Renamed' WHERE id='person-target'",
            )
            .execute(holding.raw())
            .await
            .unwrap();
            let renamed = entries(&holding, &control, allowed, None, "renamed", None)
                .await
                .unwrap();
            assert_eq!(item_ids(&renamed), ["person:person-target"]);
            assert_eq!(renamed["items"][0]["label"], "Target Person Renamed");
        })
    });
}

#[test]
fn entry_detail_read_allowed_denied_missing_and_reread() {
    with_databases(|holding, control| {
        Box::pin(async move {
            setup(&holding, &control).await;
            let allowed = holding_access_actor();
            let first = detail(&holding, &control, allowed.clone(), "person:person-target")
                .await
                .unwrap();
            assert_eq!(first["entry"]["id"], "person:person-target");
            assert_eq!(first["entry"]["label"], "Target Person");
            assert_eq!(first["entry"]["userId"], "target");
            assert_eq!(first["entry"]["personId"], "person-target");
            assert_eq!(first["entry"]["accessStatus"], "Active ERPX access");
            let assignments = first["assignments"].as_array().unwrap();
            assert_eq!(assignments.len(), 2);
            let target = assignments
                .iter()
                .find(|row| row["id"] == "assignment-target")
                .unwrap();
            assert_eq!(target["user_id"], "target");
            assert_eq!(target["role"], "employee");
            assert_eq!(target["scope_kind"], "holding");
            assert_eq!(target["version"], 1);
            assert_eq!(target["active"], true);
            assert!(
                assignments
                    .iter()
                    .any(|row| row["id"] == "assignment-branch")
            );
            assert!(first["linked"].as_array().unwrap().is_empty());
            assert!(first["memberships"].as_array().unwrap().is_empty());
            let reread = detail(&holding, &control, allowed.clone(), "person:person-target")
                .await
                .unwrap();
            assert_eq!(reread, first);
            denied_business(
                detail(
                    &holding,
                    &control,
                    access_actor("company", "actor", "assignment-actor", &[], "holding", None),
                    "person:person-target",
                )
                .await,
                "PERMISSION_REQUIRED",
                FailureKind::Forbidden,
            );
            for missing_id in ["person:missing", "person:foreign-person", ""] {
                denied_business(
                    detail(&holding, &control, allowed.clone(), missing_id).await,
                    "ACCESS_OBJECT_NOT_FOUND",
                    FailureKind::NotFound,
                );
            }
            denied_business(
                detail(
                    &holding,
                    &control,
                    access_actor(
                        "ghost",
                        "ghost",
                        "assignment-ghost",
                        &["iam.read"],
                        "holding",
                        None,
                    ),
                    "person:person-target",
                )
                .await,
                "ACCESS_OBJECT_NOT_FOUND",
                FailureKind::NotFound,
            );
            let foreign_actor = access_actor(
                "foreign",
                "foreign",
                "assignment-foreign",
                &["iam.read"],
                "holding",
                None,
            );
            let foreign = detail(&holding, &control, foreign_actor, "person:foreign-person")
                .await
                .unwrap();
            assert_eq!(foreign["entry"]["label"], "Foreign Person");
            assert_eq!(foreign["assignments"].as_array().unwrap().len(), 1);
            assert_eq!(foreign["assignments"][0]["id"], "assignment-foreign");
            sqlx::query(
                "UPDATE hr_people SET legal_name='Target Person Renamed' WHERE id='person-target'",
            )
            .execute(holding.raw())
            .await
            .unwrap();
            let renamed = detail(&holding, &control, allowed, "person:person-target")
                .await
                .unwrap();
            assert_eq!(renamed["entry"]["label"], "Target Person Renamed");
            assert_eq!(
                renamed["assignments"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|row| row["id"].as_str().unwrap())
                    .collect::<Vec<_>>(),
                assignments
                    .iter()
                    .map(|row| row["id"].as_str().unwrap())
                    .collect::<Vec<_>>()
            );
        })
    });
}

#[test]
fn assignments_read_allowed_denied_missing_and_reread() {
    with_databases(|holding, control| {
        Box::pin(async move {
            setup(&holding, &control).await;
            let allowed = holding_assignment_actor();
            let first = workspace(&holding, allowed.clone()).await.unwrap();
            let rows = first["assignments"].as_array().unwrap();
            assert_eq!(
                rows.iter()
                    .map(|row| row["id"].as_str().unwrap())
                    .collect::<Vec<_>>(),
                [
                    "assignment-actor",
                    "assignment-branchmgr",
                    "assignment-owner",
                    "assignment-revoked",
                    "assignment-branch",
                    "assignment-target",
                ]
            );
            assert!(rows.iter().all(|row| row["company_id"] == "company"));
            let target = rows
                .iter()
                .find(|row| row["id"] == "assignment-target")
                .unwrap();
            assert_eq!(target["user_id"], "target");
            assert_eq!(target["role"], "employee");
            assert_eq!(target["scope_kind"], "holding");
            assert_eq!(target["version"], 1);
            assert_eq!(target["active"], true);
            assert_eq!(target["identity_status"], "active");
            assert_eq!(target["login_policy"], "local");
            let revoked = rows
                .iter()
                .find(|row| row["id"] == "assignment-revoked")
                .unwrap();
            assert_eq!(revoked["active"], false);
            let roles = first["roles"].as_array().unwrap();
            for role in ["employee", "holding_owner", "it_admin"] {
                assert!(
                    roles.iter().any(|row| row["id"] == role),
                    "missing role {role}"
                );
            }
            assert_eq!(first["evaluatedAt"], NOW);
            assert_eq!(first["currentAssignmentId"], "assignment-actor");
            assert_eq!(first["currentUserId"], "actor");
            assert_eq!(first["scopeKind"], "holding");
            let reread = workspace(&holding, allowed.clone()).await.unwrap();
            assert_eq!(reread, first);
            let picked = derived(&first, "assignment-target").unwrap();
            assert_eq!(picked, *target);
            assert_eq!(derived(&first, "assignment-missing"), None);
            assert_eq!(derived(&first, "assignment-foreign"), None);
            let branch_actor = assignment_actor(
                "branchmgr",
                "session-branch",
                "assignment-branchmgr",
                "company",
                "branch",
                Some("branch-1"),
                "it_admin",
                99,
                1,
                3,
                &["iam.read"],
            );
            let branch = workspace(&holding, branch_actor).await.unwrap();
            assert_eq!(
                branch["assignments"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|row| row["id"].as_str().unwrap())
                    .collect::<Vec<_>>(),
                ["assignment-branchmgr", "assignment-branch"]
            );
            assert_eq!(branch["scopeKind"], "branch");
            assert_eq!(branch["scopeNodeId"], "branch-1");
            let foreign_actor = assignment_actor(
                "foreign",
                "session-foreign",
                "assignment-foreign",
                "foreign",
                "holding",
                None,
                "it_admin",
                99,
                1,
                1,
                &["iam.read"],
            );
            let foreign = workspace(&holding, foreign_actor).await.unwrap();
            assert_eq!(
                foreign["assignments"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|row| row["id"].as_str().unwrap())
                    .collect::<Vec<_>>(),
                ["assignment-foreign"]
            );
            let mut no_perm = allowed.clone();
            no_perm.permissions = Vec::new();
            denied(
                workspace(&holding, no_perm).await,
                "PERMISSION_REQUIRED",
                FailureKind::Forbidden,
            );
            let mut expired = allowed.clone();
            expired.expires_at = NOW;
            denied(
                workspace(&holding, expired).await,
                "WORK_CONTEXT_CHANGED",
                FailureKind::Conflict,
            );
            let revoked_actor = assignment_actor(
                "revokeduser",
                "session-revoked",
                "assignment-revoked",
                "company",
                "holding",
                None,
                "employee",
                1,
                1,
                1,
                &["iam.read"],
            );
            denied(
                workspace(&holding, revoked_actor).await,
                "IAM_ACCESS_CHANGED",
                FailureKind::Conflict,
            );
            let ghost_actor = assignment_actor(
                "ghost",
                "session-ghost",
                "assignment-ghost",
                "ghost",
                "holding",
                None,
                "employee",
                1,
                1,
                1,
                &["iam.read"],
            );
            denied(
                workspace(&holding, ghost_actor).await,
                "IAM_ACCESS_CHANGED",
                FailureKind::Conflict,
            );
            sqlx::query("UPDATE assignments SET modules_json='[\"collaboration\"]' WHERE id='assignment-target'")
                .execute(holding.raw())
                .await
                .unwrap();
            let updated = workspace(&holding, allowed).await.unwrap();
            assert_eq!(
                updated["assignments"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|row| row["id"].as_str().unwrap())
                    .collect::<Vec<_>>(),
                rows.iter()
                    .map(|row| row["id"].as_str().unwrap())
                    .collect::<Vec<_>>()
            );
            assert_eq!(
                derived(&updated, "assignment-target").unwrap()["modules_json"],
                "[\"collaboration\"]"
            );
        })
    });
}
