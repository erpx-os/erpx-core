use erpx_sessions_server::public::session::{
    ABSOLUTE_LIFETIME_MS, FRESH_AGE_MS, LIFETIME_MS, MAX_ROWS, MAX_VERSION, MemorySessions,
    RenewPlan, RevokePlan, SessionRepository, SessionRow, UPDATE_AGE_MS, create_session,
    digest_token, list_sessions, plan_create, project, renew_session_if_due, renewal_due,
    renewed_expiry, revoke_other_sessions, revoke_session,
};

const NOW: i64 = 1_700_000_000_000;
const USER: &str = "user-1";

fn tok(label: &str) -> String {
    digest_token(label)
}

fn dig(label: &str) -> String {
    digest_token(&tok(label))
}

fn row(id: &str) -> SessionRow {
    SessionRow {
        id: dig(id),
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
    let view = create_session(&store, USER, Some("agent".to_owned()), NOW)
        .await
        .unwrap();
    let token = view.token.clone().unwrap();
    assert_eq!(token.len(), 64);
    assert_ne!(view.id, token);
    assert_eq!(view.id, digest_token(&token));
    assert_eq!(view.version, 1);
    assert_eq!(view.status, "active");
    assert!(view.current);
    assert!(view.fresh);
    assert!(!view.renewal_due);
    assert_eq!(view.expires_at, NOW + LIFETIME_MS);
    assert_eq!(view.created_at, NOW);
    let mine = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].id, view.id);
    assert_eq!(mine[0].token, None);
    assert_eq!(mine[0].version, 1);
    let theirs = list_sessions(&store, "user-2", None, NOW).await.unwrap();
    assert!(theirs.is_empty());
}

#[tokio::test]
async fn create_generates_distinct_server_tokens_per_call() {
    let store = repo(vec![]);
    let first = create_session(&store, USER, None, NOW).await.unwrap();
    let second = create_session(&store, USER, None, NOW).await.unwrap();
    assert_ne!(first.token, second.token);
    assert_ne!(first.id, second.id);
    let mine = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert_eq!(mine.len(), 2);
}

#[tokio::test]
async fn repo_duplicate_create_same_owner_is_idempotent_other_owner_fails_closed() {
    let store = repo(vec![]);
    let saved = store.save_new(&row("s-1")).await.unwrap();
    let again = store.save_new(&row("s-1")).await.unwrap();
    assert_eq!(again.id, saved.id);
    assert_eq!(again.version, 1);
    let mine = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert_eq!(mine.len(), 1);
    let mut foreign = row("s-1");
    foreign.user_id = "user-2".to_owned();
    let error = store.save_new(&foreign).await.unwrap_err();
    assert_eq!(error.code, "SESSION_SOURCE_INVALID");
    let theirs = list_sessions(&store, "user-2", None, NOW).await.unwrap();
    assert!(theirs.is_empty());
}

#[tokio::test]
async fn create_invalid_actor_rejected() {
    let store = repo(vec![]);
    let error = create_session(&store, "", None, NOW).await.unwrap_err();
    assert_eq!(error.code, "SESSION_ACTOR_INVALID");
}

#[test]
fn plan_create_bounds_token_agent_now_and_lifetimes() {
    let created = plan_create(USER, &tok("s-1"), Some("agent".to_owned()), NOW).unwrap();
    assert_eq!(created.id, dig("s-1"));
    assert_ne!(created.id, tok("s-1"));
    assert_eq!(created.user_id, USER);
    assert_eq!(created.version, 1);
    assert_eq!(created.revoked_at, None);
    assert_eq!(created.expires_at, NOW + LIFETIME_MS);
    assert_eq!(created.absolute_expires_at, NOW + ABSOLUTE_LIFETIME_MS);
    for (token, agent, now) in [
        ("s-1".to_owned(), None, NOW),
        ("".to_owned(), None, NOW),
        ("bad id".to_owned(), None, NOW),
        ("A".repeat(64), None, NOW),
        ("a".repeat(63), None, NOW),
        ("a".repeat(65), None, NOW),
        (tok("s-1"), Some("x".repeat(1025)), NOW),
        (tok("s-1"), None, 0),
        (tok("s-1"), None, i64::MAX),
    ] {
        let error = plan_create(USER, &token, agent, now).unwrap_err();
        assert_eq!(error.code, "SESSION_INVALID");
    }
    assert_eq!(
        plan_create("", &tok("s-1"), None, NOW).unwrap_err().code,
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
    let views = list_sessions(&store, USER, Some(&tok("s-new")), NOW)
        .await
        .unwrap();
    let ids: Vec<&str> = views.iter().map(|view| view.id.as_str()).collect();
    assert_eq!(ids, vec![dig("s-new").as_str(), dig("s-old").as_str()]);
    assert!(views[0].current);
    assert!(!views[1].current);
    assert!(views[0].fresh);
    assert_eq!(views[0].version, 1);
    assert_eq!(views[0].token, None);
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
async fn list_over_row_cap_applies_limit_in_repository() {
    let rows: Vec<SessionRow> = (0..=MAX_ROWS)
        .map(|index| row(&format!("s-{index}")))
        .collect();
    let store = repo(rows);
    let views = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert_eq!(views.len(), MAX_ROWS);
}

#[test]
fn project_over_row_cap_fails_closed() {
    let rows: Vec<SessionRow> = (0..=MAX_ROWS)
        .map(|index| row(&format!("s-{index}")))
        .collect();
    let error = project(&rows, None, NOW).unwrap_err();
    assert_eq!(error.code, "SESSION_SOURCE_INVALID");
}

#[tokio::test]
async fn list_by_user_limit_truncates_in_repository_order() {
    let mut older = row("s-old");
    older.created_at = NOW - 5_000;
    let mut oldest = row("s-oldest");
    oldest.created_at = NOW - 9_000;
    let store = repo(vec![oldest, older, row("s-new")]);
    let rows = store.list_by_user(USER, 2, NOW).await.unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].id, dig("s-new"));
    assert_eq!(rows[1].id, dig("s-old"));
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
    assert_eq!(view.version, 1);
}

#[tokio::test]
async fn revoke_happy_path_bumps_version_and_repeat_is_idempotent() {
    let store = repo(vec![row("s-1")]);
    let view = revoke_session(&store, USER, &tok("s-1"), 1, NOW)
        .await
        .unwrap();
    assert_eq!(view.status, "revoked");
    assert_eq!(view.version, 2);
    assert!(view.current);
    let after = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert!(after.is_empty());
    let retry = revoke_session(&store, USER, &tok("s-1"), 1, NOW)
        .await
        .unwrap();
    assert_eq!(retry.status, "revoked");
    assert_eq!(retry.version, 2);
    let current = revoke_session(&store, USER, &tok("s-1"), 2, NOW)
        .await
        .unwrap();
    assert_eq!(current.version, 2);
}

#[tokio::test]
async fn revoke_wrong_owner_is_not_found() {
    let store = repo(vec![row("s-1")]);
    let error = revoke_session(&store, "user-2", &tok("s-1"), 1, NOW)
        .await
        .unwrap_err();
    assert_eq!(error.code, "SESSION_NOT_FOUND");
    let views = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert_eq!(views.len(), 1);
}

#[tokio::test]
async fn revoke_stale_version_conflicts() {
    let store = repo(vec![row("s-1")]);
    let error = revoke_session(&store, USER, &tok("s-1"), 99, NOW)
        .await
        .unwrap_err();
    assert_eq!(error.code, "SESSION_CHANGED");
    let views = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert_eq!(views.len(), 1);
}

#[tokio::test]
async fn revoke_already_revoked_with_applied_version_is_idempotent() {
    let mut value = row("s-1");
    value.revoked_at = Some(NOW - 10);
    value.version = 2;
    let store = repo(vec![value]);
    let view = revoke_session(&store, USER, &tok("s-1"), 2, NOW)
        .await
        .unwrap();
    assert_eq!(view.status, "revoked");
    assert_eq!(view.version, 2);
    let retry = revoke_session(&store, USER, &tok("s-1"), 1, NOW)
        .await
        .unwrap();
    assert_eq!(retry.version, 2);
    let error = revoke_session(&store, USER, &tok("s-1"), 99, NOW)
        .await
        .unwrap_err();
    assert_eq!(error.code, "SESSION_CHANGED");
    let foreign = revoke_session(&store, "user-2", &tok("s-1"), 2, NOW)
        .await
        .unwrap_err();
    assert_eq!(foreign.code, "SESSION_NOT_FOUND");
}

#[tokio::test]
async fn revoke_accepts_stored_digest_id_from_list() {
    let store = repo(vec![row("s-1")]);
    let listed = list_sessions(&store, USER, None, NOW).await.unwrap();
    let view = revoke_session(&store, USER, &listed[0].id.clone(), 1, NOW)
        .await
        .unwrap();
    assert_eq!(view.status, "revoked");
}

#[tokio::test]
async fn revoke_others_skips_current_expired_and_revoked() {
    let mut expired = row("s-expired");
    expired.expires_at = NOW - 1;
    let mut revoked = row("s-revoked");
    revoked.revoked_at = Some(NOW - 10);
    let store = repo(vec![row("s-current"), row("s-b"), row("s-a"), expired, revoked]);
    let ids = revoke_other_sessions(&store, USER, &tok("s-current"), NOW)
        .await
        .unwrap();
    let mut expected = vec![dig("s-a"), dig("s-b")];
    expected.sort();
    assert_eq!(ids, expected);
    let views = list_sessions(&store, USER, Some(&tok("s-current")), NOW)
        .await
        .unwrap();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].id, dig("s-current"));
}

#[tokio::test]
async fn revoke_others_missing_current_is_not_found() {
    let store = repo(vec![row("s-1")]);
    let error = revoke_other_sessions(&store, USER, &tok("s-missing"), NOW)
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
    let view = renew_session_if_due(&store, USER, &tok("s-1"), NOW)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(view.expires_at, NOW + 60_000);
    assert_eq!(view.version, 2);
    assert!(!view.renewal_due);
    assert_eq!(view.status, "active");
}

#[tokio::test]
async fn renew_not_due_returns_none() {
    let store = repo(vec![row("s-1")]);
    let result = renew_session_if_due(&store, USER, &tok("s-1"), NOW).await.unwrap();
    assert!(result.is_none());
}

#[tokio::test]
async fn renew_expired_returns_none() {
    let mut value = row("s-1");
    value.updated_at = NOW - UPDATE_AGE_MS;
    value.expires_at = NOW - 1;
    value.absolute_expires_at = NOW - 1;
    let store = repo(vec![value]);
    let result = renew_session_if_due(&store, USER, &tok("s-1"), NOW).await.unwrap();
    assert!(result.is_none());
}

#[tokio::test]
async fn renew_unknown_session_is_not_found() {
    let store = repo(vec![row("s-1")]);
    let error = renew_session_if_due(&store, USER, &tok("s-missing"), NOW)
        .await
        .unwrap_err();
    assert_eq!(error.code, "SESSION_NOT_FOUND");
}

#[tokio::test]
async fn renew_wrong_owner_is_not_found_and_does_not_mutate() {
    let mut value = row("s-1");
    value.updated_at = NOW - UPDATE_AGE_MS;
    let store = repo(vec![value]);
    let error = renew_session_if_due(&store, "user-2", &tok("s-1"), NOW)
        .await
        .unwrap_err();
    assert_eq!(error.code, "SESSION_NOT_FOUND");
    let views = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].version, 1);
    assert!(views[0].renewal_due);
}

#[tokio::test]
async fn load_for_user_requires_owner_and_stored_digest() {
    let store = repo(vec![row("s-1")]);
    let loaded = store.load_for_user(USER, &dig("s-1")).await.unwrap();
    assert!(loaded.is_some());
    assert!(store
        .load_for_user("user-2", &dig("s-1"))
        .await
        .unwrap()
        .is_none());
    assert!(store
        .load_for_user(USER, &tok("s-1"))
        .await
        .unwrap()
        .is_none());
}

fn revoke_plan(id: &str) -> RevokePlan {
    RevokePlan {
        id: dig(id),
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
    let again = store
        .save_revoke_others(&[revoke_plan("s-a"), revoke_plan("s-b")])
        .await
        .unwrap();
    assert_eq!(again.len(), 2);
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
    let ids = revoke_other_sessions(&store, USER, &tok("s-current"), NOW)
        .await
        .unwrap();
    assert!(ids.is_empty());
    let views = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert_eq!(views.len(), 1);
}

#[test]
fn renew_plan_carries_next_version_and_owner() {
    let mut value = row("s-1");
    value.updated_at = NOW - UPDATE_AGE_MS;
    value.version = 7;
    let plan: RenewPlan =
        erpx_sessions_server::public::session::plan_renewal(&value, NOW).unwrap();
    assert_eq!(plan.version, 8);
    assert_eq!(plan.updated_at, NOW);
    assert_eq!(plan.user_id, USER);
    assert_eq!(plan.id, dig("s-1"));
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
    let mut bad = revoke_plan("s-1");
    bad.id = "bad id".to_owned();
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
    let view = revoke_session(&store, USER, &tok("s-1"), 1, NOW).await.unwrap();
    assert_eq!(view.status, "revoked");
    let repeat = store.save_revoke(&revoke_plan("s-1")).await.unwrap();
    assert_eq!(repeat.version, 2);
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
        id: dig("s-1"),
        user_id: USER.to_owned(),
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
    let mut bad = base.clone();
    bad.user_id = String::new();
    assert_eq!(
        store.save_renewal(&bad).await.unwrap_err().code,
        "SESSION_INVALID"
    );
    let mut bad = base.clone();
    bad.user_id = "user-2".to_owned();
    assert_eq!(
        store.save_renewal(&bad).await.unwrap_err().code,
        "SESSION_CHANGED"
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
        id: dig("s-max"),
        user_id: USER.to_owned(),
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
    let error = store.list_by_user("", MAX_ROWS, NOW).await.unwrap_err();
    assert_eq!(error.code, "SESSION_ACTOR_INVALID");
}

#[tokio::test]
async fn renew_by_stored_digest_is_not_found() {
    let mut value = row("s-1");
    value.updated_at = NOW - UPDATE_AGE_MS;
    let store = repo(vec![value]);
    let listed = list_sessions(&store, USER, None, NOW).await.unwrap();
    let error = renew_session_if_due(&store, USER, &listed[0].id.clone(), NOW)
        .await
        .unwrap_err();
    assert_eq!(error.code, "SESSION_NOT_FOUND");
    let views = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert_eq!(views[0].version, 1);
    assert!(views[0].renewal_due);
    let renewed = renew_session_if_due(&store, USER, &tok("s-1"), NOW)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(renewed.version, 2);
}

#[tokio::test]
async fn save_new_differing_payload_conflicts_and_preserves_original() {
    let store = repo(vec![]);
    let saved = store.save_new(&row("s-1")).await.unwrap();
    let mut differs = row("s-1");
    differs.expires_at += 1;
    let error = store.save_new(&differs).await.unwrap_err();
    assert_eq!(error.code, "SESSION_CHANGED");
    let views = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].id, saved.id);
    assert_eq!(views[0].expires_at, NOW + 3_600_000);
    let mut differs = row("s-1");
    differs.revoked_at = Some(NOW);
    let error = store.save_new(&differs).await.unwrap_err();
    assert_eq!(error.code, "SESSION_CHANGED");
}

#[tokio::test]
async fn list_by_user_filters_inactive_before_limit() {
    let mut oldest = row("s-old");
    oldest.created_at = NOW - 9_000;
    let mut expired = row("s-expired");
    expired.created_at = NOW - 500;
    expired.expires_at = NOW - 1;
    expired.absolute_expires_at = NOW - 1;
    let mut revoked = row("s-revoked");
    revoked.created_at = NOW - 100;
    revoked.revoked_at = Some(NOW - 10);
    let store = repo(vec![expired, revoked, oldest]);
    let rows = store.list_by_user(USER, 1, NOW).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, dig("s-old"));
}

#[tokio::test]
async fn revoke_and_renew_reject_malformed_presented_values() {
    let store = repo(vec![row("s-1")]);
    for presented in ["s-1".to_owned(), "x".repeat(10_000), "A".repeat(64)] {
        let error = revoke_session(&store, USER, &presented, 1, NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "SESSION_NOT_FOUND");
        let error = renew_session_if_due(&store, USER, &presented, NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "SESSION_NOT_FOUND");
    }
    let views = list_sessions(&store, USER, None, NOW).await.unwrap();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].version, 1);
}

#[tokio::test]
async fn revoke_retry_validates_row_and_now_before_idempotent_return() {
    let mut value = row("s-1");
    value.revoked_at = Some(NOW - 10);
    value.version = 2;
    let store = repo(vec![value]);
    let error = revoke_session(&store, USER, &tok("s-1"), 1, 0)
        .await
        .unwrap_err();
    assert_eq!(error.code, "SESSION_INVALID");
    let mut corrupt = row("s-2");
    corrupt.revoked_at = Some(NOW - 10);
    corrupt.version = 2;
    corrupt.user_agent = Some("x".repeat(1025));
    let store = repo(vec![corrupt]);
    let error = revoke_session(&store, USER, &tok("s-2"), 2, NOW)
        .await
        .unwrap_err();
    assert_eq!(error.code, "SESSION_INVALID");
}
