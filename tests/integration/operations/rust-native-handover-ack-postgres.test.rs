//! Native handover acknowledgement over real migrated PostgreSQL. Proves the
//! recipient guard, version fence, idempotent replay, Company isolation and
//! that the owner insert rolls back with the workflow receipt in one unit.
#![allow(dead_code)]
#[path = "../../support/operations/rust-operations-database.rs"]
mod fixture;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
    Router,
};
use erpx_operations_server::public::native_r3_handover_ack_write::{
    AckWriteTarget, router_for_holdings,
};
use erpx_platform_composition::operations::handover_acknowledgement::PgAckCommandLedger;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use serde_json::Value;
use std::sync::Arc;
use tower::ServiceExt;

const HOST: &str = "acme.example.test";
const KEY_RECIPIENT: &str = "00000000-0000-0000-0000-000000000001";
const KEY_VERSION: &str = "00000000-0000-0000-0000-000000000002";
const KEY_SCOPE: &str = "00000000-0000-0000-0000-000000000003";
const KEY_ATOMIC: &str = "00000000-0000-0000-0000-000000000005";

async fn migrate(pool: &DatabasePool) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations/postgres");
    let migrations = load_migrations(&root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
}

async fn seed(pool: &DatabasePool) {
    sqlx::query(
        "INSERT INTO social_posts(id,kind,author_id,author_name,company_id,body,state,version,audience_kind,purpose,created_at,updated_at) \
         VALUES('post-1','team','author','Author','company','Shift brief','published',3,'participants','handover',1,1)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO social_post_participants(post_id,user_id) \
         VALUES('post-1','author'),('post-1','reader'),('post-1','other')",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn router(pool: DatabasePool) -> Router {
    let ledger = PgAckCommandLedger::new(vec![((
        "company".to_owned(),
        "acme".to_owned(),
    ), pool.clone())]);
    router_for_holdings(
        vec![(
            AckWriteTarget {
                host: HOST.to_owned(),
                holding_slug: "acme".to_owned(),
                company_id: "company".to_owned(),
                origin: format!("https://{HOST}"),
            },
            pool,
        )],
        Arc::new(ledger),
    )
    .unwrap()
}

async fn post(
    app: &Router,
    company: &str,
    user: &str,
    key: &str,
    version: Option<&str>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method("POST")
        .uri("/api/v1/holdings/acme/handover/post-1/acknowledgement")
        .header("host", HOST)
        .header("origin", format!("https://{HOST}"))
        .header("x-erpx-context-company", company)
        .header("x-erpx-context-user", user)
        .header("idempotency-key", key);
    if let Some(version) = version {
        builder = builder.header("x-erpx-handover-version", version);
    }
    let response = app
        .clone()
        .oneshot(builder.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
    (
        status,
        serde_json::from_slice(&body).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn native_ack_pg_proves_recipient_version_replay_scope_and_atomicity() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        seed(&pool).await;
        let app = router(pool.clone());

        // An intended recipient acknowledges at the exact published version.
        let (status, body) = post(&app, "company", "reader", KEY_RECIPIENT, Some("3")).await;
        assert_eq!(status, StatusCode::OK, "recipient ack: {body}");
        assert_eq!(body["data"]["postId"], "post-1");
        assert_eq!(body["data"]["postVersion"], 3);
        assert_eq!(body["data"]["acknowledged"], true);
        assert_eq!(body["data"]["recipientCount"], 2);
        assert_eq!(body["data"]["acknowledgedCount"], 1);

        // The author is a participant but not a recipient: the guard holds.
        let (status, body) = post(&app, "company", "author", KEY_VERSION, Some("3")).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "author is not a recipient: {body}");
        assert_eq!(body["error"]["code"], "HANDOVER_RECIPIENT_REQUIRED");

        // A stale header cannot acknowledge a newer post version.
        let (status, body) = post(&app, "company", "other", KEY_VERSION, Some("2")).await;
        assert_eq!(status, StatusCode::CONFLICT, "stale version: {body}");
        assert_eq!(body["error"]["code"], "HANDOVER_SOURCE_CHANGED");

        // The exact target Company is mandatory for every Holding.
        let (status, body) = post(&app, "foreign", "reader", KEY_SCOPE, Some("3")).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "foreign company: {body}");
        assert_eq!(body["error"]["code"], "OPERATIONS_HANDOVER_ACK_INVALID");

        // Exact replay returns the receipt and never duplicates the owner row.
        let (status, replay) = post(&app, "company", "reader", KEY_RECIPIENT, Some("3")).await;
        assert_eq!(status, StatusCode::OK, "replay: {replay}");
        assert_eq!(replay["data"]["postId"], "post-1");
        assert_eq!(replay["data"]["acknowledged"], true);
        let acks: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM social_handover_acknowledgements \
             WHERE post_id='post-1' AND user_id='reader' AND post_version=3",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(acks, 1);
        let receipts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE command_id=$1",
        )
        .bind(KEY_RECIPIENT)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipts, 1);

        // Force the owner insert to fail after the ledger has staged the
        // receipt: the whole unit must roll back, leaving no receipt either.
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE FUNCTION fail_ack_insert() RETURNS trigger AS $$ \
             BEGIN IF NEW.command_id = '{KEY_ATOMIC}' THEN \
             RAISE EXCEPTION 'synthetic acknowledgement insert failure'; END IF; \
             RETURN NEW; END; $$ LANGUAGE plpgsql; \
             CREATE TRIGGER fail_ack_insert_trigger BEFORE INSERT \
             ON social_handover_acknowledgements FOR EACH ROW EXECUTE FUNCTION fail_ack_insert();"
        )))
        .execute(pool.raw())
        .await
        .unwrap();
        let (status, body) = post(&app, "company", "other", KEY_ATOMIC, Some("3")).await;
        assert_ne!(status, StatusCode::OK, "insert failure must fail the command: {body}");
        let receipts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE command_id=$1",
        )
        .bind(KEY_ATOMIC)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipts, 0, "receipt rolled back with the failed insert");
        let acks: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM social_handover_acknowledgements WHERE command_id=$1",
        )
        .bind(KEY_ATOMIC)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(acks, 0, "no acknowledgement row survived the rollback");
        let audit: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events WHERE command_id=$1",
        )
        .bind(KEY_ATOMIC)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(audit, 0, "audit rolled back with the failed insert");
    })
    .await;
}
