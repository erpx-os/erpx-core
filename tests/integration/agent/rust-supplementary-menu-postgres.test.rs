use erpx_agent_server::public::supplementary_menu::{
    MenuDefinition, MenuHumanDecision, MenuImpactLevel, MenuImpactReason, MenuPublishGate,
    MenuPublishGateReason, MenuPublishInput, MenuPublishOutcome, PgSupplementaryMenu,
    SupplementaryMenuError, SupplementaryMenuPorts, publish_initial_menu_definition,
    publish_menu_definition,
};
use erpx_agent_server::public::supplementary_menu_http::{
    MenuPublishContext, MenuPublishHttpInput, MenuReviewDecisionHttpInput, publish_http,
    publish_initial_http, review_decision_http,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgUnitOfWork, PoolLimits,
    TransactionOptions, connect_pool, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    collections::BTreeSet,
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

const MENU: &str = "menu-shift-record";
const COMPANY: &str = "company";

fn approved_fields() -> BTreeSet<String> {
    ["shift.note".to_owned(), "shift.extra".to_owned(), "shift.amount".to_owned()]
        .into_iter()
        .collect()
}

fn draft(title: &str, version: i64, extra: bool) -> Value {
    let mut fields = vec![json!({
        "name": "note", "label": "Note", "kind": "text", "required": true,
        "extensionField": "shift.note"
    })];
    if extra {
        fields.push(json!({
            "name": "extra", "label": "Extra", "kind": "text", "required": false,
            "extensionField": "shift.extra"
        }));
    }
    json!({
        "id": MENU,
        "companyId": COMPANY,
        "title": title,
        "version": version,
        "state": "draft",
        "storage": {"collection": "ext_shift_records"},
        "fields": fields
    })
}

fn input(
    draft: Value,
    decision: MenuHumanDecision,
    actor_id: Option<String>,
    permission: bool,
    version_in_use: i64,
) -> MenuPublishInput {
    MenuPublishInput {
        draft,
        approved_extension_fields: approved_fields(),
        decision,
        actor_id,
        has_publish_permission: permission,
        version_in_use,
    }
}

async fn migrate(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
}

async fn bootstrap(
    pool: &DatabasePool,
    value: MenuPublishInput,
) -> Result<MenuPublishGate, SupplementaryMenuError> {
    PgUnitOfWork::new(pool.clone())
        .run::<MenuPublishGate, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let value = value.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    publish_initial_menu_definition(&mut ports, &value).await
                })
            },
        )
        .await
}

async fn publish(
    pool: &DatabasePool,
    value: MenuPublishInput,
) -> Result<MenuPublishGate, SupplementaryMenuError> {
    PgUnitOfWork::new(pool.clone())
        .run::<MenuPublishGate, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let value = value.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    publish_menu_definition(&mut ports, &value).await
                })
            },
        )
        .await
}

async fn reread_published(pool: &DatabasePool) -> Option<MenuDefinition> {
    PgUnitOfWork::new(pool.clone())
        .run::<Option<MenuDefinition>, BusinessError, _>(
            TransactionOptions::default(),
            |connection| {
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    ports.published(MENU, COMPANY).await
                })
            },
        )
        .await
        .unwrap()
}

async fn reread_pending(pool: &DatabasePool) -> Option<(MenuDefinition, MenuPublishGate)> {
    PgUnitOfWork::new(pool.clone())
        .run::<Option<(MenuDefinition, MenuPublishGate)>, BusinessError, _>(
            TransactionOptions::default(),
            |connection| {
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    ports.pending_review(MENU, COMPANY).await
                })
            },
        )
        .await
        .unwrap()
}

async fn assessment_count(pool: &DatabasePool, menu_id: &str) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM supplementary_menu_assessments WHERE company_id=$1 AND menu_id=$2",
    )
    .bind(COMPANY)
    .bind(menu_id)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

fn publish_context(money_write: bool) -> MenuPublishContext {
    MenuPublishContext {
        actor_id: Some("editor-1".to_owned()),
        company_id: COMPANY.to_owned(),
        has_publish_permission: true,
        money_write,
        visible_menu_ids: [MENU.to_owned()].into_iter().collect(),
        approved_extension_fields: approved_fields(),
    }
}

fn money_draft(title: &str, version: i64) -> Value {
    json!({
        "id": MENU,
        "companyId": COMPANY,
        "title": title,
        "version": version,
        "state": "draft",
        "storage": {"collection": "ext_shift_records"},
        "fields": [
            {"name": "note", "label": "Note", "kind": "text", "required": true,
             "extensionField": "shift.note"},
            {"name": "amount", "label": "Amount", "kind": "money", "required": false,
             "extensionField": "shift.amount"}
        ]
    })
}

fn http_input(
    draft: Value,
    decision: MenuHumanDecision,
    version_in_use: i64,
) -> MenuPublishHttpInput {
    MenuPublishHttpInput {
        draft,
        decision,
        version_in_use,
    }
}

async fn initial_via_http(
    pool: &DatabasePool,
    context: MenuPublishContext,
    value: MenuPublishHttpInput,
) -> Result<MenuPublishGate, SupplementaryMenuError> {
    PgUnitOfWork::new(pool.clone())
        .run::<MenuPublishGate, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let context = context.clone();
                let value = value.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    publish_initial_http(&mut ports, &context, &value).await
                })
            },
        )
        .await
}

async fn publish_via_http(
    pool: &DatabasePool,
    context: MenuPublishContext,
    value: MenuPublishHttpInput,
) -> Result<MenuPublishGate, SupplementaryMenuError> {
    PgUnitOfWork::new(pool.clone())
        .run::<MenuPublishGate, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let context = context.clone();
                let value = value.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    publish_http(&mut ports, &context, &value).await
                })
            },
        )
        .await
}

async fn review_via_http(
    pool: &DatabasePool,
    context: MenuPublishContext,
    value: MenuReviewDecisionHttpInput,
) -> Result<MenuPublishGate, SupplementaryMenuError> {
    PgUnitOfWork::new(pool.clone())
        .run::<MenuPublishGate, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let context = context.clone();
                let value = value.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    review_decision_http(&mut ports, &context, MENU, &value).await
                })
            },
        )
        .await
}

async fn stored_via_ports(pool: &DatabasePool, menu_id: &str, limit: usize) -> Vec<MenuPublishGate> {
    let menu_id = menu_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<MenuPublishGate>, BusinessError, _>(
            TransactionOptions::default(),
            |connection| {
                let menu_id = menu_id.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    ports.stored_assessments(COMPANY, &menu_id, limit).await
                })
            },
        )
        .await
        .unwrap()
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
        let name = format!("erpx_dev_rust_suppmenu_{token}");
        let lease = format!("erpx-rust-supplementary-menu-test:{token}");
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

#[test]
fn supplementary_menu_persistence_bootstrap_diff_allow_deny_and_review() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;

            let denied_cases: Vec<(MenuPublishInput, MenuPublishGateReason)> = vec![
                (
                    input(
                        draft("Shift record", 1, false),
                        MenuHumanDecision::Pending,
                        Some("editor-1".to_owned()),
                        true,
                        0,
                    ),
                    MenuPublishGateReason::AwaitingDecision,
                ),
                (
                    input(
                        draft("Shift record", 1, false),
                        MenuHumanDecision::PublishDenied,
                        Some("editor-1".to_owned()),
                        true,
                        0,
                    ),
                    MenuPublishGateReason::PublishDenied,
                ),
                (
                    input(
                        draft("Shift record", 1, false),
                        MenuHumanDecision::PublishApproved,
                        Some("editor-1".to_owned()),
                        false,
                        0,
                    ),
                    MenuPublishGateReason::MissingPermission,
                ),
                (
                    input(
                        draft("Shift record", 1, false),
                        MenuHumanDecision::PublishApproved,
                        Some(" ".to_owned()),
                        true,
                        0,
                    ),
                    MenuPublishGateReason::MissingActor,
                ),
            ];
            for (index, (value, reason)) in denied_cases.into_iter().enumerate() {
                let gate = bootstrap(&pool, value).await.unwrap();
                assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
                assert_eq!(gate.reason, reason);
                assert!(reread_published(&pool).await.is_none());
                assert!(reread_pending(&pool).await.is_none());
                assert_eq!(assessment_count(&pool, MENU).await, index as i64 + 1);
            }
            let row = sqlx::query(
                "SELECT decision,actor_id FROM supplementary_menu_assessments WHERE company_id=$1 AND menu_id=$2 ORDER BY id DESC LIMIT 1",
            )
            .bind(COMPANY)
            .bind(MENU)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(row.get::<String, _>("decision"), "publish-approved");
            assert!(row.get::<Option<String>, _>("actor_id").is_none());

            let gate = bootstrap(
                &pool,
                input(
                    draft("Shift record", 1, false),
                    MenuHumanDecision::PublishApproved,
                    Some("editor-1".to_owned()),
                    true,
                    0,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
            assert_eq!(gate.assessment.published_version, 0);
            assert_eq!(gate.assessment.draft_version, 1);
            assert_eq!(gate.assessment.impact.level, MenuImpactLevel::Unknown);
            assert!(
                gate.assessment
                    .impact
                    .contains(MenuImpactReason::InitialPublicationNoBaseline)
            );
            assert_eq!(gate.version_in_use, 0);
            let saved = reread_published(&pool).await.unwrap();
            assert_eq!(saved.version, 1);
            assert_eq!(saved.title, "Shift record");
            assert_eq!(saved.state.as_str(), "published");
            assert_eq!(saved.company_id, COMPANY);
            assert_eq!(saved.fields.len(), 1);
            assert_eq!(assessment_count(&pool, MENU).await, 5);
            let row = sqlx::query(
                "SELECT published_version,draft_version,impact_level,reason_codes,decision,actor_id,version_in_use \
                 FROM supplementary_menu_assessments WHERE company_id=$1 AND menu_id=$2 ORDER BY id DESC LIMIT 1",
            )
            .bind(COMPANY)
            .bind(MENU)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(row.get::<i64, _>("published_version"), 0);
            assert_eq!(row.get::<i64, _>("draft_version"), 1);
            assert_eq!(row.get::<String, _>("impact_level"), "unknown");
            assert_eq!(
                row.get::<String, _>("reason_codes"),
                "initial-publication-no-baseline"
            );
            assert_eq!(row.get::<String, _>("decision"), "publish-approved");
            assert_eq!(row.get::<String, _>("actor_id"), "editor-1");
            assert_eq!(row.get::<i64, _>("version_in_use"), 0);

            let gate = publish(
                &pool,
                input(
                    draft("Shift notes", 2, false),
                    MenuHumanDecision::PublishApproved,
                    Some("editor-1".to_owned()),
                    true,
                    1,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
            assert_eq!(gate.assessment.impact.level, MenuImpactLevel::Low);
            assert_eq!(gate.assessment.published_version, 1);
            assert_eq!(gate.assessment.draft_version, 2);
            let saved = reread_published(&pool).await.unwrap();
            assert_eq!(saved.version, 2);
            assert_eq!(saved.title, "Shift notes");
            assert_eq!(assessment_count(&pool, MENU).await, 6);
            let row = sqlx::query(
                "SELECT published_version,draft_version,impact_level,version_in_use \
                 FROM supplementary_menu_assessments WHERE company_id=$1 AND menu_id=$2 ORDER BY id DESC LIMIT 1",
            )
            .bind(COMPANY)
            .bind(MENU)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(row.get::<i64, _>("published_version"), 1);
            assert_eq!(row.get::<i64, _>("draft_version"), 2);
            assert_eq!(row.get::<String, _>("impact_level"), "low");
            assert_eq!(row.get::<i64, _>("version_in_use"), 1);

            let gate = publish(
                &pool,
                input(
                    draft("Shift notes revised", 3, false),
                    MenuHumanDecision::PublishDenied,
                    Some("editor-1".to_owned()),
                    true,
                    2,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
            let saved = reread_published(&pool).await.unwrap();
            assert_eq!(saved.version, 2);
            assert_eq!(saved.title, "Shift notes");
            assert!(reread_pending(&pool).await.is_none());
            assert_eq!(assessment_count(&pool, MENU).await, 7);
            let row = sqlx::query(
                "SELECT decision,actor_id,version_in_use FROM supplementary_menu_assessments WHERE company_id=$1 AND menu_id=$2 ORDER BY id DESC LIMIT 1",
            )
            .bind(COMPANY)
            .bind(MENU)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(row.get::<String, _>("decision"), "publish-denied");
            assert_eq!(
                row.get::<Option<String>, _>("actor_id").as_deref(),
                Some("editor-1")
            );
            assert_eq!(row.get::<i64, _>("version_in_use"), 2);

            let gate = publish(
                &pool,
                input(
                    draft("Shift notes", 3, true),
                    MenuHumanDecision::Pending,
                    Some("editor-1".to_owned()),
                    true,
                    2,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
            assert_eq!(gate.assessment.impact.level, MenuImpactLevel::Medium);
            let saved = reread_published(&pool).await.unwrap();
            assert_eq!(saved.version, 2);
            assert_eq!(saved.fields.len(), 1);
            let (pending, record) = reread_pending(&pool).await.unwrap();
            assert_eq!(pending.version, 3);
            assert_eq!(pending.fields.len(), 2);
            assert_eq!(record.outcome, MenuPublishOutcome::RequiresReview);
            assert_eq!(record.assessment.impact.level, MenuImpactLevel::Medium);
            assert!(
                record
                    .assessment
                    .impact
                    .contains(MenuImpactReason::FieldAdded)
            );
            assert_eq!(record.decision, MenuHumanDecision::Pending);
            assert_eq!(record.actor_id.as_deref(), Some("editor-1"));
            assert_eq!(record.assessment.published_version, 2);
            assert_eq!(record.assessment.draft_version, 3);
            assert_eq!(record.version_in_use, 2);
            assert_eq!(assessment_count(&pool, MENU).await, 8);
            let stored = PgUnitOfWork::new(pool.clone())
                .run::<Vec<MenuPublishGate>, BusinessError, _>(
                    TransactionOptions::default(),
                    |connection| {
                        Box::pin(async move {
                            let mut ports = PgSupplementaryMenu::new(connection);
                            ports.stored_assessments(COMPANY, MENU, 100).await
                        })
                    },
                )
                .await
                .unwrap();
            assert_eq!(stored.len(), 8);
            assert_eq!(stored[0].outcome, MenuPublishOutcome::RequiresReview);
            assert!(stored.iter().any(|gate| {
                gate.reason == MenuPublishGateReason::MissingPermission
                    && gate.actor_id.as_deref() == Some("editor-1")
                    && gate.assessment.published_version == 0
            }));
            assert!(stored
                .iter()
                .any(|gate| gate.reason == MenuPublishGateReason::PublishDenied
                    && gate.assessment.draft_version == 3));
        })
    });
}

#[test]
fn initial_and_money_denials_commit_assessment_rows_through_adapter() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;

            let gate = initial_via_http(
                &pool,
                publish_context(true),
                http_input(
                    draft("Shift record", 1, false),
                    MenuHumanDecision::PublishDenied,
                    0,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
            assert_eq!(gate.reason, MenuPublishGateReason::PublishDenied);
            assert_eq!(assessment_count(&pool, MENU).await, 1);
            assert!(reread_published(&pool).await.is_none());

            let gate = initial_via_http(
                &pool,
                publish_context(true),
                http_input(
                    draft("Shift record", 1, false),
                    MenuHumanDecision::PublishApproved,
                    0,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
            assert_eq!(assessment_count(&pool, MENU).await, 2);

            let gate = publish_via_http(
                &pool,
                publish_context(false),
                http_input(
                    money_draft("Shift record", 2),
                    MenuHumanDecision::PublishApproved,
                    1,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
            assert_eq!(gate.reason, MenuPublishGateReason::MoneyWriteDenied);
            assert_eq!(assessment_count(&pool, MENU).await, 3);
            let saved = reread_published(&pool).await.unwrap();
            assert_eq!(saved.version, 1);
            assert_eq!(saved.title, "Shift record");
            assert!(reread_pending(&pool).await.is_none());

            let gate = publish_via_http(
                &pool,
                publish_context(true),
                http_input(
                    money_draft("Shift record", 2),
                    MenuHumanDecision::Pending,
                    1,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
            assert_eq!(assessment_count(&pool, MENU).await, 4);
            assert!(reread_pending(&pool).await.is_some());

            let gate = review_via_http(
                &pool,
                publish_context(false),
                MenuReviewDecisionHttpInput {
                    decision: MenuHumanDecision::PublishApproved,
                    version_in_use: 1,
                },
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
            assert_eq!(gate.reason, MenuPublishGateReason::MoneyWriteDenied);
            assert_eq!(assessment_count(&pool, MENU).await, 5);
            assert_eq!(reread_published(&pool).await.unwrap().version, 1);
            assert!(reread_pending(&pool).await.is_some());

            let stored = stored_via_ports(&pool, MENU, 100).await;
            assert_eq!(stored.len(), 5);
            assert_eq!(stored[0].reason, MenuPublishGateReason::MoneyWriteDenied);
            assert_eq!(stored[0].assessment.draft_version, 2);
            assert_eq!(stored[0].assessment.published_version, 1);
            let limited = stored_via_ports(&pool, MENU, 2).await;
            assert_eq!(limited.len(), 2);
            assert_eq!(limited[0].reason, MenuPublishGateReason::MoneyWriteDenied);
            assert_eq!(limited[1].outcome, MenuPublishOutcome::RequiresReview);
            assert!(stored_via_ports(&pool, "menu-other", 100).await.is_empty());

            let update = sqlx::query(
                "UPDATE supplementary_menu_assessments SET actor_id='other' WHERE company_id=$1 AND menu_id=$2",
            )
            .bind(COMPANY)
            .bind(MENU)
            .execute(pool.raw())
            .await
            .unwrap_err();
            assert_eq!(
                update.as_database_error().and_then(|e| e.code()).as_deref(),
                Some("23514"),
                "{update}"
            );
            let delete = sqlx::query(
                "DELETE FROM supplementary_menu_assessments WHERE company_id=$1 AND menu_id=$2",
            )
            .bind(COMPANY)
            .bind(MENU)
            .execute(pool.raw())
            .await
            .unwrap_err();
            assert_eq!(
                delete.as_database_error().and_then(|e| e.code()).as_deref(),
                Some("23514"),
                "{delete}"
            );
            assert_eq!(assessment_count(&pool, MENU).await, 5);
        })
    });
}

#[test]
fn denied_append_failure_aborts_initial_publish_without_partial_rows() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            sqlx::raw_sql(AssertSqlSafe(
                "CREATE OR REPLACE FUNCTION deny_fault_assessment() RETURNS trigger LANGUAGE plpgsql AS $fn$ BEGIN IF NEW.actor_id = 'fault-actor' THEN RAISE EXCEPTION 'fault injected' USING ERRCODE = '23514'; END IF; RETURN NEW; END; $fn$; CREATE TRIGGER deny_fault_assessment_trg BEFORE INSERT ON supplementary_menu_assessments FOR EACH ROW EXECUTE FUNCTION deny_fault_assessment();",
            ))
            .execute(pool.raw())
            .await
            .unwrap();
            let mut context = publish_context(true);
            context.actor_id = Some("fault-actor".to_owned());
            let result = initial_via_http(
                &pool,
                context,
                http_input(
                    draft("Shift record", 1, false),
                    MenuHumanDecision::PublishDenied,
                    0,
                ),
            )
            .await;
            assert!(result.is_err(), "{result:?}");
            assert_eq!(assessment_count(&pool, MENU).await, 0);
            assert!(reread_published(&pool).await.is_none());
            assert!(reread_pending(&pool).await.is_none());
        })
    });
}
