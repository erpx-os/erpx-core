use erpx_sessions_server::public::session::{
    DatabaseConfig, PgSessions, PoolLimits, RenewPlan, RevokePlan, SCHEMA_SQL, SessionRepository,
    SessionRow, connect_pool_lazy,
};

const NOW: i64 = 1_700_000_000_000;

fn store() -> PgSessions {
    let config = DatabaseConfig::from_url("postgres://127.0.0.1:1/erpx_sessions_fixture").unwrap();
    let pool = connect_pool_lazy(&config, PoolLimits::default()).unwrap();
    PgSessions::new(pool)
}

fn row() -> SessionRow {
    SessionRow {
        id: "s-1".to_owned(),
        user_id: "user-1".to_owned(),
        created_at: NOW - 1_000,
        updated_at: NOW,
        expires_at: NOW + 3_600_000,
        absolute_expires_at: NOW + 86_400_000,
        revoked_at: None,
        version: 1,
        user_agent: Some("agent".to_owned()),
    }
}

#[tokio::test]
async fn list_invalid_actor_never_reaches_store() {
    let store = store();
    let error = store.list_by_user("").await.unwrap_err();
    assert_eq!(error.code, "SESSION_ACTOR_INVALID");
}

#[tokio::test]
async fn revoke_invalid_plan_never_reaches_store() {
    let store = store();
    let plan = RevokePlan {
        id: "s-1".to_owned(),
        user_id: "user-1".to_owned(),
        version: 1,
        revoked_at: NOW,
    };
    let error = store.save_revoke(&plan).await.unwrap_err();
    assert_eq!(error.code, "SESSION_INVALID");
}

#[tokio::test]
async fn revoke_wrong_owner_plan_shape_never_reaches_store() {
    let store = store();
    let plan = RevokePlan {
        id: "s-1".to_owned(),
        user_id: String::new(),
        version: 2,
        revoked_at: NOW,
    };
    let error = store.save_revoke(&plan).await.unwrap_err();
    assert_eq!(error.code, "SESSION_INVALID");
}

#[tokio::test]
async fn revoke_others_invalid_plan_never_reaches_store() {
    let store = store();
    let valid = RevokePlan {
        id: "s-1".to_owned(),
        user_id: "user-1".to_owned(),
        version: 2,
        revoked_at: NOW,
    };
    let mut bad = valid.clone();
    bad.id = "s-2".to_owned();
    bad.version = 1;
    let error = store.save_revoke_others(&[valid, bad]).await.unwrap_err();
    assert_eq!(error.code, "SESSION_INVALID");
}

#[tokio::test]
async fn revoke_others_empty_never_reaches_store() {
    let store = store();
    let saved = store.save_revoke_others(&[]).await.unwrap();
    assert!(saved.is_empty());
}

#[tokio::test]
async fn renew_invalid_plan_never_reaches_store() {
    let store = store();
    let plan = RenewPlan {
        id: "s-1".to_owned(),
        expires_at: 0,
        updated_at: NOW,
        version: 2,
    };
    let error = store.save_renewal(&plan).await.unwrap_err();
    assert_eq!(error.code, "SESSION_INVALID");
}

#[tokio::test]
async fn save_new_invalid_row_never_reaches_store() {
    let store = store();
    let mut bad = row();
    bad.version = 0;
    let error = store.save_new(&bad).await.unwrap_err();
    assert_eq!(error.code, "SESSION_INVALID");
    let mut bad = row();
    bad.user_id = String::new();
    let error = store.save_new(&bad).await.unwrap_err();
    assert_eq!(error.code, "SESSION_INVALID");
}

#[tokio::test]
async fn insert_invalid_row_never_reaches_store() {
    let store = store();
    let mut bad = row();
    bad.user_agent = Some("x".repeat(1025));
    let error = store.insert(&bad).await.unwrap_err();
    assert_eq!(error.code, "SESSION_INVALID");
}

#[tokio::test]
async fn revoke_others_duplicate_ids_never_reach_store() {
    let store = store();
    let plan = RevokePlan {
        id: "s-1".to_owned(),
        user_id: "user-1".to_owned(),
        version: 2,
        revoked_at: NOW,
    };
    let error = store
        .save_revoke_others(&[plan.clone(), plan])
        .await
        .unwrap_err();
    assert_eq!(error.code, "SESSION_CHANGED");
}

#[test]
fn schema_sql_is_public_and_owned() {
    assert!(SCHEMA_SQL.contains("CREATE TABLE IF NOT EXISTS sessions"));
    assert!(SCHEMA_SQL.contains("sessions_user_idx"));
}
