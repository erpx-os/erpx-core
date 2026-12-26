use erpx_agent_server::public::supplementary_menu::{
    MenuDefinition, MenuHumanDecision, MenuImpactLevel, MenuImpactReason, MenuPublishGate,
    MenuPublishGateReason, MenuPublishInput, MenuPublishOutcome, MenuSubmissionEditInput,
    MenuSubmissionEditRecord, MenuSubmissionInput, MenuSubmissionValue, PgSupplementaryMenu,
    StoredMenuSubmission, SupplementaryMenuError, SupplementaryMenuPorts, ValidatedMenuSubmission,
    edit_menu_submission, publish_initial_menu_definition, publish_menu_definition,
    submit_menu_submission,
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
    collections::{BTreeMap, BTreeSet},
    str::FromStr,
    sync::{Arc, Mutex, atomic::{AtomicU64, Ordering}},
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
    routed_input(
        draft,
        decision,
        actor_id,
        permission,
        version_in_use,
        &[],
        false,
        None,
    )
}

fn routed_input(
    draft: Value,
    decision: MenuHumanDecision,
    actor_id: Option<String>,
    permission: bool,
    version_in_use: i64,
    approver_roles: &[&str],
    organization_approver: bool,
    author_id: Option<&str>,
) -> MenuPublishInput {
    MenuPublishInput {
        draft,
        approved_extension_fields: approved_fields(),
        decision,
        actor_id,
        has_publish_permission: permission,
        version_in_use,
        approver_roles: approver_roles
            .iter()
            .map(|role| role.to_string())
            .collect(),
        organization_approver,
        author_id: author_id.map(str::to_owned),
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
    routed_context(money_write, &[], false, None)
}

fn routed_context(
    money_write: bool,
    approver_roles: &[&str],
    organization_approver: bool,
    author_id: Option<&str>,
) -> MenuPublishContext {
    MenuPublishContext {
        actor_id: Some("editor-1".to_owned()),
        company_id: COMPANY.to_owned(),
        has_publish_permission: true,
        money_write,
        visible_menu_ids: [MENU.to_owned()].into_iter().collect(),
        approved_extension_fields: approved_fields(),
        approver_roles: approver_roles
            .iter()
            .map(|role| role.to_string())
            .collect(),
        organization_approver,
        author_id: author_id.map(str::to_owned),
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
        let retained: Arc<Mutex<Option<DatabasePool>>> = Arc::new(Mutex::new(None));
        let slot = retained.clone();
        let outcome = run_guarded(async {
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
                    max_connections: 2,
                    acquire_timeout: Duration::from_secs(5),
                },
            )
            .await
            .unwrap();
            slot.lock()
                .unwrap_or_else(|error| error.into_inner())
                .replace(pool.clone());
            test(pool.clone()).await;
        })
        .await;
        let pool = retained.lock().unwrap_or_else(|error| error.into_inner()).take();
        if let Some(pool) = pool {
            pool.close().await;
        }
        let cleanup = run_guarded(async {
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
        })
        .await;
        match (outcome, cleanup) {
            (Err(panic), Err(cleanup_panic)) => {
                eprintln!(
                    "owned test database cleanup failed after test panic: {}",
                    panic_text(&cleanup_panic)
                );
                std::panic::resume_unwind(panic);
            }
            (Err(panic), Ok(())) => std::panic::resume_unwind(panic),
            (Ok(()), Err(panic)) => std::panic::resume_unwind(panic),
            (Ok(()), Ok(())) => {}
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
                routed_input(
                    draft("Shift record", 1, false),
                    MenuHumanDecision::SentForReview,
                    Some("author-1".to_owned()),
                    true,
                    0,
                    &[],
                    false,
                    None,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
            assert_eq!(gate.decision, MenuHumanDecision::SentForReview);
            assert_eq!(gate.actor_id.as_deref(), Some("author-1"));
            assert!(reread_published(&pool).await.is_none());
            let (pending, record) = reread_pending(&pool).await.unwrap();
            assert_eq!(pending.version, 1);
            assert_eq!(pending.title, "Shift record");
            assert_eq!(record.decision, MenuHumanDecision::SentForReview);
            assert_eq!(record.actor_id.as_deref(), Some("author-1"));
            assert_eq!(assessment_count(&pool, MENU).await, 4);

            let gate = bootstrap(
                &pool,
                routed_input(
                    draft("Shift record", 1, false),
                    MenuHumanDecision::PublishApproved,
                    Some("editor-1".to_owned()),
                    true,
                    0,
                    &[],
                    true,
                    None,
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
            assert!(reread_pending(&pool).await.is_none());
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

            let mut author_context = routed_context(true, &[], false, None);
            author_context.actor_id = Some("author-1".to_owned());
            let gate = initial_via_http(
                &pool,
                author_context.clone(),
                http_input(
                    draft("Shift record", 1, false),
                    MenuHumanDecision::SentForReview,
                    0,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
            assert_eq!(gate.decision, MenuHumanDecision::SentForReview);
            assert_eq!(gate.actor_id.as_deref(), Some("author-1"));
            assert_eq!(gate.version_in_use, 0);
            assert_eq!(gate.assessment.published_version, 0);
            assert_eq!(gate.assessment.draft_version, 1);
            assert!(reread_published(&pool).await.is_none());
            let (pending, record) = reread_pending(&pool).await.unwrap();
            assert_eq!(pending.version, 1);
            assert_eq!(pending.title, "Shift record");
            assert_eq!(record.outcome, MenuPublishOutcome::RequiresReview);
            assert_eq!(record.decision, MenuHumanDecision::SentForReview);
            assert_eq!(record.actor_id.as_deref(), Some("author-1"));
            assert_eq!(assessment_count(&pool, MENU).await, 2);

            let mut self_context = author_context.clone();
            self_context.organization_approver = true;
            let gate = initial_via_http(
                &pool,
                self_context,
                http_input(
                    draft("Shift record", 1, false),
                    MenuHumanDecision::PublishApproved,
                    0,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
            assert_eq!(gate.reason, MenuPublishGateReason::SelfApprovalDenied);
            assert_eq!(gate.actor_id.as_deref(), Some("author-1"));
            assert!(reread_published(&pool).await.is_none());
            let (pending, record) = reread_pending(&pool).await.unwrap();
            assert_eq!(pending.title, "Shift record");
            assert_eq!(record.decision, MenuHumanDecision::SentForReview);
            assert_eq!(record.actor_id.as_deref(), Some("author-1"));
            assert_eq!(assessment_count(&pool, MENU).await, 3);

            let mut approver_context = routed_context(true, &[], true, None);
            approver_context.actor_id = Some("approver-1".to_owned());
            let gate = initial_via_http(
                &pool,
                approver_context.clone(),
                http_input(
                    draft("Shift notes", 1, false),
                    MenuHumanDecision::PublishApproved,
                    0,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
            assert_eq!(gate.reason, MenuPublishGateReason::SelfApprovalDenied);
            assert_eq!(gate.actor_id.as_deref(), Some("approver-1"));
            assert!(reread_published(&pool).await.is_none());
            let (pending, record) = reread_pending(&pool).await.unwrap();
            assert_eq!(pending.title, "Shift record");
            assert_eq!(record.decision, MenuHumanDecision::SentForReview);
            assert_eq!(record.actor_id.as_deref(), Some("author-1"));
            assert_eq!(assessment_count(&pool, MENU).await, 4);

            let gate = initial_via_http(
                &pool,
                approver_context,
                http_input(
                    draft("Shift record", 1, false),
                    MenuHumanDecision::PublishApproved,
                    0,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
            assert_eq!(gate.reason, MenuPublishGateReason::ApprovedToPublish);
            assert_eq!(gate.actor_id.as_deref(), Some("approver-1"));
            assert_eq!(gate.version_in_use, 0);
            assert!(reread_pending(&pool).await.is_none());
            assert_eq!(assessment_count(&pool, MENU).await, 5);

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
            assert_eq!(assessment_count(&pool, MENU).await, 6);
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
            assert_eq!(assessment_count(&pool, MENU).await, 7);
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
            assert_eq!(assessment_count(&pool, MENU).await, 8);
            assert_eq!(reread_published(&pool).await.unwrap().version, 1);
            assert!(reread_pending(&pool).await.is_some());

            let stored = stored_via_ports(&pool, MENU, 100).await;
            assert_eq!(stored.len(), 8);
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
            assert_eq!(assessment_count(&pool, MENU).await, 8);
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
        routed_input(
            draft("Shift record", 1, false),
            MenuHumanDecision::SentForReview,
            Some("author-1".to_owned()),
            true,
            0,
            &[],
            false,
            None,
        ),
    )
    .await
    .unwrap();
    assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
    let gate = bootstrap(
        pool,
        routed_input(
            draft("Shift record", 1, false),
            MenuHumanDecision::PublishApproved,
            Some("editor-1".to_owned()),
            true,
            0,
            &[],
            true,
            None,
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
    ws_insert_with_fields(pool, record, &approved_fields()).await
}

async fn ws_insert_with_fields(
    pool: &DatabasePool,
    record: WorkspaceRevisionRecord,
    approved: &BTreeSet<String>,
) -> Result<WorkspaceRevisionInsert, WorkspaceRevisionError> {
    let approved = approved.clone();
    PgUnitOfWork::new(pool.clone())
        .run::<WorkspaceRevisionInsert, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let record = record.clone();
                let approved = approved.clone();
                Box::pin(async move {
                    let mut ports = PgWorkspaceRevision::new(connection);
                    ports.insert_revision(&record, &approved).await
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

fn ws_db_message(error: &sqlx::Error) -> Option<String> {
    error.as_database_error().map(|e| e.message().to_owned())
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
            let forged_fields: BTreeSet<String> =
                ["core.shift".to_owned()].into_iter().collect();
            let err = ws_insert_with_fields(&pool, record.clone(), &forged_fields)
                .await
                .unwrap_err();
            assert_eq!(ws_code(&err), "WORKSPACE_REVISION_INPUT_INVALID");
            let stored = ws_read(&pool, COMPANY, WS, 1).await.unwrap().unwrap();
            assert_eq!(stored.document, record.document);
            assert_eq!(stored.created_by, record.created_by);
            assert_eq!(stored.created_at, record.created_at);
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
fn workspace_revision_rollback_to_missing_schema_denied_pointer_unchanged() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            ws_seed_principals(&pool).await;
            let gate = bootstrap(
                &pool,
                routed_input(
                    draft("Shift record", 1, true),
                    MenuHumanDecision::SentForReview,
                    Some("author-1".to_owned()),
                    true,
                    0,
                    &[],
                    false,
                    None,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
            let gate = bootstrap(
                &pool,
                routed_input(
                    draft("Shift record", 1, true),
                    MenuHumanDecision::PublishApproved,
                    Some("editor-1".to_owned()),
                    true,
                    0,
                    &[],
                    true,
                    None,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);

            let doc1 = ws_document(1, "Shift workspace", "ext/shift-record", false, "published");
            let doc2 = ws_document(2, "Shift boards", "ext/shift-record", false, "published");
            ws_insert(&pool, ws_record(doc1.clone())).await.unwrap();
            ws_insert(&pool, ws_record(doc2.clone())).await.unwrap();
            ws_publish_doc(&pool, &doc1, &doc1, 0, "approver-1", 1_700_000_100).await;
            ws_publish_doc(&pool, &doc1, &doc2, 1, "approver-1", 1_700_000_200).await;
            let pointer = ws_active(&pool).await.unwrap().unwrap();
            assert_eq!(pointer.version, 2);
            assert_eq!(pointer.pointer_version, 2);

            let original_definition: Value = sqlx::query_scalar(
                "SELECT definition_json FROM public.supplementary_menu_published WHERE company_id=$1 AND menu_id=$2",
            )
            .bind(COMPANY)
            .bind(MENU)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            let grants_before: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM public.workspace_document_activation_grants WHERE company_id=$1 AND workspace_id=$2",
            )
            .bind(COMPANY)
            .bind(WS)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            let assessments_before = assessment_count(&pool, MENU).await;

            sqlx::query(
                "UPDATE public.supplementary_menu_published \
                 SET definition_json=jsonb_set(definition_json,'{fields}',(SELECT COALESCE(jsonb_agg(elem),'[]'::jsonb) FROM jsonb_array_elements(definition_json->'fields') AS elem WHERE elem->>'name'<>'note')) \
                 WHERE company_id=$1 AND menu_id=$2",
            )
            .bind(COMPANY)
            .bind(MENU)
            .execute(pool.raw())
            .await
            .unwrap();
            let narrowed = reread_published(&pool).await.unwrap();
            let narrowed_names: Vec<&str> =
                narrowed.fields.iter().map(|field| field.name.as_str()).collect();
            assert_eq!(narrowed_names, ["extra"]);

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
            let err = ws_rollback(
                &pool,
                ws_request(COMPANY, 1, 2, rollback_decision, "approver-1", 1_700_000_300),
            )
            .await
            .unwrap_err();
            assert_eq!(ws_code(&err), "WORKSPACE_DOCUMENT_UNKNOWN_FIELD");
            let pointer = ws_active(&pool).await.unwrap().unwrap();
            assert_eq!(pointer.version, 2);
            assert_eq!(pointer.pointer_version, 2);
            let grants_after: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM public.workspace_document_activation_grants WHERE company_id=$1 AND workspace_id=$2",
            )
            .bind(COMPANY)
            .bind(WS)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(grants_after, grants_before);
            assert_eq!(assessment_count(&pool, MENU).await, assessments_before);

            let original_json = serde_json::to_string(&original_definition).unwrap();
            sqlx::query(
                "UPDATE public.supplementary_menu_published SET definition_json=$3::jsonb WHERE company_id=$1 AND menu_id=$2",
            )
            .bind(COMPANY)
            .bind(MENU)
            .bind(&original_json)
            .execute(pool.raw())
            .await
            .unwrap();
            let restored = reread_published(&pool).await.unwrap();
            let restored_names: Vec<&str> =
                restored.fields.iter().map(|field| field.name.as_str()).collect();
            assert!(restored_names.contains(&"note"));

            let rollback_decision = ws_assessment(&pool, &doc2, &doc1)
                .await
                .decide(
                    MenuHumanDecision::PublishApproved,
                    Some("approver-1".to_owned()),
                );
            let applied = ws_rollback(
                &pool,
                ws_request(
                    COMPANY,
                    1,
                    2,
                    rollback_decision,
                    "approver-1",
                    1_700_000_400,
                ),
            )
            .await
            .unwrap();
            assert_eq!(applied.decision, MenuHumanDecision::PublishApproved);
            assert_eq!(applied.assessment.baseline_version, 2);
            assert_eq!(applied.assessment.candidate_version, 1);
            let pointer = ws_active(&pool).await.unwrap().unwrap();
            assert_eq!(pointer.version, 1);
            assert_eq!(pointer.pointer_version, 3);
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

async fn ws_app_tx<'pool>(
    pool: &'pool DatabasePool,
    app_role: &str,
) -> sqlx::Transaction<'pool, sqlx::Postgres> {
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::raw_sql(AssertSqlSafe(format!("SET LOCAL ROLE \"{app_role}\"")))
        .execute(&mut *tx)
        .await
        .unwrap();
    tx
}

async fn ws_set_probe_migration_defaults(pool: &DatabasePool) {
    sqlx::raw_sql(AssertSqlSafe(
        "ALTER DEFAULT PRIVILEGES FOR ROLE erpx_probe_migration IN SCHEMA public \
         GRANT SELECT,INSERT,UPDATE,DELETE ON TABLES TO erpx_probe_app; \
         ALTER DEFAULT PRIVILEGES FOR ROLE erpx_probe_migration IN SCHEMA public \
         GRANT SELECT,INSERT,UPDATE,DELETE ON TABLES TO erpx_probe_jobs; \
         ALTER DEFAULT PRIVILEGES FOR ROLE erpx_probe_migration IN SCHEMA public \
         GRANT USAGE,SELECT ON SEQUENCES TO erpx_probe_app; \
         ALTER DEFAULT PRIVILEGES FOR ROLE erpx_probe_migration IN SCHEMA public \
         GRANT USAGE,SELECT ON SEQUENCES TO erpx_probe_jobs",
    ))
    .execute(pool.raw())
    .await
    .unwrap();
}

fn panic_text(panic: &Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = panic.downcast_ref::<&str>() {
        (*message).to_owned()
    } else if let Some(message) = panic.downcast_ref::<String>() {
        message.clone()
    } else {
        "unknown panic payload".to_owned()
    }
}

async fn run_guarded<F>(checks: F) -> Result<F::Output, Box<dyn std::any::Any + Send + 'static>>
where
    F: std::future::Future,
{
    let mut checks = std::pin::pin!(checks);
    std::future::poll_fn(|context| {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            checks.as_mut().poll(context)
        })) {
            Ok(poll) => poll.map(Ok),
            Err(panic) => std::task::Poll::Ready(Err(panic)),
        }
    })
    .await
}

fn with_probe_database<F, Fut>(test: F)
where
    F: FnOnce(DatabasePool) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    sqlx::test_block_on(async move {
        let fixture_url = std::env::var("ERPX_PROBE_FIXTURE_URL")
            .expect("ERPX_PROBE_FIXTURE_URL required for isolated probe role fixture");
        let fixture_options =
            PgConnectOptions::from_str(&fixture_url).expect("invalid probe fixture URL");
        assert_eq!(fixture_options.get_username(), "erpx_probe_migration");
        assert_eq!(fixture_options.get_database(), Some("postgres"));
        let socket = fixture_options
            .get_socket()
            .expect("probe fixture must use a unix socket")
            .clone();
        assert!(socket.is_absolute(), "probe fixture socket must be absolute");
        let link =
            std::fs::symlink_metadata(&socket).expect("probe fixture socket directory must exist");
        assert!(
            link.is_dir() && !link.file_type().is_symlink(),
            "probe fixture socket directory must not be a symlink"
        );
        let socket = std::fs::canonicalize(&socket)
            .expect("probe fixture socket directory must canonicalize");
        let tmp = std::fs::canonicalize("/tmp").expect("/tmp must canonicalize");
        let temp =
            std::fs::canonicalize(std::env::temp_dir()).expect("temporary directory must canonicalize");
        assert_ne!(
            socket, tmp,
            "probe fixture socket must not be the shared /tmp directory itself"
        );
        assert_ne!(
            socket, temp,
            "probe fixture socket must not be the shared temporary directory itself"
        );
        assert!(
            socket.parent() == Some(tmp.as_path()) || socket.parent() == Some(temp.as_path()),
            "probe fixture socket directory must be a private folder directly under /tmp or the temporary directory"
        );
        use std::os::unix::fs::{FileTypeExt, MetadataExt};
        let directory = std::fs::metadata(&socket).unwrap();
        assert!(
            directory.is_dir() && directory.mode() & 0o077 == 0,
            "probe fixture socket directory must be owner-only private"
        );
        let socket_file = socket.join(format!(".s.PGSQL.{}", fixture_options.get_port()));
        let socket_file =
            std::fs::metadata(&socket_file).expect("probe fixture socket file must exist");
        assert!(
            socket_file.file_type().is_socket(),
            "probe fixture socket file must be a socket"
        );
        assert_eq!(
            directory.uid(),
            socket_file.uid(),
            "probe fixture socket directory must be owned by the socket owner"
        );
        let mut admin = PgConnection::connect_with(&fixture_options)
            .await
            .expect("probe migration role unavailable");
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
        let name = format!("erpx_probe_{token}");
        let lease = format!("erpx-probe-role-test:{token}");
        sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE DATABASE \"{name}\" OWNER erpx_probe_migration TEMPLATE template0"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let retained: Arc<Mutex<Option<DatabasePool>>> = Arc::new(Mutex::new(None));
        let slot = retained.clone();
        let outcome = run_guarded(async {
            sqlx::raw_sql(AssertSqlSafe(format!(
                "REVOKE CONNECT ON DATABASE \"{name}\" FROM PUBLIC; GRANT CONNECT ON DATABASE \"{name}\" TO erpx_probe_app, erpx_probe_jobs; COMMENT ON DATABASE \"{name}\" IS '{lease}'"
            )))
            .execute(&mut admin)
            .await
            .unwrap();
            let config =
                DatabaseConfig::from_options(fixture_options.clone().database(&name)).unwrap();
            let pool = connect_pool(
                &config,
                PoolLimits {
                    max_connections: 2,
                    acquire_timeout: Duration::from_secs(5),
                },
            )
            .await
            .unwrap();
            slot.lock()
                .unwrap_or_else(|error| error.into_inner())
                .replace(pool.clone());
            ws_set_probe_migration_defaults(&pool).await;
            test(pool.clone()).await;
        })
        .await;
        let pool = retained.lock().unwrap_or_else(|error| error.into_inner()).take();
        if let Some(pool) = pool {
            pool.close().await;
        }
        let cleanup = run_guarded(async {
            let ownership = sqlx::query(
                "SELECT pg_get_userbyid(datdba)::text owner,shobj_description(oid,'pg_database') lease FROM pg_database WHERE datname=$1",
            )
            .bind(&name)
            .fetch_one(&mut admin)
            .await
            .unwrap();
            assert_eq!(ownership.get::<String, _>("owner"), "erpx_probe_migration");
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
                        "owned probe database cleanup failed (SQLSTATE {:?})",
                        error.as_database_error().and_then(|e| e.code())
                    ),
                }
            }
        })
        .await;
        match (outcome, cleanup) {
            (Err(panic), Err(cleanup_panic)) => {
                eprintln!(
                    "owned probe database cleanup failed after test panic: {}",
                    panic_text(&cleanup_panic)
                );
                std::panic::resume_unwind(panic);
            }
            (Err(panic), Ok(())) => std::panic::resume_unwind(panic),
            (Ok(()), Err(panic)) => std::panic::resume_unwind(panic),
            (Ok(()), Ok(())) => {}
        }
    });
}

#[test]
#[ignore = "requires isolated PostgreSQL role fixture"]
fn workspace_revision_app_role_activation_grant_boundary() {
    with_probe_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            let privileges = sqlx::query(
                "SELECT has_table_privilege('erpx_probe_app','public.workspace_document_activation_grants','INSERT') AS app_insert,has_table_privilege('erpx_probe_app','public.workspace_document_activation_grants','UPDATE') AS app_update,has_table_privilege('erpx_probe_app','public.workspace_document_activation_grants','DELETE') AS app_delete,has_table_privilege('erpx_probe_app','public.workspace_document_activation_grants','TRUNCATE') AS app_truncate,has_table_privilege('erpx_probe_jobs','public.workspace_document_activation_grants','INSERT') AS jobs_insert,has_table_privilege('erpx_probe_jobs','public.workspace_document_activation_grants','UPDATE') AS jobs_update,has_table_privilege('erpx_probe_jobs','public.workspace_document_activation_grants','DELETE') AS jobs_delete,has_table_privilege('erpx_probe_jobs','public.workspace_document_activation_grants','TRUNCATE') AS jobs_truncate",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            for alias in [
                "app_insert",
                "app_update",
                "app_delete",
                "app_truncate",
                "jobs_insert",
                "jobs_update",
                "jobs_delete",
                "jobs_truncate",
            ] {
                assert!(
                    !privileges.get::<bool, _>(alias),
                    "migration must leave {alias} denied"
                );
            }
            let gate = sqlx::query(
                "SELECT current_user::text AS actor,session_user::text AS session_actor,rolsuper,rolcreaterole,EXISTS(SELECT 1 FROM pg_roles WHERE rolname='erpx_probe_app') AS app_exists,COALESCE((SELECT rolcanlogin FROM pg_roles WHERE rolname='erpx_probe_app'),false) AS app_canlogin,pg_has_role(current_user::text,'erpx_probe_app','MEMBER') AS app_member,EXISTS(SELECT 1 FROM pg_roles WHERE rolname='erpx_probe_jobs') AS jobs_exists,COALESCE((SELECT rolcanlogin FROM pg_roles WHERE rolname='erpx_probe_jobs'),false) AS jobs_canlogin FROM pg_roles WHERE rolname=current_user",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(gate.get::<String, _>("actor"), "erpx_probe_migration");
            assert_eq!(
                gate.get::<String, _>("session_actor"),
                "erpx_probe_migration"
            );
            assert!(!gate.get::<bool, _>("rolsuper"));
            assert!(!gate.get::<bool, _>("rolcreaterole"));
            assert!(
                gate.get::<bool, _>("app_exists"),
                "isolated fixture must pre-create erpx_probe_app"
            );
            assert!(
                gate.get::<bool, _>("app_member"),
                "erpx_probe_migration must be a member of erpx_probe_app"
            );
            assert!(
                !gate.get::<bool, _>("app_canlogin"),
                "erpx_probe_app must be NOLOGIN"
            );
            assert!(
                gate.get::<bool, _>("jobs_exists"),
                "isolated fixture must pre-create erpx_probe_jobs"
            );
            assert!(
                !gate.get::<bool, _>("jobs_canlogin"),
                "erpx_probe_jobs must be NOLOGIN"
            );
            let app_role = "erpx_probe_app".to_owned();
            ws_seed_principals(&pool).await;
            ws_bootstrap_menu(&pool).await;
            let doc1 = ws_document(1, "Shift workspace", "ext/shift-record", false, "published");
            let doc2 = ws_document(2, "Shift boards", "ext/shift-record", false, "published");
            ws_insert(&pool, ws_record(doc1.clone())).await.unwrap();
            ws_insert(&pool, ws_record(doc2.clone())).await.unwrap();
            ws_publish_doc(&pool, &doc1, &doc1, 0, "approver-1", 1_700_000_100).await;
            let assessment = ws_assessment(&pool, &doc1, &doc2).await;
            let menu_hash = assessment.menu_hash.clone();
            let decision = assessment.decide(
                MenuHumanDecision::PublishApproved,
                Some("approver-1".to_owned()),
            );
            let request = ws_request(COMPANY, 2, 1, decision, "approver-1", 1_700_000_200);
            let mut tx = ws_app_tx(&pool, &app_role).await;
            let applied = {
                let mut ports = PgWorkspaceRevision::new(&mut *tx);
                ports.publish(&request).await.unwrap()
            };
            tx.commit().await.unwrap();
            assert_eq!(applied.assessment.candidate_version, 2);
            let pointer = ws_active(&pool).await.unwrap().unwrap();
            assert_eq!(pointer.version, 2);
            assert_eq!(pointer.pointer_version, 2);
            let mut tx = ws_app_tx(&pool, &app_role).await;
            let direct_insert = sqlx::query(
                "INSERT INTO public.workspace_document_activation_grants(grant_id,company_id,workspace_id,menu_id,candidate_version,candidate_hash,baseline_version,baseline_hash,menu_hash,actor_id,expected_pointer_version,granted_at,expires_at) VALUES ('app-role-direct-insert',$1,$2,$3,2,$4,1,$5,$6,'approver-1',2,1700000500,1700000800)",
            )
            .bind(COMPANY)
            .bind(WS)
            .bind(MENU)
            .bind(doc2.content_hash())
            .bind(doc1.content_hash())
            .bind(&menu_hash)
            .execute(&mut *tx)
            .await
            .unwrap_err();
            assert_eq!(
                ws_db_code(&direct_insert).as_deref(),
                Some("42501"),
                "{direct_insert}"
            );
            tx.rollback().await.unwrap();
            let mut tx = ws_app_tx(&pool, &app_role).await;
            let direct_update = sqlx::query(
                "UPDATE public.workspace_document_activation_grants SET actor_id='editor-1' WHERE company_id=$1 AND workspace_id=$2 AND consumed_at IS NOT NULL",
            )
            .bind(COMPANY)
            .bind(WS)
            .execute(&mut *tx)
            .await
            .unwrap_err();
            assert_eq!(
                ws_db_code(&direct_update).as_deref(),
                Some("42501"),
                "{direct_update}"
            );
            tx.rollback().await.unwrap();
            let mut tx = ws_app_tx(&pool, &app_role).await;
            let direct_delete = sqlx::query(
                "DELETE FROM public.workspace_document_activation_grants WHERE company_id=$1 AND workspace_id=$2",
            )
            .bind(COMPANY)
            .bind(WS)
            .execute(&mut *tx)
            .await
            .unwrap_err();
            assert_eq!(
                ws_db_code(&direct_delete).as_deref(),
                Some("42501"),
                "{direct_delete}"
            );
            tx.rollback().await.unwrap();
            let mut tx = ws_app_tx(&pool, &app_role).await;
            let forged = sqlx::query_scalar::<_, String>(
                "SELECT public.workspace_document_create_activation_grant('app-role-forged',$1,$2,$3,2,$4,2,$5,$6,'editor-1',2,1700000500,1700000800,false,'{}'::text[])",
            )
            .bind(COMPANY)
            .bind(WS)
            .bind(MENU)
            .bind(doc2.content_hash())
            .bind(doc2.content_hash())
            .bind(&menu_hash)
            .fetch_one(&mut *tx)
            .await
            .unwrap_err();
            assert_eq!(ws_db_code(&forged).as_deref(), Some("23514"), "{forged}");
            assert!(
                ws_db_message(&forged)
                    .is_some_and(|message| message.contains("WORKSPACE_DOCUMENT_GRANT_SAME_ACTOR")),
                "{forged}"
            );
            tx.rollback().await.unwrap();
            let pointer = ws_active(&pool).await.unwrap().unwrap();
            assert_eq!(pointer.version, 2);
            assert_eq!(pointer.pointer_version, 2);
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

#[test]
fn initial_and_routed_diff_publication_reject_unrouted_and_self_approval() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;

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
            assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
            assert_eq!(
                gate.reason,
                MenuPublishGateReason::ApprovalRouteNotSatisfied
            );
            assert!(reread_published(&pool).await.is_none());
            assert!(reread_pending(&pool).await.is_none());
            assert_eq!(assessment_count(&pool, MENU).await, 1);

            let gate = bootstrap(
                &pool,
                routed_input(
                    draft("Shift record", 1, false),
                    MenuHumanDecision::PublishApproved,
                    Some("editor-1".to_owned()),
                    true,
                    0,
                    &[],
                    true,
                    Some("author-1"),
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
            assert_eq!(gate.reason, MenuPublishGateReason::SelfApprovalDenied);
            assert!(reread_published(&pool).await.is_none());
            assert!(reread_pending(&pool).await.is_none());
            assert_eq!(assessment_count(&pool, MENU).await, 2);

            let gate = bootstrap(
                &pool,
                routed_input(
                    draft("Shift record", 1, false),
                    MenuHumanDecision::SentForReview,
                    Some("author-1".to_owned()),
                    true,
                    0,
                    &[],
                    false,
                    None,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
            assert_eq!(gate.decision, MenuHumanDecision::SentForReview);
            assert_eq!(gate.actor_id.as_deref(), Some("author-1"));
            assert!(reread_published(&pool).await.is_none());
            let (pending, record) = reread_pending(&pool).await.unwrap();
            assert_eq!(pending.version, 1);
            assert_eq!(pending.title, "Shift record");
            assert_eq!(record.decision, MenuHumanDecision::SentForReview);
            assert_eq!(record.actor_id.as_deref(), Some("author-1"));
            assert_eq!(assessment_count(&pool, MENU).await, 3);

            let gate = bootstrap(
                &pool,
                routed_input(
                    draft("Shift record", 1, false),
                    MenuHumanDecision::PublishApproved,
                    Some("author-1".to_owned()),
                    true,
                    0,
                    &[],
                    true,
                    Some("editor-1"),
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
            assert_eq!(gate.reason, MenuPublishGateReason::SelfApprovalDenied);
            assert_eq!(gate.actor_id.as_deref(), Some("author-1"));
            assert!(reread_published(&pool).await.is_none());
            let (pending, record) = reread_pending(&pool).await.unwrap();
            assert_eq!(pending.title, "Shift record");
            assert_eq!(record.decision, MenuHumanDecision::SentForReview);
            assert_eq!(record.actor_id.as_deref(), Some("author-1"));
            assert_eq!(assessment_count(&pool, MENU).await, 4);

            let gate = bootstrap(
                &pool,
                routed_input(
                    draft("Shift notes", 1, false),
                    MenuHumanDecision::PublishApproved,
                    Some("editor-1".to_owned()),
                    true,
                    0,
                    &[],
                    true,
                    None,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
            assert_eq!(gate.reason, MenuPublishGateReason::SelfApprovalDenied);
            assert!(reread_published(&pool).await.is_none());
            let (pending, record) = reread_pending(&pool).await.unwrap();
            assert_eq!(pending.title, "Shift record");
            assert_eq!(record.decision, MenuHumanDecision::SentForReview);
            assert_eq!(record.actor_id.as_deref(), Some("author-1"));
            assert_eq!(assessment_count(&pool, MENU).await, 5);

            let gate = bootstrap(
                &pool,
                routed_input(
                    draft("Shift record", 1, false),
                    MenuHumanDecision::PublishApproved,
                    Some("editor-1".to_owned()),
                    true,
                    0,
                    &[],
                    true,
                    None,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
            assert_eq!(gate.reason, MenuPublishGateReason::ApprovedToPublish);
            assert_eq!(gate.actor_id.as_deref(), Some("editor-1"));
            assert_eq!(reread_published(&pool).await.unwrap().version, 1);
            assert!(reread_pending(&pool).await.is_none());
            assert_eq!(assessment_count(&pool, MENU).await, 6);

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
            assert_eq!(reread_published(&pool).await.unwrap().version, 2);
            assert_eq!(assessment_count(&pool, MENU).await, 7);

            let required_change = json!({
                "id": MENU,
                "companyId": COMPANY,
                "title": "Shift notes",
                "version": 3,
                "state": "draft",
                "storage": {"collection": "ext_shift_records"},
                "fields": [{
                    "name": "note", "label": "Note", "kind": "text", "required": false,
                    "extensionField": "shift.note"
                }]
            });

            let gate = publish(
                &pool,
                input(
                    required_change.clone(),
                    MenuHumanDecision::PublishApproved,
                    Some("editor-1".to_owned()),
                    true,
                    2,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
            assert_eq!(
                gate.reason,
                MenuPublishGateReason::ApprovalRouteNotSatisfied
            );
            assert_eq!(reread_published(&pool).await.unwrap().version, 2);
            assert!(reread_pending(&pool).await.is_none());
            assert_eq!(assessment_count(&pool, MENU).await, 8);

            let gate = publish(
                &pool,
                routed_input(
                    required_change.clone(),
                    MenuHumanDecision::Pending,
                    Some("author-1".to_owned()),
                    true,
                    2,
                    &[],
                    false,
                    None,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
            assert_eq!(gate.reason, MenuPublishGateReason::UnknownImpact);
            assert_eq!(gate.decision, MenuHumanDecision::Pending);
            assert_eq!(gate.actor_id.as_deref(), Some("author-1"));
            assert_eq!(reread_published(&pool).await.unwrap().version, 2);
            let (pending, record) = reread_pending(&pool).await.unwrap();
            assert_eq!(pending.version, 3);
            assert_eq!(record.decision, MenuHumanDecision::Pending);
            assert_eq!(record.actor_id.as_deref(), Some("author-1"));
            assert_eq!(assessment_count(&pool, MENU).await, 9);

            let mut self_context = routed_context(true, &[], true, None);
            self_context.actor_id = Some("author-1".to_owned());
            let gate = publish_via_http(
                &pool,
                self_context,
                http_input(
                    required_change.clone(),
                    MenuHumanDecision::PublishApproved,
                    2,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
            assert_eq!(gate.reason, MenuPublishGateReason::SelfApprovalDenied);
            assert_eq!(gate.actor_id.as_deref(), Some("author-1"));
            assert_eq!(reread_published(&pool).await.unwrap().version, 2);
            let (pending, record) = reread_pending(&pool).await.unwrap();
            assert_eq!(pending.version, 3);
            assert_eq!(record.decision, MenuHumanDecision::Pending);
            assert_eq!(record.actor_id.as_deref(), Some("author-1"));
            assert_eq!(assessment_count(&pool, MENU).await, 10);

            let approver_context = routed_context(true, &[], true, None);
            let error = publish_via_http(
                &pool,
                approver_context.clone(),
                http_input(
                    draft("Shift notes revised", 3, false),
                    MenuHumanDecision::PublishApproved,
                    2,
                ),
            )
            .await
            .unwrap_err();
            assert_eq!(
                record_code(&error),
                "MENU_PUBLISH_STORED_DRAFT_MISMATCH"
            );
            assert_eq!(reread_published(&pool).await.unwrap().version, 2);
            let (pending, record) = reread_pending(&pool).await.unwrap();
            assert_eq!(pending.version, 3);
            assert_eq!(record.decision, MenuHumanDecision::Pending);
            assert_eq!(record.actor_id.as_deref(), Some("author-1"));
            assert_eq!(assessment_count(&pool, MENU).await, 10);

            let gate = publish_via_http(
                &pool,
                approver_context,
                http_input(required_change, MenuHumanDecision::PublishApproved, 2),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
            assert_eq!(gate.reason, MenuPublishGateReason::ApprovedToPublish);
            assert_eq!(gate.actor_id.as_deref(), Some("editor-1"));
            assert_eq!(reread_published(&pool).await.unwrap().version, 3);
            assert!(reread_pending(&pool).await.is_none());
            assert_eq!(assessment_count(&pool, MENU).await, 11);
        })
    });
}

async fn submit_record(
    pool: &DatabasePool,
    value: MenuSubmissionInput,
    actor_id: &str,
) -> Result<ValidatedMenuSubmission, SupplementaryMenuError> {
    let actor_id = actor_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<ValidatedMenuSubmission, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let value = value.clone();
                let actor_id = actor_id.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    submit_menu_submission(
                        &mut ports,
                        &value,
                        &actor_id,
                        None,
                        None,
                        "record-level-001",
                    )
                    .await
                })
            },
        )
        .await
}

async fn edit_record(
    pool: &DatabasePool,
    value: MenuSubmissionEditInput,
    actor_id: &str,
) -> Result<ValidatedMenuSubmission, SupplementaryMenuError> {
    let actor_id = actor_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<ValidatedMenuSubmission, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let value = value.clone();
                let actor_id = actor_id.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    edit_menu_submission(&mut ports, &value, &actor_id).await
                })
            },
        )
        .await
}

async fn update_record_direct(
    pool: &DatabasePool,
    record: MenuSubmissionEditRecord,
) -> Result<(), SupplementaryMenuError> {
    PgUnitOfWork::new(pool.clone())
        .run::<(), BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let record = record.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    ports.update_submission(&record).await
                })
            },
        )
        .await
}

async fn stored_records(pool: &DatabasePool, company_id: &str) -> Vec<StoredMenuSubmission> {
    let company_id = company_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<StoredMenuSubmission>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let company_id = company_id.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    ports.stored_submissions(MENU, &company_id, 1, 100).await
                })
            },
        )
        .await
        .unwrap()
}

async fn published_for(pool: &DatabasePool, company_id: &str) -> Option<MenuDefinition> {
    let company_id = company_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<Option<MenuDefinition>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let company_id = company_id.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(connection);
                    ports.published(MENU, &company_id).await
                })
            },
        )
        .await
        .unwrap()
}

fn record_code(error: &SupplementaryMenuError) -> String {
    match error {
        PgTransactionError::Business(error) => error.code.to_owned(),
        PgTransactionError::Persistence(_) => panic!("unexpected persistence failure"),
    }
}

fn edit_input(
    submission_id: i64,
    company_id: &str,
    approved_extension_fields: BTreeSet<String>,
    authorized_fields: &[&str],
    submission: Value,
) -> MenuSubmissionEditInput {
    MenuSubmissionEditInput {
        submission_id,
        menu_id: MENU.to_owned(),
        company_id: company_id.to_owned(),
        expected_version: 1,
        approved_extension_fields,
        actor_roles: BTreeSet::new(),
        authorized_fields: authorized_fields
            .iter()
            .map(|field| field.to_string())
            .collect(),
        money_write: false,
        submission,
        write_all_records: true,
        branch_id: None,
        department_id: None,
    }
}

#[test]
fn record_denial_after_org_switch_and_field_revocation_preserves_row() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            ws_bootstrap_menu(&pool).await;

            let submitted = submit_record(
                &pool,
                MenuSubmissionInput {
                    menu_id: MENU.to_owned(),
                    company_id: COMPANY.to_owned(),
                    expected_version: 1,
                    approved_extension_fields: approved_fields(),
                    actor_roles: BTreeSet::new(),
                    authorized_fields: ["note".to_owned()].into_iter().collect(),
                    money_write: false,
                    submission: json!({"note": "Morning shift"}),
                },
                "editor-1",
            )
            .await
            .unwrap();
            assert_eq!(
                submitted.values.get("note"),
                Some(&MenuSubmissionValue::Text("Morning shift".to_owned()))
            );
            let rows = stored_records(&pool, COMPANY).await;
            assert_eq!(rows.len(), 1);
            let submission_id = rows[0].id;
            assert!(submission_id >= 1);
            assert_eq!(
                rows[0].values.get("note"),
                Some(&json!("Morning shift"))
            );

            let error = edit_record(
                &pool,
                edit_input(
                    submission_id,
                    "other-company",
                    approved_fields(),
                    &["note"],
                    json!({"note": "Foreign shift"}),
                ),
                "editor-1",
            )
            .await
            .unwrap_err();
            assert_eq!(record_code(&error), "MENU_SUBMISSION_NOT_FOUND");
            let rows = stored_records(&pool, COMPANY).await;
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].id, submission_id);
            assert_eq!(
                rows[0].values.get("note"),
                Some(&json!("Morning shift"))
            );
            assert!(stored_records(&pool, "other-company").await.is_empty());

            let mut revoked = approved_fields();
            revoked.remove("shift.note");
            let error = edit_record(
                &pool,
                edit_input(
                    submission_id,
                    COMPANY,
                    revoked,
                    &["note"],
                    json!({"note": "Revoked shift"}),
                ),
                "editor-1",
            )
            .await
            .unwrap_err();
            assert_eq!(record_code(&error), "MENU_DEFINITION_UNAPPROVED_FIELD");
            let rows = stored_records(&pool, COMPANY).await;
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].id, submission_id);
            assert_eq!(
                rows[0].values.get("note"),
                Some(&json!("Morning shift"))
            );

            let error = edit_record(
                &pool,
                edit_input(
                    submission_id,
                    COMPANY,
                    approved_fields(),
                    &[],
                    json!({"note": "Revoked shift"}),
                ),
                "editor-1",
            )
            .await
            .unwrap_err();
            assert_eq!(record_code(&error), "MENU_SUBMISSION_FIELD_NOT_PERMITTED");
            let rows = stored_records(&pool, COMPANY).await;
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].id, submission_id);
            assert_eq!(
                rows[0].values.get("note"),
                Some(&json!("Morning shift"))
            );

            let foreign = MenuSubmissionEditRecord {
                submission: ValidatedMenuSubmission {
                    menu_id: MENU.to_owned(),
                    company_id: "other-company".to_owned(),
                    version: 1,
                    collection: "ext_shift_records".to_owned(),
                    values: BTreeMap::from([(
                        "note".to_owned(),
                        MenuSubmissionValue::Text("Foreign shift".to_owned()),
                    )]),
                    extension_values: BTreeMap::from([(
                        "shift.note".to_owned(),
                        MenuSubmissionValue::Text("Foreign shift".to_owned()),
                    )]),
                },
                submission_id,
                editor_id: "editor-1".to_owned(),
                write_all_records: true,
                branch_id: None,
                department_id: None,
            };
            let error = update_record_direct(&pool, foreign).await.unwrap_err();
            assert_eq!(record_code(&error), "MENU_SUBMISSION_NOT_FOUND");
            let rows = stored_records(&pool, COMPANY).await;
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].id, submission_id);
            assert_eq!(
                rows[0].values.get("note"),
                Some(&json!("Morning shift"))
            );
            assert!(published_for(&pool, "other-company").await.is_none());
            assert_eq!(published_for(&pool, COMPANY).await.unwrap().version, 1);

            let edited = edit_record(
                &pool,
                edit_input(
                    submission_id,
                    COMPANY,
                    approved_fields(),
                    &["note"],
                    json!({"note": "Evening shift"}),
                ),
                "editor-1",
            )
            .await
            .unwrap();
            assert_eq!(
                edited.values.get("note"),
                Some(&MenuSubmissionValue::Text("Evening shift".to_owned()))
            );
            let rows = stored_records(&pool, COMPANY).await;
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].id, submission_id);
            assert_eq!(rows[0].values.get("note"), Some(&json!("Evening shift")));
        })
    });
}

#[test]
fn workspace_collection_preserved_json_survives_edit_and_guard_rejects_mutation() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            ws_bootstrap_menu(&pool).await;

            let submitted = submit_record(
                &pool,
                MenuSubmissionInput {
                    menu_id: MENU.to_owned(),
                    company_id: COMPANY.to_owned(),
                    expected_version: 1,
                    approved_extension_fields: approved_fields(),
                    actor_roles: BTreeSet::new(),
                    authorized_fields: ["note".to_owned()].into_iter().collect(),
                    money_write: false,
                    submission: json!({"note": "Morning shift"}),
                },
                "editor-1",
            )
            .await
            .unwrap();
            assert_eq!(
                submitted.values.get("note"),
                Some(&MenuSubmissionValue::Text("Morning shift".to_owned()))
            );
            let rows = stored_records(&pool, COMPANY).await;
            assert_eq!(rows.len(), 1);
            let submission_id = rows[0].id;

            sqlx::query(
                "UPDATE public.erpx_menu_form_submissions \
                 SET preserved_json='{\"legacy_note\":\"keep-me\",\"legacy_source\":\"migration\"}'::jsonb \
                 WHERE company_id=$1 AND menu_id=$2 AND id=$3",
            )
            .bind(COMPANY)
            .bind(MENU)
            .bind(submission_id)
            .execute(pool.raw())
            .await
            .unwrap();
            let row_sql = "SELECT menu_version,preserved_json,values_json,actor_id,idempotency_key \
                           FROM public.erpx_menu_form_submissions \
                           WHERE company_id=$1 AND menu_id=$2 AND id=$3";
            let row = sqlx::query(row_sql)
                .bind(COMPANY)
                .bind(MENU)
                .bind(submission_id)
                .fetch_one(pool.raw())
                .await
                .unwrap();
            assert_eq!(
                row.get::<Value, _>("preserved_json"),
                json!({"legacy_note": "keep-me", "legacy_source": "migration"})
            );
            assert_eq!(row.get::<String, _>("actor_id"), "editor-1");
            assert_eq!(row.get::<String, _>("idempotency_key"), "record-level-001");

            let edited = edit_record(
                &pool,
                edit_input(
                    submission_id,
                    COMPANY,
                    approved_fields(),
                    &["note"],
                    json!({"note": "Evening shift"}),
                ),
                "editor-1",
            )
            .await
            .unwrap();
            assert_eq!(edited.values.len(), 1);
            assert_eq!(
                edited.values.get("note"),
                Some(&MenuSubmissionValue::Text("Evening shift".to_owned()))
            );
            assert_eq!(
                edited.extension_values.get("shift.note"),
                Some(&MenuSubmissionValue::Text("Evening shift".to_owned()))
            );
            let exposed = format!("{edited:?}");
            assert!(
                !exposed.contains("keep-me")
                    && !exposed.contains("legacy_note")
                    && !exposed.contains("legacy_source"),
                "{exposed}"
            );
            let rows = stored_records(&pool, COMPANY).await;
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].values.len(), 1);
            assert_eq!(rows[0].values.get("note"), Some(&json!("Evening shift")));
            let exposed = format!("{:?}", rows[0]);
            assert!(
                !exposed.contains("keep-me")
                    && !exposed.contains("legacy_note")
                    && !exposed.contains("legacy_source"),
                "{exposed}"
            );

            let row = sqlx::query(row_sql)
                .bind(COMPANY)
                .bind(MENU)
                .bind(submission_id)
                .fetch_one(pool.raw())
                .await
                .unwrap();
            assert_eq!(
                row.get::<Value, _>("preserved_json"),
                json!({"legacy_note": "keep-me", "legacy_source": "migration"})
            );
            assert_eq!(
                row.get::<Value, _>("values_json"),
                json!({"note": "Evening shift"})
            );

            for statement in [
                "UPDATE public.erpx_menu_form_submissions SET actor_id='other-actor' WHERE id=$1",
                "UPDATE public.erpx_menu_form_submissions SET idempotency_key='other-key' WHERE id=$1",
                "UPDATE public.erpx_menu_form_submissions SET branch_id='branch-1' WHERE id=$1",
                "UPDATE public.erpx_menu_form_submissions SET department_id='dept-1' WHERE id=$1",
                "UPDATE public.erpx_menu_form_submissions SET collection='other_collection' WHERE id=$1",
                "UPDATE public.erpx_menu_form_submissions SET created_at=created_at+1 WHERE id=$1",
                "UPDATE public.erpx_menu_form_submissions SET preserved_json='{\"note\":\"overlap\"}'::jsonb WHERE id=$1",
                "UPDATE public.erpx_menu_form_submissions SET values_json='{\"note\":\"x\",\"legacy_note\":\"y\"}'::jsonb WHERE id=$1",
                "UPDATE public.erpx_menu_form_submissions SET preserved_json='{\"legacy_note\":null}'::jsonb WHERE id=$1",
            ] {
                let error = sqlx::query(statement)
                    .bind(submission_id)
                    .execute(pool.raw())
                    .await
                    .unwrap_err();
                assert_eq!(
                    ws_db_code(&error).as_deref(),
                    Some("23514"),
                    "{statement}: {error}"
                );
            }

            for statement in [
                "INSERT INTO public.erpx_menu_form_submissions(company_id,menu_id,menu_version,idempotency_key,actor_id,collection,values_json,extension_values_json,preserved_json,created_at) \
                 VALUES('company','menu-shift-record',1,'wc-preserved-overlap','editor-1','ext_shift_records',\
                 '{\"note\":\"Insert\"}'::jsonb,'{\"shift.note\":\"Insert\"}'::jsonb,'{\"note\":\"overlap\"}'::jsonb,1700000000)",
                "INSERT INTO public.erpx_menu_form_submissions(company_id,menu_id,menu_version,idempotency_key,actor_id,collection,values_json,extension_values_json,preserved_json,created_at) \
                 VALUES('company','menu-shift-record',1,'wc-preserved-null','editor-1','ext_shift_records',\
                 '{\"note\":\"Insert\"}'::jsonb,'{\"shift.note\":\"Insert\"}'::jsonb,'{\"legacy_extra\":null}'::jsonb,1700000000)",
            ] {
                let error = sqlx::query(statement)
                    .execute(pool.raw())
                    .await
                    .unwrap_err();
                assert_eq!(
                    ws_db_code(&error).as_deref(),
                    Some("23514"),
                    "{statement}: {error}"
                );
            }

            for statement in [
                "UPDATE public.erpx_menu_form_submissions SET menu_version=999 WHERE id=$1",
                "UPDATE public.erpx_menu_form_submissions SET menu_version=0 WHERE id=$1",
            ] {
                let error = sqlx::query(statement)
                    .bind(submission_id)
                    .execute(pool.raw())
                    .await
                    .unwrap_err();
                assert_eq!(
                    ws_db_code(&error).as_deref(),
                    Some("23514"),
                    "{statement}: {error}"
                );
            }

            for key in ["id", "company_id", "menu_id", "collection", "version"] {
                let preserved = format!("{{\"{key}\":\"poison\"}}");
                let error = sqlx::query(
                    "UPDATE public.erpx_menu_form_submissions SET preserved_json=$2::jsonb WHERE id=$1",
                )
                .bind(submission_id)
                .bind(preserved)
                .execute(pool.raw())
                .await
                .unwrap_err();
                assert_eq!(
                    ws_db_code(&error).as_deref(),
                    Some("23514"),
                    "{key}: {error}"
                );
            }

            for key in ["Legacy-Note", "9lives", "", "legacy note"] {
                let preserved = format!("{{\"{key}\":\"poison\"}}");
                let error = sqlx::query(
                    "UPDATE public.erpx_menu_form_submissions SET preserved_json=$2::jsonb WHERE id=$1",
                )
                .bind(submission_id)
                .bind(preserved)
                .execute(pool.raw())
                .await
                .unwrap_err();
                assert_eq!(
                    ws_db_code(&error).as_deref(),
                    Some("23514"),
                    "{key}: {error}"
                );
            }

            let mut oversized = String::from("{");
            for index in 0..=100 {
                if index > 0 {
                    oversized.push(',');
                }
                oversized.push_str(&format!("\"legacy_{index:03}\":\"v{index}\""));
            }
            oversized.push('}');
            let error = sqlx::query(
                "UPDATE public.erpx_menu_form_submissions SET preserved_json=$2::jsonb WHERE id=$1",
            )
            .bind(submission_id)
            .bind(&oversized)
            .execute(pool.raw())
            .await
            .unwrap_err();
            assert_eq!(ws_db_code(&error).as_deref(), Some("23514"), "{error}");

            let error = sqlx::query(
                "INSERT INTO public.erpx_menu_form_submissions(company_id,menu_id,menu_version,idempotency_key,actor_id,collection,values_json,extension_values_json,preserved_json,created_at) \
                 VALUES('company','menu-shift-record',1,'wc-preserved-oversized','editor-1','ext_shift_records',\
                 '{\"note\":\"Insert\"}'::jsonb,'{\"shift.note\":\"Insert\"}'::jsonb,$1::jsonb,1700000000)",
            )
            .bind(&oversized)
            .execute(pool.raw())
            .await
            .unwrap_err();
            assert_eq!(ws_db_code(&error).as_deref(), Some("23514"), "{error}");

            for statement in [
                "INSERT INTO public.erpx_menu_form_submissions(company_id,menu_id,menu_version,idempotency_key,actor_id,collection,values_json,extension_values_json,preserved_json,created_at) \
                 VALUES('company','menu-shift-record',1,'wc-preserved-reserved','editor-1','ext_shift_records',\
                 '{\"note\":\"Insert\"}'::jsonb,'{\"shift.note\":\"Insert\"}'::jsonb,'{\"version\":9}'::jsonb,1700000000)",
                "INSERT INTO public.erpx_menu_form_submissions(company_id,menu_id,menu_version,idempotency_key,actor_id,collection,values_json,extension_values_json,preserved_json,created_at) \
                 VALUES('company','menu-shift-record',1,'wc-preserved-bad-identifier','editor-1','ext_shift_records',\
                 '{\"note\":\"Insert\"}'::jsonb,'{\"shift.note\":\"Insert\"}'::jsonb,'{\"Legacy-Note\":\"x\"}'::jsonb,1700000000)",
            ] {
                let error = sqlx::query(statement)
                    .execute(pool.raw())
                    .await
                    .unwrap_err();
                assert_eq!(
                    ws_db_code(&error).as_deref(),
                    Some("23514"),
                    "{statement}: {error}"
                );
            }

            let mut boundary = String::from("{");
            for index in 0..100 {
                if index > 0 {
                    boundary.push(',');
                }
                boundary.push_str(&format!("\"legacy_{index:03}\":\"v{index}\""));
            }
            boundary.push('}');
            sqlx::query(
                "UPDATE public.erpx_menu_form_submissions SET preserved_json=$2::jsonb WHERE id=$1",
            )
            .bind(submission_id)
            .bind(&boundary)
            .execute(pool.raw())
            .await
            .unwrap();
            let row = sqlx::query(
                "SELECT preserved_json FROM public.erpx_menu_form_submissions WHERE id=$1",
            )
            .bind(submission_id)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(
                row.get::<Value, _>("preserved_json")
                    .as_object()
                    .map(|object| object.len()),
                Some(100)
            );
            sqlx::query(
                "UPDATE public.erpx_menu_form_submissions \
                 SET preserved_json='{\"legacy_note\":\"keep-me\",\"legacy_source\":\"migration\"}'::jsonb \
                 WHERE id=$1",
            )
            .bind(submission_id)
            .execute(pool.raw())
            .await
            .unwrap();

            let delete = sqlx::query(
                "DELETE FROM public.erpx_menu_form_submissions \
                 WHERE company_id=$1 AND menu_id=$2 AND id=$3",
            )
            .bind(COMPANY)
            .bind(MENU)
            .bind(submission_id)
            .execute(pool.raw())
            .await
            .unwrap_err();
            assert_eq!(ws_db_code(&delete).as_deref(), Some("23514"), "{delete}");

            let count = sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM public.erpx_menu_form_submissions \
                 WHERE company_id=$1 AND menu_id=$2",
            )
            .bind(COMPANY)
            .bind(MENU)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(count, 1);
            let row = sqlx::query(row_sql)
                .bind(COMPANY)
                .bind(MENU)
                .bind(submission_id)
                .fetch_one(pool.raw())
                .await
                .unwrap();
            assert_eq!(
                row.get::<Value, _>("preserved_json"),
                json!({"legacy_note": "keep-me", "legacy_source": "migration"})
            );
            assert_eq!(
                row.get::<Value, _>("values_json"),
                json!({"note": "Evening shift"})
            );
            assert_eq!(row.get::<String, _>("actor_id"), "editor-1");
            assert_eq!(row.get::<String, _>("idempotency_key"), "record-level-001");
            assert_eq!(row.get::<i64, _>("menu_version"), 1);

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
            assert_eq!(gate.assessment.published_version, 1);
            assert_eq!(gate.assessment.draft_version, 2);
            assert_eq!(published_for(&pool, COMPANY).await.unwrap().version, 2);
            assert!(stored_records(&pool, COMPANY).await.is_empty());
            let row = sqlx::query(row_sql)
                .bind(COMPANY)
                .bind(MENU)
                .bind(submission_id)
                .fetch_one(pool.raw())
                .await
                .unwrap();
            assert_eq!(row.get::<i64, _>("menu_version"), 2);
            assert_eq!(
                row.get::<Value, _>("preserved_json"),
                json!({"legacy_note": "keep-me", "legacy_source": "migration"})
            );
            assert_eq!(
                row.get::<Value, _>("values_json"),
                json!({"note": "Evening shift"})
            );
            assert_eq!(row.get::<String, _>("actor_id"), "editor-1");
            assert_eq!(row.get::<String, _>("idempotency_key"), "record-level-001");

            let downgrade = sqlx::query(
                "UPDATE public.erpx_menu_form_submissions SET menu_version=1 WHERE id=$1",
            )
            .bind(submission_id)
            .execute(pool.raw())
            .await
            .unwrap_err();
            assert_eq!(
                ws_db_code(&downgrade).as_deref(),
                Some("23514"),
                "{downgrade}"
            );
        })
    });
}

#[test]
fn version_only_bump_without_pending_rejected_owner_migration_commits_both_rows() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            ws_bootstrap_menu(&pool).await;

            let submitted = submit_record(
                &pool,
                MenuSubmissionInput {
                    menu_id: MENU.to_owned(),
                    company_id: COMPANY.to_owned(),
                    expected_version: 1,
                    approved_extension_fields: approved_fields(),
                    actor_roles: BTreeSet::new(),
                    authorized_fields: ["note".to_owned()].into_iter().collect(),
                    money_write: false,
                    submission: json!({"note": "Morning shift"}),
                },
                "editor-1",
            )
            .await
            .unwrap();
            assert_eq!(
                submitted.values.get("note"),
                Some(&MenuSubmissionValue::Text("Morning shift".to_owned()))
            );
            let submission_id = stored_records(&pool, COMPANY).await[0].id;
            let second_id = sqlx::query_scalar::<_, i64>(
                "INSERT INTO public.erpx_menu_form_submissions(company_id,menu_id,menu_version,idempotency_key,actor_id,collection,values_json,extension_values_json,preserved_json,created_at) \
                 VALUES('company','menu-shift-record',1,'wc-second-record-001','editor-1','ext_shift_records',\
                 '{\"note\":\"Second shift\"}'::jsonb,'{\"shift.note\":\"Second shift\"}'::jsonb,'{}'::jsonb,1700000000) RETURNING id",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            let row_sql = "SELECT menu_version,values_json,actor_id,idempotency_key \
                           FROM public.erpx_menu_form_submissions \
                           WHERE company_id=$1 AND menu_id=$2 AND id=$3";
            let published_version = published_for(&pool, COMPANY).await.unwrap().version;
            assert_eq!(published_version, 1);
            assert!(reread_pending(&pool).await.is_none());
            let row = sqlx::query(row_sql)
                .bind(COMPANY)
                .bind(MENU)
                .bind(submission_id)
                .fetch_one(pool.raw())
                .await
                .unwrap();
            assert_eq!(row.get::<i64, _>("menu_version"), published_version);

            let error = sqlx::query(
                "UPDATE public.erpx_menu_form_submissions SET menu_version=$2 WHERE id=$1",
            )
            .bind(submission_id)
            .bind(published_version + 1)
            .execute(pool.raw())
            .await
            .unwrap_err();
            assert_eq!(ws_db_code(&error).as_deref(), Some("23514"), "{error}");
            let row = sqlx::query(row_sql)
                .bind(COMPANY)
                .bind(MENU)
                .bind(submission_id)
                .fetch_one(pool.raw())
                .await
                .unwrap();
            assert_eq!(row.get::<i64, _>("menu_version"), published_version);
            assert_eq!(
                row.get::<Value, _>("values_json"),
                json!({"note": "Morning shift"})
            );
            assert_eq!(row.get::<String, _>("actor_id"), "editor-1");
            assert_eq!(row.get::<String, _>("idempotency_key"), "record-level-001");
            assert_eq!(
                published_for(&pool, COMPANY).await.unwrap().version,
                published_version
            );
            assert!(reread_pending(&pool).await.is_none());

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
            assert_eq!(gate.assessment.published_version, 1);
            assert_eq!(gate.assessment.draft_version, 2);
            assert_eq!(published_for(&pool, COMPANY).await.unwrap().version, 2);
            assert!(reread_pending(&pool).await.is_none());
            for (id, note) in [(submission_id, "Morning shift"), (second_id, "Second shift")] {
                let row = sqlx::query(row_sql)
                    .bind(COMPANY)
                    .bind(MENU)
                    .bind(id)
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
                assert_eq!(row.get::<i64, _>("menu_version"), 2);
                assert_eq!(row.get::<Value, _>("values_json"), json!({"note": note}));
            }
        })
    });
}

#[test]
fn narrowed_menu_rollback_denial_leaves_published_pointer_unchanged() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;

            let gate = bootstrap(
                &pool,
                routed_input(
                    draft("Shift record", 1, false),
                    MenuHumanDecision::SentForReview,
                    Some("author-1".to_owned()),
                    true,
                    0,
                    &[],
                    false,
                    None,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
            let gate = bootstrap(
                &pool,
                routed_input(
                    draft("Shift record", 1, false),
                    MenuHumanDecision::PublishApproved,
                    Some("editor-1".to_owned()),
                    true,
                    0,
                    &[],
                    true,
                    None,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);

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

            let before = reread_published(&pool).await.unwrap();
            assert_eq!(before.version, 2);
            assert_eq!(before.title, "Shift notes");
            assert!(before.fields[0].audience.is_empty());
            let pointer_sql = "SELECT version,definition_json,created_at,updated_at \
                               FROM public.supplementary_menu_published \
                               WHERE company_id=$1 AND menu_id=$2";
            let before_row = sqlx::query(pointer_sql)
                .bind(COMPANY)
                .bind(MENU)
                .fetch_one(pool.raw())
                .await
                .unwrap();
            let before_pointer = (
                before_row.get::<i64, _>("version"),
                before_row.get::<Value, _>("definition_json"),
                before_row.get::<i64, _>("created_at"),
                before_row.get::<i64, _>("updated_at"),
            );
            let before_count = assessment_count(&pool, MENU).await;

            let narrowed_rollback = json!({
                "id": MENU,
                "companyId": COMPANY,
                "title": "Shift record",
                "version": 1,
                "state": "draft",
                "storage": {"collection": "ext_shift_records"},
                "fields": [{
                    "name": "note", "label": "Note", "kind": "text", "required": true,
                    "extensionField": "shift.note", "audience": ["managers"]
                }]
            });
            let gate = publish(
                &pool,
                input(
                    narrowed_rollback,
                    MenuHumanDecision::PublishApproved,
                    Some("editor-1".to_owned()),
                    true,
                    2,
                ),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
            assert_eq!(gate.reason, MenuPublishGateReason::ApprovalRouteNotSatisfied);
            assert_eq!(gate.assessment.published_version, 2);
            assert_eq!(gate.assessment.draft_version, 1);
            assert_eq!(gate.version_in_use, 2);
            assert_eq!(gate.assessment.impact.level, MenuImpactLevel::Unknown);
            assert!(
                gate.assessment
                    .impact
                    .contains(MenuImpactReason::AudienceNarrowed)
            );
            assert!(
                gate.assessment
                    .impact
                    .contains(MenuImpactReason::VersionNotAdvancing)
            );
            assert!(
                !gate
                    .assessment
                    .impact
                    .contains(MenuImpactReason::AudienceWidened)
            );
            assert!(gate.assessment.routes.iter().any(|route| {
                route.kind.as_str() == "organization"
                    && route
                        .reasons
                        .contains(&MenuImpactReason::AudienceNarrowed)
            }));
            assert!(gate.assessment.routes.iter().any(|route| {
                route.kind.as_str() == "organization"
                    && route
                        .reasons
                        .contains(&MenuImpactReason::VersionNotAdvancing)
            }));

            assert_eq!(reread_published(&pool).await.unwrap(), before);
            let after_row = sqlx::query(pointer_sql)
                .bind(COMPANY)
                .bind(MENU)
                .fetch_one(pool.raw())
                .await
                .unwrap();
            assert_eq!(
                (
                    after_row.get::<i64, _>("version"),
                    after_row.get::<Value, _>("definition_json"),
                    after_row.get::<i64, _>("created_at"),
                    after_row.get::<i64, _>("updated_at"),
                ),
                before_pointer
            );
            assert!(reread_pending(&pool).await.is_none());
            assert_eq!(assessment_count(&pool, MENU).await, before_count + 1);
            let row = sqlx::query(
                "SELECT reason_codes,impact_level,published_version,draft_version,version_in_use,decision \
                 FROM supplementary_menu_assessments WHERE company_id=$1 AND menu_id=$2 ORDER BY id DESC LIMIT 1",
            )
            .bind(COMPANY)
            .bind(MENU)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            let reason_codes = row.get::<String, _>("reason_codes");
            assert!(reason_codes.contains("audience-narrowed"), "{reason_codes}");
            assert!(
                reason_codes.contains("version-not-advancing"),
                "{reason_codes}"
            );
            assert_eq!(row.get::<String, _>("impact_level"), "unknown");
            assert_eq!(row.get::<i64, _>("published_version"), 2);
            assert_eq!(row.get::<i64, _>("draft_version"), 1);
            assert_eq!(row.get::<i64, _>("version_in_use"), 2);
            assert_eq!(row.get::<String, _>("decision"), "publish-approved");
            assert!(stored_via_ports(&pool, MENU, 100).await.iter().any(|stored| {
                stored.outcome == MenuPublishOutcome::Denied
                    && stored.reason == MenuPublishGateReason::ApprovalRouteNotSatisfied
                    && stored.assessment.draft_version == 1
                    && stored
                        .assessment
                        .impact
                        .contains(MenuImpactReason::AudienceNarrowed)
            }));
        })
    });
}
