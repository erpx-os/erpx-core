use erpx_legal_server::public::legal_records::{
    LegalDetail, LegalExport, LegalRegister, LegalRegisterQuery, LegalRecordsActor,
    read_legal_detail, read_legal_export, read_legal_register,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgTransactionError, PoolLimits, connect_pool,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, HoldingId, UserId,
};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

fn denied<T: std::fmt::Debug>(result: Result<T, PgTransactionError<BusinessError>>, code: &str) {
    match result.unwrap_err() {
        PgTransactionError::Business(error) => assert_eq!(error.code, code),
        other => panic!("expected a business failure, got {other:?}"),
    }
}

fn actor(company: &str, user: &str, role: &str, permissions: &[&str]) -> LegalRecordsActor {
    LegalRecordsActor {
        holding_id: HoldingId::new("holding").unwrap(),
        holding_slug: "acme".into(),
        company_id: CompanyId::new(company).unwrap(),
        user_id: UserId::new(user).unwrap(),
        assignment_id: AssignmentId::new("assignment").unwrap(),
        branch_id: None,
        department_id: None,
        role: role.into(),
        permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
        actor_json: "{}".into(),
    }
}

fn editor() -> LegalRecordsActor {
    actor(
        "company",
        "editor-user",
        "legal_counsel",
        &[
            "legal.read",
            "legal.edit",
            "legal.export",
            "legal.hold",
            "legal.hold.release",
            "legal.share",
        ],
    )
}

fn foreign() -> LegalRecordsActor {
    actor(
        "foreign",
        "foreign-user",
        "legal_counsel",
        &["legal.read", "legal.edit", "legal.export"],
    )
}

fn query(kind: Option<&str>) -> LegalRegisterQuery {
    LegalRegisterQuery::parse(kind, "", "", 1, false).unwrap()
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

async fn setup(pool: &DatabasePool) {
    migrate(pool).await;
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,status)VALUES\
         ('company','company','acme','Synthetic Company',NULL,'company','active'),\
         ('foreign','company','foreign','Foreign Company',NULL,'foreign','active');\
         INSERT INTO legal_settings(company_id,enabled)VALUES('company',true),('foreign',true);\
         INSERT INTO legal_items(id,company_id,branch_id,department_id,kind,title,description,classification,country,jurisdiction,language,currency,timezone,priority,due_date,owner_id,created_by,state,version,created_at,updated_at)VALUES\
           ('contract-1','company',NULL,NULL,'contract','Service agreement','Current service agreement','internal','TH','Thailand','th','THB','Asia/Bangkok','normal',NULL,'editor-user','editor-user','draft',1,0,300),\
           ('matter-1','company',NULL,NULL,'matter','Renewal matter','Internal renewal matter','internal','TH','Thailand','th','THB','Asia/Bangkok','normal',NULL,'editor-user','editor-user','draft',1,0,250),\
           ('contract-approved','company',NULL,NULL,'contract','Approved agreement','Approved service agreement','internal','TH','Thailand','th','THB','Asia/Bangkok','normal',NULL,'editor-user','editor-user','approved',1,0,200),\
           ('secret-contract','company',NULL,NULL,'contract','Secret agreement','Related confidential agreement','confidential','TH','Thailand','th','THB','Asia/Bangkok','normal',NULL,'editor-user','editor-user','draft',1,0,150),\
           ('request-1','company',NULL,NULL,'request','Requester question','Confidential question','confidential','TH','Thailand','th','THB','Asia/Bangkok','normal',NULL,'requester-user','requester-user','draft',1,0,100),\
           ('foreign-contract','foreign',NULL,NULL,'contract','Foreign agreement','Other Company','internal','TH','Thailand','th','THB','Asia/Bangkok','normal',NULL,'editor-user','editor-user','draft',1,0,300);\
         INSERT INTO legal_contracts(item_id,data)VALUES\
           ('contract-1','{\"contractType\":\"service\"}'),\
           ('contract-approved','{\"contractType\":\"service\"}'),\
           ('secret-contract','{\"contractType\":\"service\"}'),\
           ('foreign-contract','{\"contractType\":\"service\"}');\
         INSERT INTO legal_matters(item_id,data)VALUES('matter-1','{\"matterType\":\"renewal\"}');\
         INSERT INTO legal_requests(item_id,data)VALUES('request-1','{\"requestType\":\"advice\"}');\
         INSERT INTO legal_members(item_id,user_id,access)VALUES\
           ('contract-1','editor-user','edit'),\
           ('contract-approved','editor-user','edit'),\
           ('matter-1','editor-user','edit'),\
           ('request-1','requester-user','edit'),\
           ('secret-contract','secret-user','edit');\
         INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,body,locked,created_by,created_at)VALUES\
           ('contract-1-v1','contract-1',1,'Agreement','text/plain',repeat('a',64),11,'First text',false,'editor-user',0),\
           ('foreign-doc-1','foreign-contract',1,'Foreign agreement','text/plain',repeat('b',64),11,'Foreign text',false,'editor-user',0);",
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
        let name = format!("erpx_dev_rust_legexit_{token}");
        let lease = format!("erpx-rust-legal-exit-test:{token}");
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

fn ids(register: &LegalRegister) -> Vec<&str> {
    register.records.iter().map(|row| row.id.as_str()).collect()
}

#[test]
fn register_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let all = read_legal_register(&pool, &editor(), query(None))
                .await
                .unwrap();
            assert_eq!(ids(&all), vec!["contract-1", "matter-1", "contract-approved"]);
            assert_eq!(all.total, 3);
            assert_eq!(all.page, 1);
            assert!(all.enabled);
            assert!(all.can_edit && all.can_hold && all.can_release_hold && all.can_share);
            let main = all.records.iter().find(|row| row.id == "contract-1").unwrap();
            assert_eq!(main.kind, "contract");
            assert_eq!(main.title, "Service agreement");
            assert_eq!(main.state, "draft");
            assert_eq!(main.version, 1);
            assert_eq!(main.updated_at, 300);
            assert!(all.counts.iter().any(|row| row.state == "draft" && row.count == 2));
            assert!(all.counts.iter().any(|row| row.state == "approved" && row.count == 1));
            let contracts = read_legal_register(&pool, &editor(), query(Some("contract")))
                .await
                .unwrap();
            assert_eq!(ids(&contracts), vec!["contract-1", "contract-approved"]);
            assert_eq!(contracts.total, 2);
            let matters = read_legal_register(&pool, &editor(), query(Some("matter")))
                .await
                .unwrap();
            assert_eq!(ids(&matters), vec!["matter-1"]);
            let requests = read_legal_register(&pool, &editor(), query(Some("request")))
                .await
                .unwrap();
            assert!(requests.records.is_empty());
            assert_eq!(requests.total, 0);
            let requester = actor(
                "company",
                "requester-user",
                "legal_requester",
                &["legal.read", "legal.edit"],
            );
            let own = read_legal_register(&pool, &requester, query(Some("request")))
                .await
                .unwrap();
            assert_eq!(ids(&own), vec!["request-1"]);
            let reread = read_legal_register(&pool, &editor(), query(None))
                .await
                .unwrap();
            assert_eq!(
                serde_json::to_string(&reread).unwrap(),
                serde_json::to_string(&all).unwrap()
            );
            let foreign_rows =
                read_legal_register(&pool, &foreign(), query(Some("contract")))
                    .await
                    .unwrap();
            assert_eq!(ids(&foreign_rows), vec!["foreign-contract"]);
            let ghost = actor("ghost", "editor-user", "legal_counsel", &["legal.read"]);
            let ghost_rows = read_legal_register(&pool, &ghost, query(None))
                .await
                .unwrap();
            assert!(ghost_rows.records.is_empty());
            assert_eq!(ghost_rows.total, 0);
            assert!(!ghost_rows.enabled);
            denied(
                read_legal_register(
                    &pool,
                    &actor("company", "editor-user", "legal_counsel", &[]),
                    query(None),
                )
                .await,
                "PERMISSION_REQUIRED",
            );
            match LegalRegisterQuery::parse(Some("bogus"), "", "", 1, false) {
                Err(error) => {
                    assert_eq!(error.code, "LEGAL_KIND_INVALID");
                    assert_eq!(error.kind, FailureKind::InvalidInput);
                }
                Ok(_) => panic!("bogus kind must fail"),
            }
            match LegalRegisterQuery::parse(None, "", "", 0, false) {
                Err(error) => assert_eq!(error.code, "LEGAL_PAGE_INVALID"),
                Ok(_) => panic!("page zero must fail"),
            }
            sqlx::query(
                "UPDATE legal_items SET title='Service agreement renamed',updated_at=400 WHERE id='contract-1'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let after = read_legal_register(&pool, &editor(), query(Some("contract")))
                .await
                .unwrap();
            assert_eq!(ids(&after), vec!["contract-1", "contract-approved"]);
            assert_eq!(after.records[0].title, "Service agreement renamed");
            assert_eq!(after.records[0].updated_at, 400);
            assert_eq!(after.records[1].id, "contract-approved");
        })
    });
}

#[test]
fn detail_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let detail: LegalDetail = read_legal_detail(&pool, &editor(), "contract-1")
                .await
                .unwrap();
            assert_eq!(detail.item.id, "contract-1");
            assert_eq!(detail.item.kind, "contract");
            assert_eq!(detail.item.title, "Service agreement");
            assert_eq!(detail.item.data["contractType"], "service");
            assert_eq!(detail.documents.len(), 1);
            assert_eq!(detail.documents[0].id, "contract-1-v1");
            assert_eq!(detail.documents[0].body, "First text");
            assert_eq!(detail.members.len(), 1);
            assert_eq!(detail.members[0].user_id, "editor-user");
            assert_eq!(detail.members[0].access, "edit");
            assert!(detail.events.is_empty());
            assert!(detail.holds.is_empty());
            assert!(detail.can_edit && detail.can_hold && detail.can_release_hold && detail.can_share);
            assert!(detail.access.is_empty());
            let second: LegalDetail = read_legal_detail(&pool, &editor(), "contract-1")
                .await
                .unwrap();
            assert_eq!(
                serde_json::to_string(&second.item).unwrap(),
                serde_json::to_string(&detail.item).unwrap()
            );
            assert_eq!(second.documents.len(), 1);
            assert_eq!(second.documents[0].id, "contract-1-v1");
            assert_eq!(second.access.len(), 1);
            assert_eq!(second.access[0].action, "record.read");
            assert_eq!(second.access[0].actor_id, "editor-user");
            let foreign_detail: LegalDetail =
                read_legal_detail(&pool, &foreign(), "foreign-contract")
                    .await
                    .unwrap();
            assert_eq!(foreign_detail.item.id, "foreign-contract");
            assert_eq!(foreign_detail.item.company_id, "foreign");
            let secret_member = actor(
                "company",
                "secret-user",
                "legal_counsel",
                &["legal.read"],
            );
            let secret: LegalDetail =
                read_legal_detail(&pool, &secret_member, "secret-contract")
                    .await
                    .unwrap();
            assert_eq!(secret.item.id, "secret-contract");
            assert!(!secret.can_edit);
            let requester_member = actor(
                "company",
                "requester-user",
                "legal_requester",
                &["legal.read", "legal.edit"],
            );
            let own_request: LegalDetail =
                read_legal_detail(&pool, &requester_member, "request-1")
                    .await
                    .unwrap();
            assert_eq!(own_request.item.kind, "request");
            assert_eq!(own_request.item.data["requestType"], "advice");
            denied(
                read_legal_detail(
                    &pool,
                    &actor("company", "editor-user", "legal_counsel", &[]),
                    "contract-1",
                )
                .await,
                "PERMISSION_REQUIRED",
            );
            denied(
                read_legal_detail(&pool, &editor(), "contract-missing").await,
                "LEGAL_NOT_FOUND",
            );
            denied(
                read_legal_detail(&pool, &editor(), "foreign-contract").await,
                "LEGAL_NOT_FOUND",
            );
            denied(
                read_legal_detail(&pool, &foreign(), "contract-1").await,
                "LEGAL_NOT_FOUND",
            );
            denied(
                read_legal_detail(&pool, &editor(), "secret-contract").await,
                "LEGAL_NOT_FOUND",
            );
            denied(
                read_legal_detail(&pool, &editor(), "request-1").await,
                "LEGAL_NOT_FOUND",
            );
            match read_legal_detail(&pool, &editor(), "").await {
                Err(PgTransactionError::Business(error)) => {
                    assert_eq!(error.code, "LEGAL_RECORD_INVALID");
                    assert_eq!(error.kind, FailureKind::InvalidInput);
                }
                other => panic!("empty detail id must fail invalid, got {other:?}"),
            }
            sqlx::query(
                "UPDATE legal_items SET title='Service agreement renamed' WHERE id='contract-1'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let after: LegalDetail = read_legal_detail(&pool, &editor(), "contract-1")
                .await
                .unwrap();
            assert_eq!(after.item.title, "Service agreement renamed");
            assert_eq!(after.item.version, 1);
            assert_eq!(after.documents.len(), 1);
            assert_eq!(after.documents[0].id, "contract-1-v1");
        })
    });
}

#[test]
fn export_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let first: LegalExport =
                read_legal_export(&pool, &editor(), "contract-1-v1", None)
                    .await
                    .unwrap();
            assert_eq!(first.id, "contract-1-v1");
            assert_eq!(first.item_id, "contract-1");
            assert_eq!(first.name, "Agreement");
            assert_eq!(first.body, "First text");
            assert_eq!(first.bytes, 11);
            assert_eq!(first.object_key, None);
            assert!(!first.requires_provider);
            let second: LegalExport =
                read_legal_export(&pool, &editor(), "contract-1-v1", None)
                    .await
                    .unwrap();
            assert_eq!(second, first);
            let foreign_export: LegalExport =
                read_legal_export(&pool, &foreign(), "foreign-doc-1", None)
                    .await
                    .unwrap();
            assert_eq!(foreign_export.item_id, "foreign-contract");
            assert_eq!(foreign_export.body, "Foreign text");
            denied(
                read_legal_export(
                    &pool,
                    &actor("company", "editor-user", "legal_counsel", &["legal.read"]),
                    "contract-1-v1",
                    None,
                )
                .await,
                "PERMISSION_REQUIRED",
            );
            denied(
                read_legal_export(
                    &pool,
                    &actor("company", "editor-user", "legal_counsel", &[]),
                    "contract-1-v1",
                    None,
                )
                .await,
                "PERMISSION_REQUIRED",
            );
            denied(
                read_legal_export(&pool, &editor(), "document-missing", None).await,
                "LEGAL_NOT_FOUND",
            );
            denied(
                read_legal_export(&pool, &editor(), "foreign-doc-1", None).await,
                "LEGAL_NOT_FOUND",
            );
            denied(
                read_legal_export(&pool, &foreign(), "contract-1-v1", None).await,
                "LEGAL_NOT_FOUND",
            );
            denied(
                read_legal_export(&pool, &editor(), "contract-1-v1", Some("xlsx")).await,
                "LEGAL_EXPORT_FORMAT",
            );
            sqlx::query(
                "INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,body,locked,created_by,created_at)VALUES('contract-1-v2','contract-1',2,'Agreement revised','text/plain',repeat('c',64),22,'Revised agreement text',false,'editor-user',10)",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let after: LegalExport =
                read_legal_export(&pool, &editor(), "contract-1-v2", None)
                    .await
                    .unwrap();
            assert_eq!(after.body, "Revised agreement text");
            assert_eq!(after.id, "contract-1-v2");
            assert_eq!(after.item_id, "contract-1");
            assert!(!after.requires_provider);
        })
    });
}
