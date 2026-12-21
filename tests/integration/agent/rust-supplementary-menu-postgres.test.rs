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
use erpx_agent_server::public::workspace_revision::{
    ApprovalRouteKind, PgWorkspaceRevision, WorkspaceActivePointer, WorkspaceDecision,
    WorkspaceDocument, WorkspaceImpactAssessment, WorkspaceImpactDecision, WorkspaceImpactReason,
    WorkspacePublishRequest, WorkspaceRevisionError, WorkspaceRevisionInsert,
    WorkspaceRevisionRecord, assess_workspace_revision,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PoolLimits,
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
    [
        "shift.note".to_owned(),
        "shift.extra".to_owned(),
        "shift.amount".to_owned(),
    ]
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

async fn stored_via_ports(
    pool: &DatabasePool,
    menu_id: &str,
    limit: usize,
) -> Vec<MenuPublishGate> {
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
            assert!(
                stored
                    .iter()
                    .any(|gate| gate.reason == MenuPublishGateReason::PublishDenied
                        && gate.assessment.draft_version == 3)
            );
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

const WS: &str = "workspace-shift-record";

fn ws_document(
    version: i64,
    title: &str,
    route: &str,
    extra: bool,
    state: &str,
) -> WorkspaceDocument {
    let mut children = vec![json!({
        "id": "node-note",
        "component": "menu_field_value",
        "field": "note",
        "label": "Note",
        "props": {"show_empty": false}
    })];
    if extra {
        children.push(json!({
            "id": "node-extra",
            "component": "text",
            "text": "Extra detail"
        }));
    }
    let value = json!({
        "id": WS,
        "companyId": COMPANY,
        "title": title,
        "version": version,
        "state": state,
        "menuId": MENU,
        "pages": [{
            "id": "page-main",
            "title": "Main",
            "route": route,
            "children": [{
                "id": "node-main",
                "component": "section",
                "children": children
            }]
        }]
    });
    WorkspaceDocument::parse(&value).unwrap()
}

fn ws_record(document: WorkspaceDocument) -> WorkspaceRevisionRecord {
    let created_at = 1_700_000_000 + document.version;
    WorkspaceRevisionRecord {
        document,
        created_by: "editor-1".to_owned(),
        created_at,
    }
}

fn ws_code(error: &WorkspaceRevisionError) -> String {
    match error {
        PgTransactionError::Business(error) => error.code.to_owned(),
        PgTransactionError::Persistence(error) => error.code.to_owned(),
    }
}

async fn ws_seed_principals(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO public.iam_roles(company_id,id,name,built_in,published_revision,status) \
         VALUES('*','workspace_editor','Synthetic workspace editor',false,1,'active'), \
               ('*','workspace_approver','Synthetic workspace approver',false,1,'active');\
         INSERT INTO public.iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
         VALUES('*','workspace_editor',1,'[]','[]','[\"holding\"]','fixture',0), \
               ('*','workspace_approver',1,'[\"organization.manage\",\"auditors\"]','[]','[\"holding\"]','fixture',0);\
         UPDATE public.iam_roles SET published_revision=1 WHERE company_id='*' AND id IN ('workspace_editor','workspace_approver');\
         INSERT INTO public.iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) \
         VALUES('company','editor-1','local:editor-1',NULL,'active','local',1), \
               ('company','approver-1','local:approver-1',NULL,'active','local',1), \
               ('company','reviewer-1','local:reviewer-1',NULL,'active','local',1);\
         INSERT INTO public.assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) \
         VALUES('assignment-editor-1','editor-1','workspace_editor','[\"agent\"]','company',0,9999999999999,1,'holding'), \
               ('assignment-approver-1','approver-1','workspace_approver','[\"agent\"]','company',0,9999999999999,1,'holding'), \
               ('assignment-reviewer-1','reviewer-1','workspace_editor','[\"agent\"]','company',0,9999999999999,1,'holding');",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn ws_bootstrap_menu(pool: &DatabasePool) {
    let gate = bootstrap(
        pool,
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
}

async fn ws_insert(
    pool: &DatabasePool,
    record: WorkspaceRevisionRecord,
) -> Result<WorkspaceRevisionInsert, WorkspaceRevisionError> {
    PgUnitOfWork::new(pool.clone())
        .run::<WorkspaceRevisionInsert, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let record = record.clone();
                Box::pin(async move {
                    let mut ports = PgWorkspaceRevision::new(connection);
                    ports.insert_revision(&record, &approved_fields()).await
                })
            },
        )
        .await
}

async fn ws_read(
    pool: &DatabasePool,
    company_id: &str,
    workspace_id: &str,
    version: i64,
) -> Result<Option<WorkspaceRevisionRecord>, WorkspaceRevisionError> {
    let company_id = company_id.to_owned();
    let workspace_id = workspace_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<Option<WorkspaceRevisionRecord>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let company_id = company_id.clone();
                let workspace_id = workspace_id.clone();
                Box::pin(async move {
                    let mut ports = PgWorkspaceRevision::new(connection);
                    ports.revision(&company_id, &workspace_id, version).await
                })
            },
        )
        .await
}

async fn ws_read_by_menu(
    pool: &DatabasePool,
    company_id: &str,
    menu_id: &str,
    version: i64,
) -> Result<Option<WorkspaceRevisionRecord>, WorkspaceRevisionError> {
    let company_id = company_id.to_owned();
    let menu_id = menu_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<Option<WorkspaceRevisionRecord>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let company_id = company_id.clone();
                let menu_id = menu_id.clone();
                Box::pin(async move {
                    let mut ports = PgWorkspaceRevision::new(connection);
                    ports
                        .revision_by_menu_version(&company_id, &menu_id, version)
                        .await
                })
            },
        )
        .await
}

async fn ws_active(
    pool: &DatabasePool,
) -> Result<Option<WorkspaceActivePointer>, WorkspaceRevisionError> {
    PgUnitOfWork::new(pool.clone())
        .run::<Option<WorkspaceActivePointer>, BusinessError, _>(
            TransactionOptions::default(),
            |connection| {
                Box::pin(async move {
                    let mut ports = PgWorkspaceRevision::new(connection);
                    ports.active(COMPANY, WS).await
                })
            },
        )
        .await
}

async fn ws_active_revision(
    pool: &DatabasePool,
) -> Result<Option<WorkspaceRevisionRecord>, WorkspaceRevisionError> {
    PgUnitOfWork::new(pool.clone())
        .run::<Option<WorkspaceRevisionRecord>, BusinessError, _>(
            TransactionOptions::default(),
            |connection| {
                Box::pin(async move {
                    let mut ports = PgWorkspaceRevision::new(connection);
                    ports.active_revision(COMPANY, WS).await
                })
            },
        )
        .await
}

async fn ws_assessment(
    pool: &DatabasePool,
    baseline: &WorkspaceDocument,
    candidate: &WorkspaceDocument,
) -> WorkspaceImpactAssessment {
    let menu = reread_published(pool).await.expect("published menu");
    assess_workspace_revision(baseline, candidate, &menu, &menu).unwrap()
}

fn ws_request(
    company_id: &str,
    candidate_version: i64,
    expected_pointer_version: i64,
    decision: WorkspaceDecision,
    actor_id: &str,
    now: i64,
) -> WorkspacePublishRequest {
    WorkspacePublishRequest {
        company_id: company_id.to_owned(),
        workspace_id: WS.to_owned(),
        candidate_version,
        expected_pointer_version,
        decision,
        approved_fields: approved_fields(),
        actor_id: actor_id.to_owned(),
        now,
    }
}

async fn ws_publish(
    pool: &DatabasePool,
    request: WorkspacePublishRequest,
) -> Result<WorkspaceImpactDecision, WorkspaceRevisionError> {
    PgUnitOfWork::new(pool.clone())
        .run::<WorkspaceImpactDecision, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let request = request.clone();
                Box::pin(async move {
                    let mut ports = PgWorkspaceRevision::new(connection);
                    ports.publish(&request).await
                })
            },
        )
        .await
}

async fn ws_publish_locked(
    pool: &DatabasePool,
    request: WorkspacePublishRequest,
) -> Result<WorkspaceImpactDecision, WorkspaceRevisionError> {
    PgUnitOfWork::new(pool.clone())
        .run::<WorkspaceImpactDecision, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let request = request.clone();
                Box::pin(async move {
                    sqlx::query("SET LOCAL search_path = pg_catalog")
                        .execute(&mut *connection)
                        .await?;
                    let mut ports = PgWorkspaceRevision::new(connection);
                    ports.publish(&request).await
                })
            },
        )
        .await
}

async fn ws_rollback(
    pool: &DatabasePool,
    request: WorkspacePublishRequest,
) -> Result<WorkspaceImpactDecision, WorkspaceRevisionError> {
    PgUnitOfWork::new(pool.clone())
        .run::<WorkspaceImpactDecision, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let request = request.clone();
                Box::pin(async move {
                    let mut ports = PgWorkspaceRevision::new(connection);
                    ports.rollback(&request).await
                })
            },
        )
        .await
}

async fn ws_publish_doc(
    pool: &DatabasePool,
    baseline: &WorkspaceDocument,
    candidate: &WorkspaceDocument,
    expected_pointer_version: i64,
    actor_id: &str,
    now: i64,
) -> WorkspaceImpactDecision {
    let assessment = ws_assessment(pool, baseline, candidate).await;
    let decision = assessment.decide(
        MenuHumanDecision::PublishApproved,
        Some(actor_id.to_owned()),
    );
    ws_publish(
        pool,
        ws_request(
            COMPANY,
            candidate.version,
            expected_pointer_version,
            decision,
            actor_id,
            now,
        ),
    )
    .await
    .unwrap()
}

fn ws_db_code(error: &sqlx::Error) -> Option<String> {
    error
        .as_database_error()
        .and_then(|e| e.code())
        .as_deref()
        .map(str::to_owned)
}

async fn ws_mint_grant_raw(
    pool: &DatabasePool,
    grant_id: &str,
    candidate_version: i64,
    candidate_hash: &str,
    baseline_version: i64,
    baseline_hash: &str,
    menu_hash: &str,
    actor_id: &str,
    expected_pointer_version: i64,
    granted_at: i64,
    requires_organization: bool,
) -> Result<String, sqlx::Error> {
    sqlx::query_scalar::<_, String>(
        "SELECT public.workspace_document_create_activation_grant($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,'{}'::text[])",
    )
    .bind(grant_id)
    .bind(COMPANY)
    .bind(WS)
    .bind(MENU)
    .bind(candidate_version)
    .bind(candidate_hash)
    .bind(baseline_version)
    .bind(baseline_hash)
    .bind(menu_hash)
    .bind(actor_id)
    .bind(expected_pointer_version)
    .bind(granted_at)
    .bind(granted_at + 300_000)
    .bind(requires_organization)
    .fetch_one(pool.raw())
    .await
}

async fn ws_mint_grant(
    pool: &DatabasePool,
    grant_id: &str,
    baseline: &WorkspaceDocument,
    candidate: &WorkspaceDocument,
    actor_id: &str,
    expected_pointer_version: i64,
    granted_at: i64,
    requires_organization: bool,
) -> Result<String, sqlx::Error> {
    let menu_hash = ws_assessment(pool, baseline, candidate).await.menu_hash;
    ws_mint_grant_raw(
        pool,
        grant_id,
        candidate.version,
        &candidate.content_hash(),
        baseline.version,
        &baseline.content_hash(),
        &menu_hash,
        actor_id,
        expected_pointer_version,
        granted_at,
        requires_organization,
    )
    .await
}

#[test]
fn workspace_revision_scoped_publication_replay_and_state_gate() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            ws_seed_principals(&pool).await;
            ws_bootstrap_menu(&pool).await;

            let doc1 = ws_document(1, "Shift workspace", "ext/shift-record", false, "published");
            let record = ws_record(doc1.clone());
            assert_eq!(
                ws_insert(&pool, record.clone()).await.unwrap(),
                WorkspaceRevisionInsert::Inserted
            );
            assert_eq!(
                ws_insert(&pool, record.clone()).await.unwrap(),
                WorkspaceRevisionInsert::Replayed
            );
            let conflict = ws_record(ws_document(
                1,
                "Other title",
                "ext/shift-record",
                false,
                "published",
            ));
            let err = ws_insert(&pool, conflict).await.unwrap_err();
            assert_eq!(ws_code(&err), "WORKSPACE_REVISION_CONFLICT");

            let saved = ws_read(&pool, COMPANY, WS, 1).await.unwrap().unwrap();
            assert_eq!(saved.document, doc1);
            assert_eq!(saved.created_by, "editor-1");
            assert!(
                ws_read(&pool, "other-company", WS, 1)
                    .await
                    .unwrap()
                    .is_none()
            );
            assert!(
                ws_read(&pool, COMPANY, "workspace-other", 1)
                    .await
                    .unwrap()
                    .is_none()
            );
            let by_menu = ws_read_by_menu(&pool, COMPANY, MENU, 1)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(by_menu.document, doc1);
            assert!(ws_active(&pool).await.unwrap().is_none());

            let assessment = ws_assessment(&pool, &doc1, &doc1).await;
            assert_eq!(assessment.reasons, vec![WorkspaceImpactReason::NoChange]);
            let decision = assessment.decide(
                MenuHumanDecision::PublishApproved,
                Some("approver-1".to_owned()),
            );
            let wrong_scope = ws_request(
                "other-company",
                1,
                0,
                decision.clone(),
                "approver-1",
                1_700_000_100,
            );
            let err = ws_publish(&pool, wrong_scope).await.unwrap_err();
            assert_eq!(ws_code(&err), "WORKSPACE_REVISION_NOT_FOUND");
            assert!(ws_active(&pool).await.unwrap().is_none());

            let applied = ws_publish(
                &pool,
                ws_request(COMPANY, 1, 0, decision, "approver-1", 1_700_000_100),
            )
            .await
            .unwrap();
            assert_eq!(applied.decision, MenuHumanDecision::PublishApproved);
            assert_eq!(applied.actor_id.as_deref(), Some("approver-1"));
            assert_eq!(applied.assessment.baseline_version, 1);
            assert_eq!(applied.assessment.candidate_version, 1);
            let pointer = ws_active(&pool).await.unwrap().unwrap();
            assert_eq!(pointer.company_id, COMPANY);
            assert_eq!(pointer.workspace_id, WS);
            assert_eq!(pointer.menu_id, MENU);
            assert_eq!(pointer.version, 1);
            assert_eq!(pointer.pointer_version, 1);
            let active_doc = ws_active_revision(&pool).await.unwrap().unwrap();
            assert_eq!(active_doc.document, doc1);

            let draft_doc = ws_document(9, "Draft workspace", "ext/shift-record", false, "draft");
            assert_eq!(
                ws_insert(&pool, ws_record(draft_doc.clone()))
                    .await
                    .unwrap(),
                WorkspaceRevisionInsert::Inserted
            );
            let draft_assessment = ws_assessment(&pool, &doc1, &draft_doc).await;
            let draft_decision = draft_assessment.decide(
                MenuHumanDecision::PublishApproved,
                Some("approver-1".to_owned()),
            );
            let err = ws_publish(
                &pool,
                ws_request(COMPANY, 9, 1, draft_decision, "approver-1", 1_700_000_200),
            )
            .await
            .unwrap_err();
            assert_eq!(ws_code(&err), "WORKSPACE_REVISION_NOT_PUBLISHED");
            let pointer = ws_active(&pool).await.unwrap().unwrap();
            assert_eq!(pointer.version, 1);
            assert_eq!(pointer.pointer_version, 1);
        })
    });
}

#[test]
fn workspace_revision_stale_version_and_unauthorized_structural_publication() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            ws_seed_principals(&pool).await;
            ws_bootstrap_menu(&pool).await;

            let doc1 = ws_document(1, "Shift workspace", "ext/shift-record", false, "published");
            ws_insert(&pool, ws_record(doc1.clone())).await.unwrap();
            ws_publish_doc(&pool, &doc1, &doc1, 0, "approver-1", 1_700_000_100).await;

            let doc2 = ws_document(2, "Shift boards", "ext/shift-record", false, "published");
            ws_insert(&pool, ws_record(doc2.clone())).await.unwrap();
            let assessment12 = ws_assessment(&pool, &doc1, &doc2).await;
            assert_eq!(
                assessment12.reasons,
                vec![WorkspaceImpactReason::PresentationOnly]
            );
            assert!(assessment12.routes.is_empty());
            let stale_decision = ws_assessment(&pool, &doc1, &doc1).await.decide(
                MenuHumanDecision::PublishApproved,
                Some("approver-1".to_owned()),
            );
            let err = ws_publish(
                &pool,
                ws_request(COMPANY, 2, 1, stale_decision, "approver-1", 1_700_000_200),
            )
            .await
            .unwrap_err();
            assert_eq!(ws_code(&err), "WORKSPACE_IMPACT_STALE_DECISION");
            let pointer = ws_active(&pool).await.unwrap().unwrap();
            assert_eq!(pointer.version, 1);
            assert_eq!(pointer.pointer_version, 1);

            let fresh_decision = assessment12.decide(
                MenuHumanDecision::PublishApproved,
                Some("approver-1".to_owned()),
            );
            let err = ws_publish(
                &pool,
                ws_request(
                    COMPANY,
                    2,
                    0,
                    fresh_decision.clone(),
                    "approver-1",
                    1_700_000_200,
                ),
            )
            .await
            .unwrap_err();
            assert_eq!(ws_code(&err), "WORKSPACE_REVISION_STALE_POINTER");
            let pointer = ws_active(&pool).await.unwrap().unwrap();
            assert_eq!(pointer.version, 1);
            assert_eq!(pointer.pointer_version, 1);

            let applied = ws_publish(
                &pool,
                ws_request(COMPANY, 2, 1, fresh_decision, "approver-1", 1_700_000_200),
            )
            .await
            .unwrap();
            assert_eq!(applied.assessment.baseline_version, 1);
            assert_eq!(applied.assessment.candidate_version, 2);
            let pointer = ws_active(&pool).await.unwrap().unwrap();
            assert_eq!(pointer.version, 2);
            assert_eq!(pointer.pointer_version, 2);

            let doc3 = ws_document(3, "Shift boards", "ext/shift-board", true, "published");
            ws_insert(&pool, ws_record(doc3.clone())).await.unwrap();
            let assessment23 = ws_assessment(&pool, &doc2, &doc3).await;
            assert!(assessment23.diff.structural);
            assert!(assessment23.contains(WorkspaceImpactReason::StructuralChange));
            assert_eq!(assessment23.routes.len(), 1);
            assert_eq!(assessment23.routes[0].kind, ApprovalRouteKind::Organization);
            assert_eq!(assessment23.routes[0].role, None);

            let no_actor = assessment23.decide(MenuHumanDecision::PublishApproved, None);
            let err = ws_publish(
                &pool,
                ws_request(COMPANY, 3, 2, no_actor, "approver-1", 1_700_000_300),
            )
            .await
            .unwrap_err();
            assert_eq!(ws_code(&err), "WORKSPACE_REVISION_INPUT_INVALID");

            let decision3 = assessment23.decide(
                MenuHumanDecision::PublishApproved,
                Some("reviewer-1".to_owned()),
            );
            let err = ws_publish(
                &pool,
                ws_request(COMPANY, 3, 2, decision3, "reviewer-1", 1_700_000_300),
            )
            .await
            .unwrap_err();
            assert_eq!(ws_code(&err), "WORKSPACE_REVISION_NOT_AUTHORIZED");
            let pointer = ws_active(&pool).await.unwrap().unwrap();
            assert_eq!(pointer.version, 2);
            assert_eq!(pointer.pointer_version, 2);

            let applied = ws_publish_doc(&pool, &doc2, &doc3, 2, "approver-1", 1_700_000_300).await;
            assert!(applied.assessment.diff.structural);
            assert_eq!(applied.assessment.candidate_version, 3);
            let pointer = ws_active(&pool).await.unwrap().unwrap();
            assert_eq!(pointer.version, 3);
            assert_eq!(pointer.pointer_version, 3);
            let active_doc = ws_active_revision(&pool).await.unwrap().unwrap();
            assert_eq!(active_doc.document, doc3);
        })
    });
}

#[test]
fn workspace_revision_rollback_approvals_and_malformed_sql_document() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            ws_seed_principals(&pool).await;
            ws_bootstrap_menu(&pool).await;

            let doc1 = ws_document(1, "Shift workspace", "ext/shift-record", false, "published");
            let doc2 = ws_document(2, "Shift boards", "ext/shift-record", false, "published");
            ws_insert(&pool, ws_record(doc1.clone())).await.unwrap();
            ws_insert(&pool, ws_record(doc2.clone())).await.unwrap();
            ws_publish_doc(&pool, &doc1, &doc1, 0, "approver-1", 1_700_000_100).await;
            ws_publish_doc(&pool, &doc1, &doc2, 1, "approver-1", 1_700_000_200).await;
            let pointer = ws_active(&pool).await.unwrap().unwrap();
            assert_eq!(pointer.version, 2);
            assert_eq!(pointer.pointer_version, 2);

            let rollback_assessment = ws_assessment(&pool, &doc2, &doc1).await;
            assert!(rollback_assessment.contains(WorkspaceImpactReason::VersionNotAdvancing));
            assert!(
                rollback_assessment
                    .routes
                    .iter()
                    .any(|route| route.kind == ApprovalRouteKind::Organization)
            );
            let rollback_decision = rollback_assessment.decide(
                MenuHumanDecision::PublishApproved,
                Some("approver-1".to_owned()),
            );
            let denied_decision = rollback_assessment.decide(
                MenuHumanDecision::PublishApproved,
                Some("reviewer-1".to_owned()),
            );
            let err = ws_rollback(
                &pool,
                ws_request(COMPANY, 1, 2, denied_decision, "reviewer-1", 1_700_000_300),
            )
            .await
            .unwrap_err();
            assert_eq!(ws_code(&err), "WORKSPACE_REVISION_NOT_AUTHORIZED");
            let pointer = ws_active(&pool).await.unwrap().unwrap();
            assert_eq!(pointer.version, 2);
            assert_eq!(pointer.pointer_version, 2);

            let stale_decision = ws_assessment(&pool, &doc1, &doc2).await.decide(
                MenuHumanDecision::PublishApproved,
                Some("approver-1".to_owned()),
            );
            let err = ws_rollback(
                &pool,
                ws_request(COMPANY, 1, 2, stale_decision, "approver-1", 1_700_000_300),
            )
            .await
            .unwrap_err();
            assert_eq!(ws_code(&err), "WORKSPACE_IMPACT_STALE_DECISION");

            let applied = ws_rollback(
                &pool,
                ws_request(
                    COMPANY,
                    1,
                    2,
                    rollback_decision,
                    "approver-1",
                    1_700_000_300,
                ),
            )
            .await
            .unwrap();
            assert_eq!(applied.decision, MenuHumanDecision::PublishApproved);
            assert_eq!(applied.assessment.baseline_version, 2);
            assert_eq!(applied.assessment.candidate_version, 1);
            assert!(
                applied
                    .assessment
                    .contains(WorkspaceImpactReason::VersionNotAdvancing)
            );
            let pointer = ws_active(&pool).await.unwrap().unwrap();
            assert_eq!(pointer.version, 1);
            assert_eq!(pointer.pointer_version, 3);

            ws_publish_doc(&pool, &doc1, &doc2, 3, "approver-1", 1_700_000_400).await;
            let pointer = ws_active(&pool).await.unwrap().unwrap();
            assert_eq!(pointer.version, 2);
            assert_eq!(pointer.pointer_version, 4);

            let bad_doc = ws_document(
                90,
                "Malformed workspace",
                "ext/shift-record",
                false,
                "published",
            );
            let bad_json = serde_json::to_string(&serde_json::to_value(&bad_doc).unwrap()).unwrap();
            let zeros = "0".repeat(64);
            sqlx::query(
                "INSERT INTO public.workspace_document_revisions(company_id,workspace_id,menu_id,version,state,content_hash,document_json,created_by,created_at) VALUES ($1,$2,$3,$4,$5,$6,$7::jsonb,$8,$9)",
            )
            .bind(COMPANY)
            .bind(WS)
            .bind(MENU)
            .bind(90_i64)
            .bind("published")
            .bind(&zeros)
            .bind(&bad_json)
            .bind("editor-1")
            .bind(1_700_000_900_i64)
            .execute(pool.raw())
            .await
            .unwrap();
            let err = ws_read(&pool, COMPANY, WS, 90).await.unwrap_err();
            assert_eq!(ws_code(&err), "WORKSPACE_REVISION_STORED_INVALID");

            let doc91 = ws_document(
                91,
                "Malformed workspace",
                "ext/shift-record",
                false,
                "published",
            );
            let mut bad_value = serde_json::to_value(&doc91).unwrap();
            bad_value
                .as_object_mut()
                .unwrap()
                .insert("script".to_owned(), json!("alert(1)"));
            let bad_json = serde_json::to_string(&bad_value).unwrap();
            sqlx::query(
                "INSERT INTO public.workspace_document_revisions(company_id,workspace_id,menu_id,version,state,content_hash,document_json,created_by,created_at) VALUES ($1,$2,$3,$4,$5,$6,$7::jsonb,$8,$9)",
            )
            .bind(COMPANY)
            .bind(WS)
            .bind(MENU)
            .bind(91_i64)
            .bind("published")
            .bind(doc91.content_hash())
            .bind(&bad_json)
            .bind("editor-1")
            .bind(1_700_000_910_i64)
            .execute(pool.raw())
            .await
            .unwrap();
            let err = ws_read(&pool, COMPANY, WS, 91).await.unwrap_err();
            assert_eq!(ws_code(&err), "WORKSPACE_REVISION_STORED_INVALID");

            let doc92 = ws_document(
                92,
                "Malformed workspace",
                "ext/shift-record",
                false,
                "published",
            );
            let mut mismatch = serde_json::to_value(&doc92).unwrap();
            mismatch
                .as_object_mut()
                .unwrap()
                .insert("menuId".to_owned(), json!("menu-other"));
            let mismatch_json = serde_json::to_string(&mismatch).unwrap();
            let insert_err = sqlx::query(
                "INSERT INTO public.workspace_document_revisions(company_id,workspace_id,menu_id,version,state,content_hash,document_json,created_by,created_at) VALUES ($1,$2,$3,$4,$5,$6,$7::jsonb,$8,$9)",
            )
            .bind(COMPANY)
            .bind(WS)
            .bind(MENU)
            .bind(92_i64)
            .bind("published")
            .bind(&zeros)
            .bind(&mismatch_json)
            .bind("editor-1")
            .bind(1_700_000_920_i64)
            .execute(pool.raw())
            .await
            .unwrap_err();
            assert_eq!(
                insert_err
                    .as_database_error()
                    .and_then(|e| e.code())
                    .as_deref(),
                Some("23514"),
                "{insert_err}"
            );

            let update = sqlx::query(
                "UPDATE public.workspace_document_revisions SET created_by='other' WHERE company_id=$1 AND workspace_id=$2 AND version=1",
            )
            .bind(COMPANY)
            .bind(WS)
            .execute(pool.raw())
            .await
            .unwrap_err();
            assert_eq!(
                update.as_database_error().and_then(|e| e.code()).as_deref(),
                Some("23514"),
                "{update}"
            );
            let delete = sqlx::query(
                "DELETE FROM public.workspace_document_revisions WHERE company_id=$1 AND workspace_id=$2 AND version=1",
            )
            .bind(COMPANY)
            .bind(WS)
            .execute(pool.raw())
            .await
            .unwrap_err();
            assert_eq!(
                delete.as_database_error().and_then(|e| e.code()).as_deref(),
                Some("23514"),
                "{delete}"
            );
            let pointer = ws_active(&pool).await.unwrap().unwrap();
            assert_eq!(pointer.version, 2);
            assert_eq!(pointer.pointer_version, 4);
        })
    });
}

#[test]
fn workspace_revision_same_actor_forged_actor_unknown_principal_and_sql_bypass_denied() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            ws_seed_principals(&pool).await;
            ws_bootstrap_menu(&pool).await;

            let doc1 = ws_document(1, "Shift workspace", "ext/shift-record", false, "published");
            let doc2 = ws_document(2, "Shift boards", "ext/shift-record", false, "published");
            ws_insert(&pool, ws_record(doc1.clone())).await.unwrap();
            ws_insert(&pool, ws_record(doc2.clone())).await.unwrap();
            let assessment = ws_assessment(&pool, &doc1, &doc1).await;

            let same_actor = assessment.decide(
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
            );
            let err = ws_publish(
                &pool,
                ws_request(COMPANY, 1, 0, same_actor, "editor-1", 1_700_000_100),
            )
            .await
            .unwrap_err();
            assert_eq!(ws_code(&err), "WORKSPACE_REVISION_NOT_AUTHORIZED");
            assert!(ws_active(&pool).await.unwrap().is_none());

            let forged_binding = assessment.decide(
                MenuHumanDecision::PublishApproved,
                Some("approver-1".to_owned()),
            );
            let err = ws_publish(
                &pool,
                ws_request(COMPANY, 1, 0, forged_binding, "reviewer-1", 1_700_000_100),
            )
            .await
            .unwrap_err();
            assert_eq!(ws_code(&err), "WORKSPACE_REVISION_NOT_AUTHORIZED");

            let unknown = assessment.decide(
                MenuHumanDecision::PublishApproved,
                Some("ghost-1".to_owned()),
            );
            let err = ws_publish(
                &pool,
                ws_request(COMPANY, 1, 0, unknown, "ghost-1", 1_700_000_100),
            )
            .await
            .unwrap_err();
            assert_eq!(ws_code(&err), "WORKSPACE_REVISION_NOT_AUTHORIZED");

            let mut forged_hash = assessment.decide(
                MenuHumanDecision::PublishApproved,
                Some("approver-1".to_owned()),
            );
            forged_hash.candidate_hash = "0".repeat(64);
            let err = ws_publish(
                &pool,
                ws_request(COMPANY, 1, 0, forged_hash, "approver-1", 1_700_000_100),
            )
            .await
            .unwrap_err();
            assert_eq!(ws_code(&err), "WORKSPACE_IMPACT_STALE_DECISION");
            assert!(ws_active(&pool).await.unwrap().is_none());

            let forged_creator = WorkspaceRevisionRecord {
                document: ws_document(
                    3,
                    "Forged workspace",
                    "ext/shift-record",
                    false,
                    "published",
                ),
                created_by: "ghost-1".to_owned(),
                created_at: 1_700_000_003,
            };
            let err = ws_insert(&pool, forged_creator).await.unwrap_err();
            assert_eq!(ws_code(&err), "WORKSPACE_REVISION_NOT_AUTHORIZED");

            let err = ws_read(&pool, COMPANY, WS, 9_007_199_254_740_992)
                .await
                .unwrap_err();
            assert_eq!(ws_code(&err), "WORKSPACE_REVISION_INPUT_INVALID");

            ws_publish_doc(&pool, &doc1, &doc1, 0, "approver-1", 1_700_000_100).await;
            let pointer = ws_active(&pool).await.unwrap().unwrap();
            assert_eq!(pointer.version, 1);
            assert_eq!(pointer.pointer_version, 1);
            let consumed: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM public.workspace_document_activation_grants WHERE company_id=$1 AND workspace_id=$2 AND consumed_at IS NOT NULL",
            )
            .bind(COMPANY)
            .bind(WS)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(consumed, 1);

            let bypass = sqlx::query(
                "UPDATE public.workspace_document_active SET version=2,pointer_version=2,updated_at=1700000600 WHERE company_id=$1 AND workspace_id=$2",
            )
            .bind(COMPANY)
            .bind(WS)
            .execute(pool.raw())
            .await
            .unwrap_err();
            assert_eq!(
                bypass.as_database_error().and_then(|e| e.code()).as_deref(),
                Some("23514"),
                "{bypass}"
            );

            let assessment12 = ws_assessment(&pool, &doc1, &doc2).await;
            let forged_grant = sqlx::query(
                "INSERT INTO public.workspace_document_activation_grants(grant_id,company_id,workspace_id,menu_id,candidate_version,candidate_hash,baseline_version,baseline_hash,menu_hash,actor_id,expected_pointer_version,granted_at,expires_at) VALUES ('forged-grant',$1,$2,$3,2,$4,1,$5,$6,'editor-1',1,1700000500,1700000800)",
            )
            .bind(COMPANY)
            .bind(WS)
            .bind(MENU)
            .bind(doc2.content_hash())
            .bind(doc1.content_hash())
            .bind(&assessment12.menu_hash)
            .execute(pool.raw())
            .await
            .unwrap_err();
            assert_eq!(
                forged_grant
                    .as_database_error()
                    .and_then(|e| e.code())
                    .as_deref(),
                Some("23514"),
                "{forged_grant}"
            );

            let pointer = ws_active(&pool).await.unwrap().unwrap();
            assert_eq!(pointer.version, 1);
            assert_eq!(pointer.pointer_version, 1);
        })
    });
}

#[test]
fn workspace_revision_database_grant_forgery_denied() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            ws_seed_principals(&pool).await;
            ws_bootstrap_menu(&pool).await;

            let doc1 = ws_document(1, "Shift workspace", "ext/shift-record", false, "published");
            let doc2 = ws_document(2, "Shift boards", "ext/shift-record", false, "published");
            let doc3 = ws_document(3, "Shift boards", "ext/shift-board", true, "published");
            let doc4 = ws_document(4, "Shift desk", "ext/shift-board", true, "published");
            for document in [&doc1, &doc2, &doc3, &doc4] {
                ws_insert(&pool, ws_record(document.clone())).await.unwrap();
            }
            ws_publish_doc(&pool, &doc1, &doc1, 0, "approver-1", 1_700_000_100).await;
            ws_publish_doc(&pool, &doc1, &doc2, 1, "approver-1", 1_700_000_200).await;

            let err = ws_mint_grant(
                &pool,
                "forged-reviewer-structural",
                &doc2,
                &doc3,
                "reviewer-1",
                2,
                1_700_000_500,
                false,
            )
            .await
            .unwrap_err();
            assert_eq!(ws_db_code(&err).as_deref(), Some("23514"), "{err}");
            let err = ws_mint_grant(
                &pool,
                "forged-reviewer-organization",
                &doc2,
                &doc3,
                "reviewer-1",
                2,
                1_700_000_510,
                true,
            )
            .await
            .unwrap_err();
            assert_eq!(ws_db_code(&err).as_deref(), Some("23514"), "{err}");

            let structural = ws_assessment(&pool, &doc2, &doc3).await;
            let decision = structural.decide(
                MenuHumanDecision::PublishApproved,
                Some("reviewer-1".to_owned()),
            );
            let err = ws_publish(
                &pool,
                ws_request(COMPANY, 3, 2, decision, "reviewer-1", 1_700_000_600),
            )
            .await
            .unwrap_err();
            assert_eq!(ws_code(&err), "WORKSPACE_REVISION_NOT_AUTHORIZED");
            let pointer = ws_active(&pool).await.unwrap().unwrap();
            assert_eq!(pointer.version, 2);
            assert_eq!(pointer.pointer_version, 2);

            ws_publish_doc(&pool, &doc2, &doc3, 2, "approver-1", 1_700_000_700).await;

            let err = ws_mint_grant(
                &pool,
                "forged-same-actor",
                &doc2,
                &doc3,
                "editor-1",
                2,
                1_700_000_800,
                true,
            )
            .await
            .unwrap_err();
            assert_eq!(ws_db_code(&err).as_deref(), Some("23514"), "{err}");

            let menu_hash = ws_assessment(&pool, &doc2, &doc3).await.menu_hash;
            let err = ws_mint_grant_raw(
                &pool,
                "forged-candidate-hash",
                3,
                &"0".repeat(64),
                2,
                &doc2.content_hash(),
                &menu_hash,
                "approver-1",
                2,
                1_700_000_810,
                true,
            )
            .await
            .unwrap_err();
            assert_eq!(ws_db_code(&err).as_deref(), Some("23514"), "{err}");
            let err = ws_mint_grant_raw(
                &pool,
                "forged-baseline-hash",
                3,
                &doc3.content_hash(),
                2,
                &"0".repeat(64),
                &menu_hash,
                "approver-1",
                2,
                1_700_000_820,
                true,
            )
            .await
            .unwrap_err();
            assert_eq!(ws_db_code(&err).as_deref(), Some("23514"), "{err}");

            let err = ws_mint_grant(
                &pool,
                "forged-rollback",
                &doc3,
                &doc2,
                "reviewer-1",
                3,
                1_700_000_900,
                false,
            )
            .await
            .unwrap_err();
            assert_eq!(ws_db_code(&err).as_deref(), Some("23514"), "{err}");

            let minted = ws_mint_grant(
                &pool,
                "reviewer-presentation-grant",
                &doc3,
                &doc4,
                "reviewer-1",
                3,
                1_700_001_000,
                false,
            )
            .await
            .unwrap();
            assert_eq!(minted, "reviewer-presentation-grant");

            ws_publish_doc(&pool, &doc3, &doc4, 3, "reviewer-1", 1_700_001_100).await;
            let pointer = ws_active(&pool).await.unwrap().unwrap();
            assert_eq!(pointer.version, 4);
            assert_eq!(pointer.pointer_version, 4);
            let consumed: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM public.workspace_document_activation_grants WHERE company_id=$1 AND workspace_id=$2 AND consumed_at IS NOT NULL",
            )
            .bind(COMPANY)
            .bind(WS)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(consumed, 4);
        })
    });
}

#[test]
fn workspace_revision_publish_under_pg_catalog_search_path() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            ws_seed_principals(&pool).await;
            ws_bootstrap_menu(&pool).await;

            let doc1 = ws_document(1, "Shift workspace", "ext/shift-record", false, "published");
            ws_insert(&pool, ws_record(doc1.clone())).await.unwrap();
            let assessment = ws_assessment(&pool, &doc1, &doc1).await;
            let decision = assessment.decide(
                MenuHumanDecision::PublishApproved,
                Some("approver-1".to_owned()),
            );
            let applied = ws_publish_locked(
                &pool,
                ws_request(COMPANY, 1, 0, decision, "approver-1", 1_700_000_100),
            )
            .await
            .unwrap();
            assert_eq!(applied.decision, MenuHumanDecision::PublishApproved);
            assert_eq!(applied.actor_id.as_deref(), Some("approver-1"));
            let pointer = ws_active(&pool).await.unwrap().unwrap();
            assert_eq!(pointer.version, 1);
            assert_eq!(pointer.pointer_version, 1);
        })
    });
}
