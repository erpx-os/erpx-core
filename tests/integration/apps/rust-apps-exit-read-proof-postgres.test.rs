use erpx_collaboration_server::public::inbox::{InboxScope, PgInboxUnit, UnavailableInboxTargets};
use erpx_collaboration_server::public::social::{
    FeedFilter, FeedPost, PgSocialUnit, SocialHomeAdditions, SocialHomeCandidate, SocialHomePolicy,
    SocialHomePolicyFuture, SocialScope, UnavailableSocialRecords, lock_social_sources,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PoolLimits,
    TransactionOptions, connect_pool, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

type Error = PgTransactionError<BusinessError>;

fn denied<T>(result: Result<T, Error>, code: &str, kind: FailureKind) {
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

struct Policy(bool);

impl SocialHomePolicy for Policy {
    fn present<'a>(
        &'a mut self,
        _connection: &'a mut PgConnection,
        _scope: &'a SocialScope,
        _post: &'a SocialHomeCandidate,
    ) -> SocialHomePolicyFuture<'a> {
        Box::pin(async move {
            Ok(self.0.then_some(SocialHomeAdditions {
                ai_name: "Fixture assistant".into(),
                project_audience_name: None,
                linked_sources: Vec::new(),
                files: Vec::new(),
                task: None,
                tracking_state: None,
                purchase: None,
            }))
        })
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

async fn seed(pool: &DatabasePool, now: i64) {
    for company in ["*", "other"] {
        sqlx::query(
            "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES($1,'collaboration_pg','Collaboration pg',true,1,'active')",
        )
        .bind(company)
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES($1,'collaboration_pg',1,'[\"records.read\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0)",
        )
        .bind(company)
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES($1,'collaboration_pg_no_read','Collaboration pg no read',true,1,'active')",
        )
        .bind(company)
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES($1,'collaboration_pg_no_read',1,'[]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0)",
        )
        .bind(company)
        .execute(pool.raw())
        .await
        .unwrap();
    }
    for (id, user, company, role) in [
        ("grant-author", "author", "company", "collaboration_pg"),
        ("grant-reader", "reader", "company", "collaboration_pg"),
        ("grant-other", "other", "company", "collaboration_pg"),
        ("grant-noperm", "noperm", "company", "collaboration_pg_no_read"),
        ("grant-foreign", "foreign", "other", "collaboration_pg"),
    ] {
        sqlx::query(
            "INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,version,scope_kind,scope_node_id) VALUES($1,$2,$6,'[\"collaboration\"]',$3,'branch',$4,$5,1,'branch','branch')",
        )
        .bind(id)
        .bind(user)
        .bind(company)
        .bind(now - 60_000)
        .bind(now + 3_600_000)
        .bind(role)
        .execute(pool.raw())
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO social_posts(id,kind,author_id,author_name,company_id,branch_id,body,audience_kind,created_at,updated_at) VALUES \
         ('post-a','team','author','Author','company',NULL,'Holding hello','company',$1-100,$1-100),\
         ('post-b','team','author','Author','company','branch','Branch hello','branch',$1-50,$1-50),\
         ('post-c','team','other','Other','company','elsewhere','Elsewhere hello','branch',$1-10,$1-10),\
         ('post-f','team','foreign','Foreign','other','branch','Foreign hello','company',$1-10,$1-10)",
    )
    .bind(now)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO social_comments(id,post_id,author_id,author_name,body,created_at,updated_at,parent_comment_id) VALUES('comment-a','post-a','other','Other','First reply',$1-90,$1-90,NULL)",
    )
    .bind(now)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO social_reactions(post_id,principal_id,kind,created_at) VALUES('post-a','reader','appreciate',$1)",
    )
    .bind(now)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,category,preview,created_at) VALUES \
         ('event-1','company','notice:notice-1','notice','notice-1',1,'notice','Quarterly notice',$1),\
         ('event-f','other','notice:notice-f','notice','notice-f',1,'notice','Foreign notice',$1)",
    )
    .bind(now)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at) VALUES \
         ('delivery-1','event-1','company','author',$1),\
         ('delivery-f','event-f','other','foreign',$1)",
    )
    .bind(now)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO inbox_notices(id,company_id,sender_user_id,title,body,audience_json,recipient_count,created_at) VALUES \
         ('notice-1','company','author','Quarterly notice','Body','{\"kind\":\"company\"}',1,$1-200),\
         ('notice-2','company','other','Other notice','Other body','{\"kind\":\"company\"}',3,$1-150),\
         ('notice-f','other','foreign','Foreign notice','Foreign body','{\"kind\":\"company\"}',1,$1-150)",
    )
    .bind(now)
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
        let name = format!("erpx_dev_rust_appsexit_{token}");
        let lease = format!("erpx-rust-apps-exit-test:{token}");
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

async fn clock_now(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint")
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

fn social_scope(company: &str, user: &str, assignment: &str, now: i64) -> SocialScope {
    SocialScope::new(company, user, assignment, "Actor", now)
        .unwrap()
        .branch(Some("branch"))
        .unwrap()
        .assignment_version(1)
}

async fn feed(pool: &DatabasePool, scope: SocialScope) -> Result<(Vec<FeedPost>, bool), Error> {
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let scope = scope.clone();
            Box::pin(async move {
                lock_social_sources(connection).await?;
                let mut records = UnavailableSocialRecords;
                let mut unit = PgSocialUnit::read_only(connection, scope, &mut records);
                unit.feed_page(FeedFilter::All, None, 10).await
            })
        })
        .await
}

async fn detail(
    pool: &DatabasePool,
    scope: SocialScope,
    post_id: &str,
    allow: bool,
) -> Result<serde_json::Value, Error> {
    let post_id = post_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let scope = scope.clone();
            let post_id = post_id.clone();
            Box::pin(async move {
                lock_social_sources(connection).await?;
                let mut records = UnavailableSocialRecords;
                let mut unit = PgSocialUnit::read_only(connection, scope, &mut records);
                let mut policy = Policy(allow);
                unit.post_detail(&post_id, &mut policy).await
            })
        })
        .await
}

async fn notices(
    pool: &DatabasePool,
    company: &str,
    user: &str,
    assignment: &str,
    now: i64,
    assignment_version: i64,
) -> Result<Vec<serde_json::Value>, Error> {
    let company = company.to_owned();
    let user = user.to_owned();
    let assignment = assignment.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let company = company.clone();
            let user = user.clone();
            let assignment = assignment.clone();
            Box::pin(async move {
                let scope = InboxScope::new(&company, &user, &assignment, now)
                .unwrap()
                .assignment_version(assignment_version);
                let mut targets = UnavailableInboxTargets;
                let mut unit = PgInboxUnit::new(connection, scope, &mut targets);
                unit.notices().await
            })
        })
        .await
}

async fn notice(
    pool: &DatabasePool,
    company: &str,
    user: &str,
    assignment: &str,
    now: i64,
    assignment_version: i64,
    id: &str,
) -> Result<Option<serde_json::Value>, Error> {
    let company = company.to_owned();
    let user = user.to_owned();
    let assignment = assignment.to_owned();
    let id = id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let company = company.clone();
            let user = user.clone();
            let assignment = assignment.clone();
            let id = id.clone();
            Box::pin(async move {
                let scope = InboxScope::new(&company, &user, &assignment, now)
                .unwrap()
                .assignment_version(assignment_version);
                let mut targets = UnavailableInboxTargets;
                let mut unit = PgInboxUnit::new(connection, scope, &mut targets);
                unit.notice(&id).await
            })
        })
        .await
}

#[test]
fn feed_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            let now = clock_now(&pool).await;
            seed(&pool, now).await;
            let reader = || social_scope("company", "reader", "grant-reader", now);
            let (posts, has_more) = feed(&pool, reader()).await.unwrap();
            assert!(!has_more);
            assert_eq!(
                posts
                    .iter()
                    .map(|post| post.id.as_str())
                    .collect::<Vec<_>>(),
                ["post-b", "post-a"]
            );
            let post_a = &posts[1];
            assert_eq!(post_a.kind, "team");
            assert_eq!(post_a.author_name, "Author");
            assert_eq!(post_a.body, "Holding hello");
            assert_eq!(post_a.audience, "Holding");
            assert_eq!(post_a.branch_id, None);
            assert_eq!(post_a.comment_count, 1);
            assert_eq!(post_a.appreciation_count, 1);
            assert!(post_a.appreciated);
            assert!(!post_a.followed);
            assert_eq!(post_a.created_at, now - 100);
            assert_eq!(post_a.comments.len(), 1);
            assert_eq!(post_a.comments[0].id, "comment-a");
            assert_eq!(post_a.comments[0].body, "First reply");
            assert_eq!(posts[0].audience, "Branch");
            assert_eq!(posts[0].branch_id.as_deref(), Some("branch"));
            let (foreign, foreign_more) = feed(
                &pool,
                social_scope("other", "foreign", "grant-foreign", now),
            )
            .await
            .unwrap();
            assert!(!foreign_more);
            assert_eq!(foreign.len(), 1);
            assert_eq!(foreign[0].id, "post-f");
            assert_eq!(foreign[0].body, "Foreign hello");
            denied(
                feed(&pool, social_scope("ghost", "reader", "grant-reader", now)).await,
                "MEMBERSHIP_REQUIRED",
                FailureKind::Forbidden,
            );
            denied(
                feed(
                    &pool,
                    social_scope("company", "reader", "grant-missing", now),
                )
                .await,
                "MEMBERSHIP_REQUIRED",
                FailureKind::Forbidden,
            );
            let (noperm, noperm_more) = feed(
                &pool,
                social_scope("company", "noperm", "grant-noperm", now),
            )
            .await
            .unwrap();
            assert!(!noperm_more);
            assert_eq!(
                noperm
                    .iter()
                    .map(|post| post.id.as_str())
                    .collect::<Vec<_>>(),
                ["post-b", "post-a"]
            );
            denied(
                feed(&pool, reader().assignment_version(2)).await,
                "SOCIAL_SOURCE_CHANGED",
                FailureKind::Conflict,
            );
            let (again, _) = feed(&pool, reader()).await.unwrap();
            assert_eq!(
                serde_json::to_value(&again).unwrap(),
                serde_json::to_value(&posts).unwrap()
            );
            sqlx::query("UPDATE social_posts SET body='Holding hello renamed',updated_at=$1 WHERE id='post-a'")
                .bind(now)
                .execute(pool.raw())
                .await
                .unwrap();
            let (renamed, _) = feed(&pool, reader()).await.unwrap();
            assert_eq!(
                renamed
                    .iter()
                    .map(|post| post.id.as_str())
                    .collect::<Vec<_>>(),
                ["post-b", "post-a"]
            );
            assert_eq!(renamed[1].body, "Holding hello renamed");
            assert_eq!(renamed[1].comment_count, 1);
            assert_eq!(renamed[0].body, "Branch hello");
        })
    });
}

#[test]
fn post_detail_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            let now = clock_now(&pool).await;
            seed(&pool, now).await;
            let reader = || social_scope("company", "reader", "grant-reader", now);
            let card = detail(&pool, reader(), "post-a", true).await.unwrap();
            assert_eq!(card["id"], "post-a");
            assert_eq!(card["kind"], "team");
            assert_eq!(card["author_name"], "Author");
            assert_eq!(card["body"], "Holding hello");
            assert_eq!(card["audienceLabel"], "Everyone in the company");
            assert_eq!(card["commentCount"], 1);
            assert_eq!(card["created_at"], serde_json::json!(now - 100));
            assert_eq!(card["appreciationCount"], 1);
            denied(
                detail(&pool, reader(), "post-a", false).await,
                "POST_NOT_FOUND",
                FailureKind::NotFound,
            );
            for missing in ["post-missing", "post-f", "post-c", ""] {
                denied(
                    detail(&pool, reader(), missing, true).await,
                    "POST_NOT_FOUND",
                    FailureKind::NotFound,
                );
            }
            denied(
                detail(
                    &pool,
                    social_scope("ghost", "reader", "grant-reader", now),
                    "post-a",
                    true,
                )
                .await,
                "MEMBERSHIP_REQUIRED",
                FailureKind::Forbidden,
            );
            let foreign = detail(
                &pool,
                social_scope("other", "foreign", "grant-foreign", now),
                "post-f",
                true,
            )
            .await
            .unwrap();
            assert_eq!(foreign["id"], "post-f");
            assert_eq!(foreign["body"], "Foreign hello");
            denied(
                detail(
                    &pool,
                    social_scope("other", "foreign", "grant-foreign", now),
                    "post-a",
                    true,
                )
                .await,
                "POST_NOT_FOUND",
                FailureKind::NotFound,
            );
            let foreign_again = detail(
                &pool,
                social_scope("other", "foreign", "grant-foreign", now),
                "post-f",
                true,
            )
            .await
            .unwrap();
            assert_eq!(foreign_again, foreign);
            let again = detail(&pool, reader(), "post-a", true).await.unwrap();
            assert_eq!(again, card);
            sqlx::query("UPDATE social_posts SET body='Holding hello renamed',updated_at=$1 WHERE id='post-a'")
                .bind(now)
                .execute(pool.raw())
                .await
                .unwrap();
            let renamed = detail(&pool, reader(), "post-a", true).await.unwrap();
            assert_eq!(renamed["id"], "post-a");
            assert_eq!(renamed["body"], "Holding hello renamed");
            assert_eq!(renamed["commentCount"], 1);
            assert_eq!(renamed["created_at"], serde_json::json!(now - 100));
        })
    });
}

#[test]
fn notices_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            let now = clock_now(&pool).await;
            seed(&pool, now).await;
            let mine = notices(&pool, "company", "author", "grant-author", now, 0)
                .await
                .unwrap();
            assert_eq!(mine.len(), 1);
            assert_eq!(mine[0]["id"], "notice-1");
            assert_eq!(mine[0]["title"], "Quarterly notice");
            assert_eq!(mine[0]["accepted_count"], 1);
            assert_eq!(mine[0]["delivered_count"], 1);
            assert_eq!(mine[0]["created_at"], serde_json::json!(now - 200));
            let others = notices(&pool, "company", "other", "grant-other", now, 0)
                .await
                .unwrap();
            assert_eq!(others.len(), 1);
            assert_eq!(others[0]["id"], "notice-2");
            assert_eq!(others[0]["accepted_count"], 3);
            assert!(
                notices(&pool, "company", "reader", "grant-reader", now, 0)
                    .await
                    .unwrap()
                    .is_empty()
            );
            let foreign = notices(&pool, "other", "foreign", "grant-foreign", now, 0)
                .await
                .unwrap();
            assert_eq!(foreign.len(), 1);
            assert_eq!(foreign[0]["id"], "notice-f");
            denied(
                notices(&pool, "ghost", "author", "grant-author", now, 0).await,
                "MEMBERSHIP_REQUIRED",
                FailureKind::Forbidden,
            );
            denied(
                notices(&pool, "company", "author", "grant-missing", now, 0).await,
                "MEMBERSHIP_REQUIRED",
                FailureKind::Forbidden,
            );
            denied(
                notices(&pool, "company", "author", "grant-author", now, 2).await,
                "INBOX_SOURCE_CHANGED",
                FailureKind::Conflict,
            );
            let again = notices(&pool, "company", "author", "grant-author", now, 0)
                .await
                .unwrap();
            assert_eq!(again, mine);
            sqlx::query(
                "UPDATE inbox_notices SET title='Quarterly notice renamed' WHERE id='notice-1'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let renamed = notices(&pool, "company", "author", "grant-author", now, 0)
                .await
                .unwrap();
            assert_eq!(renamed.len(), 1);
            assert_eq!(renamed[0]["id"], "notice-1");
            assert_eq!(renamed[0]["title"], "Quarterly notice renamed");
            assert_eq!(renamed[0]["accepted_count"], 1);
            assert_eq!(renamed[0]["delivered_count"], 1);
        })
    });
}

#[test]
fn notice_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            let now = clock_now(&pool).await;
            seed(&pool, now).await;
            let got = notice(&pool, "company", "author", "grant-author", now, 0, "notice-1")
                .await
                .unwrap()
                .unwrap();
            assert_eq!(got["id"], "notice-1");
            assert_eq!(got["title"], "Quarterly notice");
            assert_eq!(got["body"], "Body");
            assert_eq!(got["acceptedCount"], 1);
            assert_eq!(got["completedCount"], 1);
            assert_eq!(got["created_at"], serde_json::json!(now - 200));
            for missing in ["notice-2", "notice-f", "notice-missing", ""] {
                assert!(
                    notice(&pool, "company", "author", "grant-author", now, 0, missing)
                        .await
                        .unwrap()
                        .is_none()
                );
            }
            let foreign = notice(&pool, "other", "foreign", "grant-foreign", now, 0, "notice-f")
                .await
                .unwrap()
                .unwrap();
            assert_eq!(foreign["id"], "notice-f");
            assert_eq!(foreign["body"], "Foreign body");
            denied(
                notice(&pool, "ghost", "author", "grant-author", now, 0, "notice-1").await,
                "MEMBERSHIP_REQUIRED",
                FailureKind::Forbidden,
            );
            let again = notice(&pool, "company", "author", "grant-author", now, 0, "notice-1")
                .await
                .unwrap();
            assert_eq!(again.as_ref(), Some(&got));
            sqlx::query(
                "UPDATE inbox_notices SET title='Quarterly notice renamed' WHERE id='notice-1'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let renamed = notice(&pool, "company", "author", "grant-author", now, 0, "notice-1")
                .await
                .unwrap()
                .unwrap();
            assert_eq!(renamed["id"], "notice-1");
            assert_eq!(renamed["title"], "Quarterly notice renamed");
            assert_eq!(renamed["body"], "Body");
            assert_eq!(renamed["acceptedCount"], 1);
            assert_eq!(renamed["completedCount"], 1);
        })
    });
}
