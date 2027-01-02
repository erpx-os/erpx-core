#![allow(dead_code)]
#[path = "../../support/rust-effective-authority.rs"]
mod auth;
use auth::{input, proof, setup};
use erpx_assets_server::public::asset_register::{
    AssetActor, PgAssetRegister, asset_detail, asset_workspace,
};
use erpx_identity_access_server::public::effective_authority::{
    HoldingWorkSourcePreparation, WorkAuthorizationRequest,
};
use erpx_maintenance_server::public::read::{
    MaintenanceReadActor, PgMaintenanceRead, maintenance_detail, maintenance_workspace,
    read_maintenance_detail, read_maintenance_workspace,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PgWorkFuture,
    PoolLimits, TransactionOptions, connect_pool, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, RecordId, TimestampMillis, UserId,
};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

const NOW: i64 = 1_800_000_000_000;

fn denied<T>(result: &Result<T, PgTransactionError<BusinessError>>, code: &str, kind: FailureKind) {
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

async fn migrate_hold(pool: &DatabasePool) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
}

fn with_database_pair<F, Fut>(test: F)
where
    F: FnOnce(DatabasePool, DatabasePool) -> Fut,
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
        let mut pools = Vec::new();
        let mut leases = Vec::new();
        for kind in ["ctrl", "hold"] {
            let name = format!("erpx_dev_rust_assetsexit_{kind}_{token}");
            let lease = format!("erpx-rust-assets-exit-test:{kind}:{token}");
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
            pools.push(pool);
            leases.push((name, lease));
        }
        let mut pools = pools.into_iter();
        let ctrl = pools.next().unwrap();
        let hold = pools.next().unwrap();
        test(ctrl.clone(), hold.clone()).await;
        ctrl.close().await;
        hold.close().await;
        for (name, lease) in &leases {
            let ownership = sqlx::query(
                "SELECT pg_get_userbyid(datdba)::text owner,shobj_description(oid,'pg_database') lease FROM pg_database WHERE datname=$1",
            )
            .bind(name)
            .fetch_one(&mut admin)
            .await
            .unwrap();
            assert_eq!(ownership.get::<String, _>("owner"), "erpx_test_admin");
            assert_eq!(ownership.get::<String, _>("lease"), *lease);
        }
        for (name, _) in &leases {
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

async fn seed_asset_world(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES\
         ('company','company','company','Synthetic Company',NULL,'company',NULL,'active'),\
         ('branch','branch','branch','Synthetic Branch','company','company',NULL,'active'),\
         ('department','department','department','Synthetic Department','branch','company','branch','active'),\
         ('company-b','company','company-b','Foreign Company',NULL,'company-b',NULL,'active'),\
         ('branch-b','branch','branch-b','Foreign Branch','company-b','company-b',NULL,'active'),\
         ('department-b','department','department-b','Foreign Department','branch-b','company-b','branch-b','active');\
         INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at) VALUES\
         ('person-1','user-1','company','Custodian One','TH','active','fixture',0,0),\
         ('person-2','user-2','company','Reviewer Two','TH','active','fixture',0,0),\
         ('person-3','user-3','company-b','Foreign Person','TH','active','fixture',0,0);\
         INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) VALUES\
         ('engagement-1','person-1','company','employee','salaried','active','2020-01-01','Custodian','THB','fixture',0,0),\
         ('engagement-2','person-2','company','employee','salaried','active','2020-01-01','Reviewer','THB','fixture',0,0);\
         INSERT INTO finance_charts(id,company_id,name,base_currency,status,created_by,created_at,updated_at) VALUES('chart-1','company','Synthetic Chart','THB','active','fixture',0,0);\
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,state,created_at) VALUES('period-1','company','2026','2026-01-01','2026-12-31','open',0);\
         INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,created_at,updated_at) VALUES\
         ('account-1','chart-1','company','1000','Asset','asset',0,0),\
         ('account-2','chart-1','company','2000','Proceeds','asset',0,0),\
         ('account-3','chart-1','company','3000','Gain','other_income',0,0),\
         ('account-4','chart-1','company','4000','Loss','other_expense',0,0);\
         INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,status,created_by,created_at,updated_at) VALUES('journal-1','company','chart-1','period-1','J-1','2026-06-01','THB','posted','fixture',0,0);\
         INSERT INTO finance_assets(id,company_id,asset_number,name,account_id,cost_minor,useful_life_months,in_service_date,status,currency,version,activation_journal_id,created_by,created_at,updated_at) VALUES\
         ('finance-1','company','FA-1','Finance Asset','account-1',1000,12,'2026-01-01','in_service','THB',2,'journal-1','fixture',0,0),\
         ('finance-2','company','FA-2','Finance Asset Two','account-1',1000,12,'2026-01-01','in_service','THB',1,NULL,'fixture',0,0),\
         ('finance-foreign','company-b','FA-F','Foreign Finance Asset','account-1',1000,12,'2026-01-01','in_service','THB',1,NULL,'fixture',0,0);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    insert_asset(
        pool,
        "asset-a",
        "company",
        "branch",
        Some("department"),
        0,
        None,
    )
    .await;
    insert_asset(pool, "asset-b", "company", "branch-b", None, 0, None).await;
    insert_asset(
        pool,
        "asset-fin",
        "company",
        "branch",
        None,
        1000,
        Some(("finance-1", 2)),
    )
    .await;
    insert_asset(
        pool,
        "asset-foreign",
        "company-b",
        "branch-b",
        None,
        0,
        None,
    )
    .await;
    sqlx::query(
        "INSERT INTO maintenance_work_orders(id,company_id,branch_id,department_id,asset_id,title,priority,status,owner_id,created_by,created_at,updated_at) \
         VALUES('work-a','company','branch','department','asset-a','Synthetic work','normal','scheduled','user-1','fixture',0,0)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn insert_asset(
    pool: &DatabasePool,
    id: &str,
    company: &str,
    branch: &str,
    department: Option<&str>,
    cost_minor: i64,
    finance_asset_id: Option<(&str, i64)>,
) {
    sqlx::query(
        "INSERT INTO operational_assets(id,company_id,branch_id,department_id,code,name,category,currency,cost_minor,acquired_date,finance_asset_id,finance_asset_version,created_by,created_at,updated_at) \
         VALUES($1,$2,$3,$4,$1,concat('Asset ',$1),'equipment','THB',$5,'2026-01-01',$6,$7,'fixture',0,0)",
    )
    .bind(id)
    .bind(company)
    .bind(branch)
    .bind(department)
    .bind(cost_minor)
    .bind(finance_asset_id.map(|value| value.0))
    .bind(finance_asset_id.map(|value| value.1))
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO operational_asset_events(id,asset_id,version,action,actor_id,reason,condition,lifecycle_status,placement,custodian_id,created_at)          VALUES($1,$2,1,'register','fixture','Asset registered','good','registered',NULL,NULL,0)",
    )
    .bind(format!("event-{id}"))
    .bind(id)
    .execute(pool.raw())
    .await
    .unwrap();
    if let Some((finance_asset_id, finance_asset_version)) = finance_asset_id {
        sqlx::query(
            "INSERT INTO operational_asset_finance_links(id,asset_id,finance_asset_id,asset_version,finance_asset_version,cost_minor,currency,reason,created_by,created_at) \
             VALUES($1,$2,$3,1,$4,$5,'THB','Fixture link','fixture',0)",
        )
        .bind(format!("link-{id}"))
        .bind(id)
        .bind(finance_asset_id)
        .bind(finance_asset_version)
        .bind(cost_minor)
        .execute(pool.raw())
        .await
        .unwrap();
    }
}

fn asset_actor(
    user: &str,
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
    permissions: &[&str],
    modules: &[&str],
) -> AssetActor {
    AssetActor {
        user_id: UserId::new(user).unwrap(),
        company_id: CompanyId::new(company).unwrap(),
        branch_id: branch.map(|value| RecordId::new(value).unwrap()),
        department_id: department.map(|value| RecordId::new(value).unwrap()),
        permissions: permissions.iter().map(|v| (*v).to_owned()).collect(),
        modules: modules.iter().map(|v| (*v).to_owned()).collect(),
    }
}

fn full_asset_actor(company: &str, branch: Option<&str>, department: Option<&str>) -> AssetActor {
    asset_actor(
        "user-1",
        company,
        branch,
        department,
        &[
            "records.read",
            "records.write",
            "records.review",
            "finance.read",
            "finance.write",
        ],
        &["assets", "maintenance"],
    )
}

async fn assets_list(
    pool: &DatabasePool,
    actor: AssetActor,
) -> Result<
    erpx_assets_server::public::asset_register::AssetWorkspace,
    PgTransactionError<BusinessError>,
> {
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            Box::pin(async move {
                let mut repo = PgAssetRegister::new(connection, actor.clone());
                asset_workspace(&actor, &mut repo).await
            })
        })
        .await
}

async fn assets_detail(
    pool: &DatabasePool,
    actor: AssetActor,
    id: &str,
) -> Result<
    erpx_assets_server::public::asset_register::AssetDetail,
    PgTransactionError<BusinessError>,
> {
    let id = id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let id = id.clone();
            Box::pin(async move {
                let mut repo = PgAssetRegister::new(connection, actor.clone());
                asset_detail(&actor, &mut repo, &id).await
            })
        })
        .await
}

#[test]
fn assets_list_read_allowed_denied_missing_and_reread() {
    with_database_pair(|_ctrl, pool| {
        Box::pin(async move {
            migrate_hold(&pool).await;
            seed_asset_world(&pool).await;
            let actor = full_asset_actor("company", None, None);
            let first = assets_list(&pool, actor.clone()).await.unwrap();
            let ids: Vec<&str> = first.items.iter().map(|a| a.id.as_str()).collect();
            assert_eq!(ids, ["asset-a", "asset-b", "asset-fin"]);
            let a = &first.items[0];
            assert_eq!(a.code, "asset-a");
            assert_eq!(a.name, "Asset asset-a");
            assert_eq!(a.category, "equipment");
            assert_eq!(a.currency, "THB");
            assert_eq!(a.cost_minor, 0);
            assert_eq!(a.condition, "good");
            assert_eq!(a.lifecycle_status, "registered");
            assert_eq!(a.version, 1);
            assert_eq!(a.branch_id, "branch");
            assert_eq!(a.department_id.as_deref(), Some("department"));
            assert!(a.custodian_name.is_none());
            assert!(a.can_review);
            let fin = &first.items[2];
            assert_eq!(fin.finance_asset_id.as_deref(), Some("finance-1"));
            assert_eq!(fin.finance_asset_version, Some(2));
            assert_eq!(fin.cost_minor, 1000);
            let people: Vec<&str> = first.people.iter().map(|p| p.id.as_str()).collect();
            assert_eq!(people, ["user-1", "user-2"]);
            let nodes: std::collections::BTreeSet<&str> =
                first.nodes.iter().map(|n| n.id.as_str()).collect();
            assert!(nodes.contains("branch"));
            assert!(!nodes.contains("branch-b"));
            assert!(!nodes.contains("department-b"));
            assert!(nodes.contains("department"));
            let candidates: Vec<&str> =
                first.finance_assets.iter().map(|f| f.id.as_str()).collect();
            assert_eq!(candidates, ["finance-2"]);
            assert!(first.can_create && first.can_link_finance);
            assert_eq!(first.actor_id, "user-1");
            let second = assets_list(&pool, actor.clone()).await.unwrap();
            assert_eq!(
                serde_json::to_value(&second).unwrap(),
                serde_json::to_value(&first).unwrap()
            );
            let branch = assets_list(&pool, full_asset_actor("company", Some("branch-b"), None))
                .await
                .unwrap();
            let branch_ids: Vec<&str> = branch.items.iter().map(|a| a.id.as_str()).collect();
            assert_eq!(branch_ids, ["asset-b"]);
            let dept = assets_list(&pool, full_asset_actor("company", None, Some("department")))
                .await
                .unwrap();
            let dept_ids: Vec<&str> = dept.items.iter().map(|a| a.id.as_str()).collect();
            assert_eq!(dept_ids, ["asset-a"]);
            let foreign = assets_list(&pool, full_asset_actor("company-b", None, None))
                .await
                .unwrap();
            let foreign_ids: Vec<&str> = foreign.items.iter().map(|a| a.id.as_str()).collect();
            assert_eq!(foreign_ids, ["asset-foreign"]);
            let ghost = assets_list(&pool, full_asset_actor("ghostco", None, None))
                .await
                .unwrap();
            assert!(ghost.items.is_empty());
            assert!(ghost.people.is_empty());
            assert!(ghost.nodes.is_empty());
            assert!(ghost.finance_assets.is_empty());
            let no_read = asset_actor(
                "user-1",
                "company",
                None,
                None,
                &["records.write"],
                &["assets"],
            );
            denied(
                &assets_list(&pool, no_read).await,
                "ASSETS_ACCESS_CHANGED",
                FailureKind::Forbidden,
            );
            let no_module = asset_actor(
                "user-1",
                "company",
                None,
                None,
                &["records.read"],
                &["finance"],
            );
            denied(
                &assets_list(&pool, no_module).await,
                "MODULE_FORBIDDEN",
                FailureKind::Forbidden,
            );
            sqlx::query(
                "UPDATE operational_assets SET name='Asset asset-a Renamed' WHERE id='asset-a'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let reread = assets_list(&pool, actor).await.unwrap();
            let reread_ids: Vec<&str> = reread.items.iter().map(|a| a.id.as_str()).collect();
            assert_eq!(reread_ids, ["asset-a", "asset-b", "asset-fin"]);
            assert_eq!(reread.items[0].name, "Asset asset-a Renamed");
            assert_eq!(reread.items[0].version, 1);
        })
    });
}

#[test]
fn assets_detail_read_allowed_denied_missing_and_reread() {
    with_database_pair(|_ctrl, pool| {
        Box::pin(async move {
            migrate_hold(&pool).await;
            seed_asset_world(&pool).await;
            let actor = full_asset_actor("company", None, None);
            let detail = assets_detail(&pool, actor.clone(), "asset-a")
                .await
                .unwrap();
            assert_eq!(detail.asset.id, "asset-a");
            assert_eq!(detail.asset.name, "Asset asset-a");
            assert!(detail.finance.is_none());
            assert_eq!(detail.history.len(), 1);
            assert_eq!(detail.history[0].action, "register");
            assert_eq!(detail.history[0].version, 1);
            assert_eq!(detail.history[0].actor_id, "fixture");
            assert_eq!(detail.maintenance.len(), 1);
            assert_eq!(detail.maintenance[0].id, "work-a");
            assert_eq!(detail.maintenance[0].title, "Synthetic work");
            assert_eq!(detail.maintenance[0].status, "scheduled");
            let assets_only = asset_actor(
                "user-1",
                "company",
                None,
                None,
                &[
                    "records.read",
                    "records.write",
                    "records.review",
                    "finance.read",
                    "finance.write",
                ],
                &["assets"],
            );
            let blind = assets_detail(&pool, assets_only, "asset-a").await.unwrap();
            assert_eq!(blind.asset.id, "asset-a");
            assert_eq!(blind.history.len(), 1);
            assert_eq!(blind.history[0].action, "register");
            assert!(blind.maintenance.is_empty());
            let fin_detail = assets_detail(&pool, actor.clone(), "asset-fin")
                .await
                .unwrap();
            let finance = fin_detail.finance.as_ref().unwrap();
            assert_eq!(finance.id, "finance-1");
            assert_eq!(finance.asset_number, "FA-1");
            assert_eq!(finance.status, "in_service");
            assert_eq!(finance.cost_minor, 1000);
            assert_eq!(finance.version, 2);
            let no_finance_actor = asset_actor(
                "user-1",
                "company",
                None,
                None,
                &["records.read", "records.write"],
                &["assets"],
            );
            let blind = assets_detail(&pool, no_finance_actor, "asset-fin")
                .await
                .unwrap();
            assert_eq!(blind.asset.id, "asset-fin");
            assert!(blind.finance.is_none());
            denied(
                &assets_detail(&pool, actor.clone(), "missing").await,
                "ASSET_NOT_FOUND",
                FailureKind::NotFound,
            );
            denied(
                &assets_detail(&pool, actor.clone(), "").await,
                "ASSET_NOT_FOUND",
                FailureKind::NotFound,
            );
            denied(
                &assets_detail(&pool, actor.clone(), "asset-foreign").await,
                "ASSET_NOT_FOUND",
                FailureKind::NotFound,
            );
            let foreign_actor = full_asset_actor("company-b", None, None);
            denied(
                &assets_detail(&pool, foreign_actor, "asset-a").await,
                "ASSET_NOT_FOUND",
                FailureKind::NotFound,
            );
            let branch_actor = full_asset_actor("company", Some("branch"), None);
            denied(
                &assets_detail(&pool, branch_actor, "asset-b").await,
                "ASSET_NOT_FOUND",
                FailureKind::NotFound,
            );
            let no_read = asset_actor(
                "user-1",
                "company",
                None,
                None,
                &["records.write"],
                &["assets"],
            );
            denied(
                &assets_detail(&pool, no_read, "asset-a").await,
                "ASSETS_ACCESS_CHANGED",
                FailureKind::Forbidden,
            );
            let second = assets_detail(&pool, actor.clone(), "asset-a")
                .await
                .unwrap();
            assert_eq!(
                serde_json::to_value(&second).unwrap(),
                serde_json::to_value(&detail).unwrap()
            );
            let event_update = sqlx::query(
                "UPDATE operational_asset_events SET reason='changed' WHERE asset_id='asset-a'",
            )
            .execute(pool.raw())
            .await;
            let event_err = event_update.unwrap_err();
            assert_eq!(
                event_err
                    .as_database_error()
                    .and_then(|e| e.code())
                    .as_deref(),
                Some("23514")
            );
            sqlx::query(
                "UPDATE operational_assets SET name='Asset asset-a Renamed' WHERE id='asset-a'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let reread = assets_detail(&pool, actor, "asset-a").await.unwrap();
            assert_eq!(reread.asset.name, "Asset asset-a Renamed");
            assert_eq!(reread.asset.version, 1);
            assert_eq!(reread.history.len(), 1);
            assert_eq!(reread.history[0].action, "register");
        })
    });
}

#[derive(Clone, Copy)]
struct ReadSources;

impl HoldingWorkSourcePreparation for ReadSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

fn work_request() -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        permission: "records.read".into(),
        module: Some("maintenance".into()),
        destination: "assets/maintenance".into(),
        api: false,
    }
}

async fn seed_work_world(pool: &DatabasePool) {
    sqlx::raw_sql("INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at)VALUES('worker','user','company','Synthetic Worker','TH','fixture',0,0);INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at)VALUES('engagement','worker','company','employee','salaried','active','2026-01-01','Synthetic Job','THB','fixture',0,0);INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy)VALUES('company','user','local:user','worker','active','local');INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','custom_native_authority',2,'[\"records.read\",\"records.write\",\"records.review\",\"module.maintenance.read\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);UPDATE iam_roles SET published_revision=2 WHERE id='custom_native_authority';UPDATE assignments SET modules_json='[\"maintenance\"]'WHERE id='grant';INSERT INTO operational_assets(id,company_id,branch_id,code,name,category,currency,created_by,created_at,updated_at)VALUES('work-asset','company','branch','SYN-WORK','Synthetic Work Asset','synthetic','THB','fixture',0,0);INSERT INTO operational_assets(id,company_id,branch_id,code,name,category,currency,created_by,created_at,updated_at)VALUES('work-asset-free','company','branch','SYN-FREE','Synthetic Free Asset','synthetic','THB','fixture',0,0);INSERT INTO operational_assets(id,company_id,branch_id,code,name,category,currency,created_by,created_at,updated_at)VALUES('work-asset-foreign','company-b','branch-b','SYN-FOREIGN','Foreign Work Asset','synthetic','THB','fixture',0,0);INSERT INTO maintenance_work_orders(id,company_id,branch_id,asset_id,title,priority,status,owner_id,created_by,created_at,updated_at)VALUES('work-a','company','branch','work-asset','Synthetic work','normal','in_progress','user','user',0,0);INSERT INTO maintenance_work_orders(id,company_id,branch_id,asset_id,title,priority,status,owner_id,created_by,created_at,updated_at)VALUES('work-foreign','company-b','branch-b','work-asset-foreign','Foreign work','normal','in_progress','user','user',0,0);INSERT INTO maintenance_work_events(id,work_order_id,version,action,actor_id,reason,status,owner_id,scheduled_at,downtime_started_at,downtime_ended_at,created_at)VALUES('work-event-a','work-a',1,'create','user','Synthetic work opened','in_progress','user',NULL,NULL,NULL,0)").execute(pool.raw()).await.unwrap();
}

fn maint_actor(permissions: &[&str], modules: &[&str], expires_at: i64) -> MaintenanceReadActor {
    MaintenanceReadActor {
        user_id: UserId::new("user").unwrap(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: Some(RecordId::new("branch").unwrap()),
        department_id: None,
        permissions: permissions.iter().map(|v| (*v).to_owned()).collect(),
        modules: modules.iter().map(|v| (*v).to_owned()).collect(),
        expires_at,
    }
}

#[test]
fn work_list_read_allowed_denied_missing_and_reread() {
    with_database_pair(|ctrl, hold| {
        Box::pin(async move {
            let (authorizer, clock) = setup(&ctrl, &hold).await;
            seed_work_world(&hold).await;
            let now = clock.now();
            authorizer
                .execute_with_sources(
                    "acme.example.test",
                    proof(),
                    input(),
                    work_request(),
                    ReadSources,
                    move |connection, current| {
                        Box::pin(async move {
                            let first =
                                read_maintenance_workspace(connection, current, now).await?;
                            let ids: Vec<&str> =
                                first.items.iter().map(|w| w.id.as_str()).collect();
                            assert_eq!(ids, ["work-a"]);
                            let work = &first.items[0];
                            assert_eq!(work.title, "Synthetic work");
                            assert_eq!(work.asset_id, "work-asset");
                            assert_eq!(work.asset_code, "SYN-WORK");
                            assert_eq!(work.asset_name, "Synthetic Work Asset");
                            assert_eq!(work.priority, "normal");
                            assert_eq!(work.status, "in_progress");
                            assert_eq!(work.owner_id, "user");
                            assert_eq!(work.owner_name.as_deref(), Some("Synthetic Worker"));
                            assert_eq!(work.owner_eligible, 1);
                            assert_eq!(work.can_review, 1);
                            assert_eq!(work.version, 1);
                            assert!(first.can_create);
                            let asset_ids: Vec<&str> =
                                first.assets.iter().map(|a| a.id.as_str()).collect();
                            assert_eq!(asset_ids, ["work-asset-free"]);
                            let people: Vec<&str> =
                                first.people.iter().map(|p| p.id.as_str()).collect();
                            assert_eq!(people, ["user"]);
                            assert!(first.nodes.iter().any(|n| n.id == "branch"));
                            let second =
                                read_maintenance_workspace(connection, current, now).await?;
                            assert_eq!(second.value(), first.value());
                            let mut repo = PgMaintenanceRead::new(&mut *connection, current, now);
                            let no_read = maint_actor(&["records.write"], &["maintenance"], NOW + 600_000);
                            denied(
                                &maintenance_workspace(&no_read, &mut repo, now).await,
                                "PERMISSION_REQUIRED",
                                FailureKind::Forbidden,
                            );
                            let no_module =
                                maint_actor(&["records.read"], &["finance"], NOW + 600_000);
                            denied(
                                &maintenance_workspace(&no_module, &mut repo, now).await,
                                "MODULE_FORBIDDEN",
                                FailureKind::Forbidden,
                            );
                            let expired = maint_actor(
                                &["records.read"],
                                &["maintenance"],
                                NOW,
                            );
                            denied(
                                &maintenance_workspace(&expired, &mut repo, now).await,
                                "WORK_CONTEXT_CHANGED",
                                FailureKind::Conflict,
                            );
                            denied(
                                &read_maintenance_workspace(
                                    connection,
                                    current,
                                    TimestampMillis::new(NOW + 3_600_001),
                                )
                                .await,
                                "WORK_CONTEXT_CHANGED",
                                FailureKind::Conflict,
                            );
                            sqlx::query(
                                "UPDATE maintenance_work_orders SET title='Synthetic work Renamed' WHERE id='work-a'",
                            )
                            .execute(&mut *connection)
                            .await?;
                            let reread =
                                read_maintenance_workspace(connection, current, now).await?;
                            let reread_ids: Vec<&str> =
                                reread.items.iter().map(|w| w.id.as_str()).collect();
                            assert_eq!(reread_ids, ["work-a"]);
                            assert_eq!(reread.items[0].title, "Synthetic work Renamed");
                            assert_eq!(reread.items[0].version, 1);
                            Ok(())
                        })
                    },
                )
                .await
                .unwrap();
        })
    });
}

#[test]
fn work_detail_read_allowed_denied_missing_and_reread() {
    with_database_pair(|ctrl, hold| {
        Box::pin(async move {
            let (authorizer, clock) = setup(&ctrl, &hold).await;
            seed_work_world(&hold).await;
            let now = clock.now();
            authorizer
                .execute_with_sources(
                    "acme.example.test",
                    proof(),
                    input(),
                    work_request(),
                    ReadSources,
                    move |connection, current| {
                        Box::pin(async move {
                            let first =
                                read_maintenance_detail(connection, current, "work-a", now)
                                    .await?;
                            assert_eq!(first.work.id, "work-a");
                            assert_eq!(first.work.title, "Synthetic work");
                            assert_eq!(first.work.asset_code, "SYN-WORK");
                            assert_eq!(first.work.status, "in_progress");
                            assert_eq!(first.history.len(), 1);
                            assert_eq!(first.history[0].action, "create");
                            assert_eq!(first.history[0].actor_id, "user");
                            assert_eq!(first.history[0].version, 1);
                            assert!(first.consumptions.is_empty());
                            assert_eq!(first.value()["work"]["status"], "in_progress");
                            denied(
                                &read_maintenance_detail(connection, current, "missing", now)
                                    .await,
                                "MAINTENANCE_WORK_NOT_FOUND",
                                FailureKind::NotFound,
                            );
                            denied(
                                &read_maintenance_detail(connection, current, "", now).await,
                                "MAINTENANCE_WORK_NOT_FOUND",
                                FailureKind::NotFound,
                            );
                            denied(
                                &read_maintenance_detail(
                                    connection,
                                    current,
                                    "work-foreign",
                                    now,
                                )
                                .await,
                                "MAINTENANCE_WORK_NOT_FOUND",
                                FailureKind::NotFound,
                            );
                            let mut repo = PgMaintenanceRead::new(&mut *connection, current, now);
                            let no_read = maint_actor(&["records.write"], &["maintenance"], NOW + 600_000);
                            denied(
                                &maintenance_detail(&no_read, &mut repo, "work-a", now).await,
                                "PERMISSION_REQUIRED",
                                FailureKind::Forbidden,
                            );
                            let no_module =
                                maint_actor(&["records.read"], &["finance"], NOW + 600_000);
                            denied(
                                &maintenance_detail(&no_module, &mut repo, "work-a", now).await,
                                "MODULE_FORBIDDEN",
                                FailureKind::Forbidden,
                            );
                            let expired =
                                maint_actor(&["records.read"], &["maintenance"], NOW);
                            denied(
                                &maintenance_detail(&expired, &mut repo, "work-a", now).await,
                                "WORK_CONTEXT_CHANGED",
                                FailureKind::Conflict,
                            );
                            let second =
                                read_maintenance_detail(connection, current, "work-a", now)
                                    .await?;
                            assert_eq!(second.value(), first.value());
                            sqlx::query(
                                "UPDATE maintenance_work_orders SET title='Synthetic work Renamed' WHERE id='work-a'",
                            )
                            .execute(&mut *connection)
                            .await?;
                            let reread =
                                read_maintenance_detail(connection, current, "work-a", now)
                                    .await?;
                            assert_eq!(reread.work.title, "Synthetic work Renamed");
                            assert_eq!(reread.work.version, 1);
                            assert_eq!(reread.history.len(), 1);
                            assert_eq!(reread.history[0].action, "create");
                            Ok(())
                        })
                    },
                )
                .await
                .unwrap();
        })
    });
}
