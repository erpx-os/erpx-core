use erpx_sessions_server::public::session::{
    ABSOLUTE_LIFETIME_MS, FRESH_AGE_MS, LIFETIME_MS, MAX_ROWS, MAX_VERSION, MemorySessions,
    RenewPlan,
    RevokePlan, SessionRepository, SessionRow, UPDATE_AGE_MS, create_session, list_sessions,
    plan_create, renew_session_if_due, renewal_due, renewed_expiry, revoke_other_sessions,
    revoke_session,
};

const NOW: i64 = 1_700_000_000_000;
const USER: &str = "user-1";

fn row(id: &str) -> SessionRow {
    SessionRow {
        id: id.to_owned(),
        user_id: USER.to_owned(),
        created_at: NOW - 1_000,
        updated_at: NOW,
        expires_at: NOW + 3_600_000,
        absolute_expires_at: NOW + 86_400_000,
        revoked_at: None,
        version: 1,
        user_agent: Some("agent".to_owned()),
    }
}

fn repo(rows: Vec<SessionRow>) -> MemorySessions {
    MemorySessions::new(rows)
}

#[tokio::test]
async fn create_starts_active_fresh_and_visible_only_to_owner() {
    let store = repo(vec![]);
    let view = create_session(&store, USER, "s-1", Some("agent".to_owned()), NOW)
        .await
        .unwrap();
    assert_eq!(view.id, "s-1");
    assert_eq!(view.status, "active");
    assert!(view.current);
    assert!(view.fresh);
    assert!(!view.renewal_due);
    assert_eq!(view.expires_at, NOW + LIFETIME_MS);
    assert_eq!(view.created_at, NOW);
    let mine = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert_eq!(mine.len(), 1);
    let theirs = list_sessions(&store, "user-2", None, NOW).await.unwrap();
    assert!(theirs.is_empty());
}

#[tokio::test]
async fn create_duplicate_id_fails_closed_for_any_owner() {
    let store = repo(vec![]);
    create_session(&store, USER, "s-1", None, NOW).await.unwrap();
    let same_owner = create_session(&store, USER, "s-1", None, NOW)
        .await
        .unwrap_err();
    assert_eq!(same_owner.code, "SESSION_SOURCE_INVALID");
    let other_owner = create_session(&store, "user-2", "s-1", None, NOW)
        .await
        .unwrap_err();
    assert_eq!(other_owner.code, "SESSION_SOURCE_INVALID");
    let mine = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert_eq!(mine.len(), 1);
    let theirs = list_sessions(&store, "user-2", None, NOW).await.unwrap();
    assert!(theirs.is_empty());
}

#[tokio::test]
async fn create_invalid_actor_rejected() {
    let store = repo(vec![]);
    let error = create_session(&store, "", "s-1", None, NOW)
        .await
        .unwrap_err();
    assert_eq!(error.code, "SESSION_ACTOR_INVALID");
}

#[test]
fn plan_create_bounds_id_agent_now_and_lifetimes() {
    let created = plan_create(USER, "s-1", Some("agent".to_owned()), NOW).unwrap();
    assert_eq!(created.user_id, USER);
    assert_eq!(created.version, 1);
    assert_eq!(created.revoked_at, None);
    assert_eq!(created.expires_at, NOW + LIFETIME_MS);
    assert_eq!(created.absolute_expires_at, NOW + ABSOLUTE_LIFETIME_MS);
    for (id, agent, now) in [
        ("bad id", None, NOW),
        ("", None, NOW),
        ("s-1", Some("x".repeat(1025)), NOW),
        ("s-1", None, 0),
        ("s-1", None, i64::MAX),
    ] {
        let error = plan_create(USER, id, agent, now).unwrap_err();
        assert_eq!(error.code, "SESSION_INVALID");
    }
    assert_eq!(
        plan_create("", "s-1", None, NOW).unwrap_err().code,
        "SESSION_ACTOR_INVALID"
    );
}

#[tokio::test]
async fn list_only_active_sorted_and_marks_current() {
    let mut older = row("s-old");
    older.created_at = NOW - 5_000;
    let mut expired = row("s-expired");
    expired.expires_at = NOW;
    let mut revoked = row("s-revoked");
    revoked.revoked_at = Some(NOW - 10);
    let mut other_user = row("s-other");
    other_user.user_id = "user-2".to_owned();
    let store = repo(vec![older, row("s-new"), expired, revoked, other_user]);
    let views = list_sessions(&store, USER, Some("s-new"), NOW).await.unwrap();
    let ids: Vec<&str> = views.iter().map(|view| view.id.as_str()).collect();
    assert_eq!(ids, vec!["s-new", "s-old"]);
    assert!(views[0].current);
    assert!(!views[1].current);
    assert!(views[0].fresh);
    assert_eq!(views[0].expires_at, NOW + 3_600_000);
    assert_eq!(views[0].status, "active");
}

#[tokio::test]
async fn list_duplicate_ids_fail_closed() {
    let store = repo(vec![row("s-1"), row("s-1")]);
    let error = list_sessions(&store, USER, None, NOW).await.unwrap_err();
    assert_eq!(error.code, "SESSION_SOURCE_INVALID");
}

#[tokio::test]
async fn list_over_row_cap_fails_closed() {
    let rows: Vec<SessionRow> = (0..=MAX_ROWS)
        .map(|index| row(&format!("s-{index}")))
        .collect();
    let store = repo(rows);
    let error = list_sessions(&store, USER, None, NOW).await.unwrap_err();
    assert_eq!(error.code, "SESSION_SOURCE_INVALID");
}

#[tokio::test]
async fn list_invalid_row_fails() {
    let mut bad = row("s-1");
    bad.user_agent = Some("x".repeat(1025));
    let store = repo(vec![bad]);
    let error = list_sessions(&store, USER, None, NOW).await.unwrap_err();
    assert_eq!(error.code, "SESSION_INVALID");
}

#[tokio::test]
async fn list_invalid_actor_rejected() {
    let store = repo(vec![row("s-1")]);
    let error = list_sessions(&store, "", None, NOW).await.unwrap_err();
    assert_eq!(error.code, "SESSION_ACTOR_INVALID");
}

#[test]
fn fresh_boundary_is_stale() {
    let mut value = row("s-1");
    value.created_at = NOW - FRESH_AGE_MS;
    assert!(!erpx_sessions_server::public::session::is_fresh(&value, NOW));
    value.created_at = NOW - FRESH_AGE_MS + 1;
    assert!(erpx_sessions_server::public::session::is_fresh(&value, NOW));
}

#[test]
fn renewal_due_boundary_is_inclusive() {
    let mut value = row("s-1");
    value.updated_at = NOW - UPDATE_AGE_MS;
    assert!(renewal_due(&value, NOW));
    value.updated_at = NOW - UPDATE_AGE_MS + 1;
    assert!(!renewal_due(&value, NOW));
}

#[test]
fn renewed_expiry_overflow_is_none() {
    assert_eq!(renewed_expiry(i64::MAX, i64::MAX), None);
}

#[test]
fn effective_expiry_prefers_earlier_absolute() {
    let mut value = row("s-1");
    value.absolute_expires_at = NOW + 60_000;
    let view = erpx_sessions_server::public::session::view(&value, None, NOW);
    assert_eq!(view.expires_at, NOW + 60_000);
}

#[tokio::test]
async fn revoke_happy_path_bumps_version() {
    let store = repo(vec![row("s-1")]);
    let view = revoke_session(&store, USER, "s-1", 1, NOW).await.unwrap();
    assert_eq!(view.status, "revoked");
    assert!(view.current);
    let after = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert!(after.is_empty());
    let error = revoke_session(&store, USER, "s-1", 2, NOW).await.unwrap_err();
    assert_eq!(error.code, "SESSION_CHANGED");
}

#[tokio::test]
async fn revoke_wrong_owner_is_not_found() {
    let store = repo(vec![row("s-1")]);
    let error = revoke_session(&store, "user-2", "s-1", 1, NOW)
        .await
        .unwrap_err();
    assert_eq!(error.code, "SESSION_NOT_FOUND");
}

#[tokio::test]
async fn revoke_stale_version_conflicts() {
    let store = repo(vec![row("s-1")]);
    let error = revoke_session(&store, USER, "s-1", 99, NOW)
        .await
        .unwrap_err();
    assert_eq!(error.code, "SESSION_CHANGED");
    let views = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert_eq!(views.len(), 1);
}

#[tokio::test]
async fn revoke_already_revoked_conflicts() {
    let mut value = row("s-1");
    value.revoked_at = Some(NOW - 10);
    value.version = 2;
    let store = repo(vec![value]);
    let error = revoke_session(&store, USER, "s-1", 2, NOW)
        .await
        .unwrap_err();
    assert_eq!(error.code, "SESSION_CHANGED");
}

#[tokio::test]
async fn revoke_others_skips_current_expired_and_revoked() {
    let mut expired = row("s-expired");
    expired.expires_at = NOW - 1;
    let mut revoked = row("s-revoked");
    revoked.revoked_at = Some(NOW - 10);
    let store = repo(vec![row("s-current"), row("s-b"), row("s-a"), expired, revoked]);
    let ids = revoke_other_sessions(&store, USER, "s-current", NOW)
        .await
        .unwrap();
    assert_eq!(ids, vec!["s-a".to_owned(), "s-b".to_owned()]);
    let views = list_sessions(&store, USER, Some("s-current"), NOW)
        .await
        .unwrap();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].id, "s-current");
}

#[tokio::test]
async fn revoke_others_missing_current_is_not_found() {
    let store = repo(vec![row("s-1")]);
    let error = revoke_other_sessions(&store, USER, "s-missing", NOW)
        .await
        .unwrap_err();
    assert_eq!(error.code, "SESSION_NOT_FOUND");
}

#[tokio::test]
async fn renew_caps_at_absolute_expiry() {
    let mut value = row("s-1");
    value.updated_at = NOW - UPDATE_AGE_MS;
    value.absolute_expires_at = NOW + 60_000;
    let store = repo(vec![value]);
    let view = renew_session_if_due(&store, "s-1", NOW).await.unwrap().unwrap();
    assert_eq!(view.expires_at, NOW + 60_000);
    assert!(!view.renewal_due);
    assert_eq!(view.status, "active");
}

#[tokio::test]
async fn renew_not_due_returns_none() {
    let store = repo(vec![row("s-1")]);
    let result = renew_session_if_due(&store, "s-1", NOW).await.unwrap();
    assert!(result.is_none());
}

#[tokio::test]
async fn renew_expired_returns_none() {
    let mut value = row("s-1");
    value.updated_at = NOW - UPDATE_AGE_MS;
    value.expires_at = NOW - 1;
    value.absolute_expires_at = NOW - 1;
    let store = repo(vec![value]);
    let result = renew_session_if_due(&store, "s-1", NOW).await.unwrap();
    assert!(result.is_none());
}

#[tokio::test]
async fn renew_unknown_session_is_not_found() {
    let store = repo(vec![row("s-1")]);
    let error = renew_session_if_due(&store, "s-missing", NOW)
        .await
        .unwrap_err();
    assert_eq!(error.code, "SESSION_NOT_FOUND");
}

fn revoke_plan(id: &str) -> RevokePlan {
    RevokePlan {
        id: id.to_owned(),
        user_id: USER.to_owned(),
        version: 2,
        revoked_at: NOW,
    }
}

#[tokio::test]
async fn revoke_others_batch_revokes_all_atomically() {
    let store = repo(vec![row("s-a"), row("s-b")]);
    let saved = store
        .save_revoke_others(&[revoke_plan("s-a"), revoke_plan("s-b")])
        .await
        .unwrap();
    assert_eq!(saved.len(), 2);
    assert!(saved.iter().all(|value| value.revoked_at == Some(NOW)));
    assert!(saved.iter().all(|value| value.version == 2));
    let views = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert!(views.is_empty());
}

#[tokio::test]
async fn revoke_others_batch_stale_plan_revokes_none() {
    let store = repo(vec![row("s-a"), row("s-b")]);
    let mut stale = revoke_plan("s-b");
    stale.version = 3;
    let error = store
        .save_revoke_others(&[revoke_plan("s-a"), stale])
        .await
        .unwrap_err();
    assert_eq!(error.code, "SESSION_CHANGED");
    let views = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert_eq!(views.len(), 2);
}

#[tokio::test]
async fn revoke_others_batch_wrong_owner_revokes_none() {
    let store = repo(vec![row("s-a")]);
    let mut foreign = revoke_plan("s-a");
    foreign.user_id = "user-2".to_owned();
    let error = store.save_revoke_others(&[foreign]).await.unwrap_err();
    assert_eq!(error.code, "SESSION_CHANGED");
    let views = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert_eq!(views.len(), 1);
}

#[tokio::test]
async fn revoke_others_batch_invalid_shape_revokes_none() {
    let store = repo(vec![row("s-a"), row("s-b")]);
    let mut bad = revoke_plan("s-b");
    bad.version = 1;
    let error = store
        .save_revoke_others(&[revoke_plan("s-a"), bad])
        .await
        .unwrap_err();
    assert_eq!(error.code, "SESSION_INVALID");
    let views = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert_eq!(views.len(), 2);
}

#[tokio::test]
async fn revoke_others_batch_duplicate_ids_revoke_none() {
    let store = repo(vec![row("s-a")]);
    let error = store
        .save_revoke_others(&[revoke_plan("s-a"), revoke_plan("s-a")])
        .await
        .unwrap_err();
    assert_eq!(error.code, "SESSION_CHANGED");
    let views = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert_eq!(views.len(), 1);
}

#[tokio::test]
async fn revoke_others_batch_empty_is_noop_and_current_only_ok() {
    let store = repo(vec![row("s-current")]);
    let saved = store.save_revoke_others(&[]).await.unwrap();
    assert!(saved.is_empty());
    let ids = revoke_other_sessions(&store, USER, "s-current", NOW)
        .await
        .unwrap();
    assert!(ids.is_empty());
    let views = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert_eq!(views.len(), 1);
}

#[test]
fn renew_plan_carries_next_version() {
    let mut value = row("s-1");
    value.updated_at = NOW - UPDATE_AGE_MS;
    value.version = 7;
    let plan: RenewPlan =
        erpx_sessions_server::public::session::plan_renewal(&value, NOW).unwrap();
    assert_eq!(plan.version, 8);
    assert_eq!(plan.updated_at, NOW);
}

#[tokio::test]
async fn revoke_invalid_plan_shape_never_mutates() {
    let store = repo(vec![row("s-1")]);
    let mut bad = revoke_plan("s-1");
    bad.version = 1;
    assert_eq!(
        store.save_revoke(&bad).await.unwrap_err().code,
        "SESSION_INVALID"
    );
    let mut bad = revoke_plan("s-1");
    bad.version = MAX_VERSION + 1;
    assert_eq!(
        store.save_revoke(&bad).await.unwrap_err().code,
        "SESSION_INVALID"
    );
    let mut bad = revoke_plan("s-1");
    bad.revoked_at = 0;
    assert_eq!(
        store.save_revoke(&bad).await.unwrap_err().code,
        "SESSION_INVALID"
    );
    let bad = revoke_plan("bad id");
    assert_eq!(
        store.save_revoke(&bad).await.unwrap_err().code,
        "SESSION_INVALID"
    );
    let mut bad = revoke_plan("s-1");
    bad.user_id = String::new();
    assert_eq!(
        store.save_revoke(&bad).await.unwrap_err().code,
        "SESSION_INVALID"
    );
    let views = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert_eq!(views.len(), 1);
    let view = revoke_session(&store, USER, "s-1", 1, NOW).await.unwrap();
    assert_eq!(view.status, "revoked");
}

#[tokio::test]
async fn revoke_at_max_version_plan_overflow_never_mutates() {
    let mut value = row("s-max");
    value.version = MAX_VERSION;
    let store = repo(vec![value]);
    let mut plan = revoke_plan("s-max");
    plan.version = MAX_VERSION + 1;
    assert_eq!(
        store.save_revoke(&plan).await.unwrap_err().code,
        "SESSION_INVALID"
    );
    let views = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert_eq!(views.len(), 1);
}

#[tokio::test]
async fn renew_invalid_plan_shape_never_mutates() {
    let store = repo(vec![row("s-1")]);
    let base = RenewPlan {
        id: "s-1".to_owned(),
        expires_at: NOW + 3_600_000,
        updated_at: NOW,
        version: 2,
    };
    let mut bad = base.clone();
    bad.version = 1;
    assert_eq!(
        store.save_renewal(&bad).await.unwrap_err().code,
        "SESSION_INVALID"
    );
    let mut bad = base.clone();
    bad.expires_at = 0;
    assert_eq!(
        store.save_renewal(&bad).await.unwrap_err().code,
        "SESSION_INVALID"
    );
    let mut bad = base.clone();
    bad.updated_at = 0;
    assert_eq!(
        store.save_renewal(&bad).await.unwrap_err().code,
        "SESSION_INVALID"
    );
    let mut bad = base.clone();
    bad.id = String::new();
    assert_eq!(
        store.save_renewal(&bad).await.unwrap_err().code,
        "SESSION_INVALID"
    );
    let saved = store.save_renewal(&base).await.unwrap();
    assert_eq!(saved.version, 2);
    assert_eq!(saved.expires_at, NOW + 3_600_000);
}

#[tokio::test]
async fn renew_at_max_version_plan_overflow_never_mutates() {
    let mut value = row("s-max");
    value.version = MAX_VERSION;
    let store = repo(vec![value]);
    let plan = RenewPlan {
        id: "s-max".to_owned(),
        expires_at: NOW + 3_600_000,
        updated_at: NOW,
        version: MAX_VERSION + 1,
    };
    assert_eq!(
        store.save_renewal(&plan).await.unwrap_err().code,
        "SESSION_INVALID"
    );
    let views = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert_eq!(views.len(), 1);
}

#[tokio::test]
async fn list_by_user_invalid_actor_rejected() {
    let store = repo(vec![row("s-1")]);
    let error = store.list_by_user("").await.unwrap_err();
    assert_eq!(error.code, "SESSION_ACTOR_INVALID");
}
