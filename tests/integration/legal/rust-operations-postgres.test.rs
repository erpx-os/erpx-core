//! Native Legal operations POST actions (`view.save`, `import.preview`)
//! over leased PostgreSQL: saved-view upsert, replay, receipt/audit writes,
//! permission gates, and the pure preview classification.
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_legal_server::public::auxiliary::LegalAuxiliaryActor;
use erpx_legal_server::public::operations::{
    OperationsError, execute_operations, execute_saved_view,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{AssignmentId, CommandKey, CompanyId, HoldingId, UserId};
use serde_json::{Value, json};

fn actor(user: &str, permissions: &[&str]) -> LegalAuxiliaryActor {
    LegalAuxiliaryActor {
        user_id: UserId::new(user).unwrap(),
        assignment_id: AssignmentId::new(format!("assignment-{user}")).unwrap(),
        holding_id: HoldingId::new("holding-a").unwrap(),
        company_id: CompanyId::new("company-a").unwrap(),
        branch_id: None,
        department_id: None,
        role: "legal_manager".into(),
        permissions: permissions
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
    }
}

fn manager() -> LegalAuxiliaryActor {
    actor("user-one", &["legal.read", "legal.create"])
}

fn key(value: &str) -> CommandKey {
    CommandKey::new(value).unwrap()
}

async fn setup(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let migrations = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
}

fn view_body(search: &str) -> Value {
    json!({
        "action": "view.save",
        "name": "Open contracts",
        "query": {"kind": "contract", "search": search, "state": "open"}
    })
}

async fn saved_query(pool: &DatabasePool) -> Option<Value> {
    sqlx::query_scalar::<_, Value>(
        "SELECT query FROM legal_saved_views WHERE company_id='company-a' AND user_id='user-one' AND name='Open contracts'",
    )
    .fetch_optional(pool.raw())
    .await
    .unwrap()
}

fn business_code(error: OperationsError) -> String {
    match error {
        OperationsError::Business(error) => error.code.to_owned(),
        OperationsError::Persistence(_) => "persistence".to_owned(),
    }
}

#[tokio::test]
async fn view_save_upserts_replays_and_writes_receipt_audit_outbox() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let body = view_body("acme");
        let first = execute_saved_view(
            &pool,
            &manager(),
            &key("view-save-key-one"),
            "hash-one",
            &body,
            1000,
        )
        .await
        .unwrap();
        assert_eq!(first, json!({"id": "company-a", "version": 1}));
        assert_eq!(
            saved_query(&pool).await.unwrap(),
            json!({"kind": "contract", "search": "acme", "state": "open"})
        );

        // Same key and hash replays the retained result without a second write.
        let replay = execute_saved_view(
            &pool,
            &manager(),
            &key("view-save-key-one"),
            "hash-one",
            &body,
            2000,
        )
        .await
        .unwrap();
        assert_eq!(replay, first);

        // Same name under a new key upserts the stored query.
        let updated = execute_saved_view(
            &pool,
            &manager(),
            &key("view-save-key-two"),
            "hash-two",
            &view_body("beta"),
            3000,
        )
        .await
        .unwrap();
        assert_eq!(updated, first);
        assert_eq!(saved_query(&pool).await.unwrap()["search"], "beta");

        let views: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM legal_saved_views WHERE company_id='company-a'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(views, 1);
        let receipts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE operation='legal.view.save'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipts, 2);
        let audits: i64 =
            sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE action='legal.view.save'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(audits, 2);
        let outbox: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM outbox_events WHERE event_type='legal.view.save'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(outbox, 2);
    })
    .await;
}

#[tokio::test]
async fn view_save_denies_without_read_and_validates_before_writing() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let denied = execute_saved_view(
            &pool,
            &actor("user-one", &["legal.create"]),
            &key("view-save-key-denied"),
            "hash-denied",
            &view_body("acme"),
            1000,
        )
        .await
        .unwrap_err();
        assert_eq!(business_code(denied), "PERMISSION_REQUIRED");
        assert!(saved_query(&pool).await.is_none());

        let bad = json!({
            "action": "view.save",
            "name": "Open contracts",
            "query": {"kind": "bogus", "search": "", "state": ""}
        });
        let invalid = execute_saved_view(
            &pool,
            &manager(),
            &key("view-save-key-invalid"),
            "hash-invalid",
            &bad,
            1000,
        )
        .await
        .unwrap_err();
        assert_eq!(business_code(invalid), "LEGAL_REQUEST_INVALID");
        assert!(saved_query(&pool).await.is_none());
    })
    .await;
}

#[tokio::test]
async fn import_preview_classifies_rows_without_writing() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let body = json!({
            "action": "import.preview",
            "rows": [
                {
                    "kind": "contract", "title": "Supply agreement", "ownerId": "user-one",
                    "data": {"contractType": "MSA", "parties": "Acme and Beta", "value": 1500}
                },
                {"kind": "matter", "title": "x"}
            ]
        });
        let out = execute_operations(
            &pool,
            &manager(),
            &key("import-preview-key"),
            "hash-preview",
            &body,
            1000,
        )
        .await
        .unwrap();
        assert_eq!(out["count"], 2);
        assert_eq!(out["rows"].as_array().unwrap().len(), 1);
        assert_eq!(out["rows"][0]["classification"], "confidential");
        assert_eq!(out["errors"][0]["row"], 2);
        assert_eq!(out["digest"].as_str().unwrap().len(), 64);

        let denied = execute_operations(
            &pool,
            &actor("user-one", &["legal.read"]),
            &key("import-preview-denied"),
            "hash-denied",
            &body,
            1000,
        )
        .await
        .unwrap_err();
        assert_eq!(business_code(denied), "PERMISSION_REQUIRED");

        let receipts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE operation='legal.import.preview'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipts, 0);
    })
    .await;
}

#[tokio::test]
async fn view_save_isolates_same_name_and_key_across_companies() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let first = execute_saved_view(
            &pool,
            &manager(),
            &key("view-save-key-company-a"),
            "hash-a",
            &view_body("acme"),
            1000,
        )
        .await
        .unwrap();
        assert_eq!(first, json!({"id": "company-a", "version": 1}));

        let mut foreign = manager();
        foreign.company_id = CompanyId::new("company-b").unwrap();
        let other = execute_saved_view(
            &pool,
            &foreign,
            &key("view-save-key-company-b"),
            "hash-b",
            &view_body("beta"),
            2000,
        )
        .await
        .unwrap();
        assert_eq!(other, json!({"id": "company-b", "version": 1}));
        assert_eq!(saved_query(&pool).await.unwrap()["search"], "acme");
        let foreign_query: Value = sqlx::query_scalar(
            "SELECT query FROM legal_saved_views WHERE company_id='company-b' AND user_id='user-one' AND name='Open contracts'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(foreign_query["search"], "beta");

        let denied = execute_saved_view(
            &pool,
            &foreign,
            &key("view-save-key-company-a"),
            "hash-other",
            &view_body("gamma"),
            3000,
        )
        .await
        .unwrap_err();
        assert_eq!(business_code(denied), "IDEMPOTENCY_CONFLICT");
        assert_eq!(saved_query(&pool).await.unwrap()["search"], "acme");
        let foreign_query: Value = sqlx::query_scalar(
            "SELECT query FROM legal_saved_views WHERE company_id='company-b' AND user_id='user-one' AND name='Open contracts'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(foreign_query["search"], "beta");

        let views: i64 = sqlx::query_scalar("SELECT count(*) FROM legal_saved_views")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(views, 2);
        let receipts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE operation='legal.view.save'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipts, 2);
        let audits: i64 =
            sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE action='legal.view.save'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(audits, 2);
    })
    .await;
}

#[tokio::test]
async fn view_save_same_key_and_hash_conflicts_across_actor_scopes() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let body = view_body("acme");
        let owner = manager();
        let first = execute_saved_view(
            &pool,
            &owner,
            &key("view-save-key-shared"),
            "hash-shared",
            &body,
            1000,
        )
        .await
        .unwrap();
        assert_eq!(first, json!({"id": "company-a", "version": 1}));
        assert_eq!(saved_query(&pool).await.unwrap()["search"], "acme");

        let retry = execute_saved_view(
            &pool,
            &owner,
            &key("view-save-key-shared"),
            "hash-shared",
            &body,
            2000,
        )
        .await
        .unwrap();
        assert_eq!(retry, first);

        let mut foreign = actor("user-two", &["legal.read", "legal.create"]);
        foreign.company_id = CompanyId::new("company-b").unwrap();
        let cross_company = execute_saved_view(
            &pool,
            &foreign,
            &key("view-save-key-shared"),
            "hash-shared",
            &body,
            3000,
        )
        .await
        .unwrap_err();
        assert_eq!(business_code(cross_company), "IDEMPOTENCY_CONFLICT");
        assert_eq!(saved_query(&pool).await.unwrap()["search"], "acme");
        let foreign_view: Option<Value> = sqlx::query_scalar(
            "SELECT query FROM legal_saved_views WHERE company_id='company-b' AND user_id='user-two' AND name='Open contracts'",
        )
        .fetch_optional(pool.raw())
        .await
        .unwrap();
        assert!(foreign_view.is_none());

        let other_user = actor("user-two", &["legal.read", "legal.create"]);
        let cross_user = execute_saved_view(
            &pool,
            &other_user,
            &key("view-save-key-shared"),
            "hash-shared",
            &body,
            4000,
        )
        .await
        .unwrap_err();
        assert_eq!(business_code(cross_user), "IDEMPOTENCY_CONFLICT");
        let other_view: Option<Value> = sqlx::query_scalar(
            "SELECT query FROM legal_saved_views WHERE company_id='company-a' AND user_id='user-two' AND name='Open contracts'",
        )
        .fetch_optional(pool.raw())
        .await
        .unwrap();
        assert!(other_view.is_none());

        let mut reassigned = manager();
        reassigned.assignment_id = AssignmentId::new("assignment-changed").unwrap();
        let changed_assignment = execute_saved_view(
            &pool,
            &reassigned,
            &key("view-save-key-shared"),
            "hash-shared",
            &body,
            5000,
        )
        .await
        .unwrap_err();
        assert_eq!(business_code(changed_assignment), "IDEMPOTENCY_CONFLICT");
        assert_eq!(saved_query(&pool).await.unwrap()["search"], "acme");

        let views: i64 = sqlx::query_scalar("SELECT count(*) FROM legal_saved_views")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(views, 1);
        let receipts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE operation='legal.view.save'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipts, 1);
        let audits: i64 =
            sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE action='legal.view.save'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(audits, 1);
        let outbox: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM outbox_events WHERE event_type='legal.view.save'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(outbox, 1);
    })
    .await;
}
