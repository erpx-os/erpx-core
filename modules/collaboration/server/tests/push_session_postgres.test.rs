//! Real-Postgres exercised-path pins for `PgPushSessionUnit` on caller-owned
//! serializable units: subscribe (`register_push`: previous-owner eviction,
//! preferences enable, seal, store with same-session conflict preservation),
//! remove (`remove_push_device`: endpoint, whole session, unconfigured
//! no-op, disable only when the last device goes), preferences
//! (`lock_push_preference_sources` + `save_push_preferences` retaining the
//! stored `enabled` flag behind the retained-image seal) and revoke
//! (`remove_current_push_session` cross-Company, missing-table no-op), plus
//! rollback and seal-failure transaction boundaries.
//!
//! Owner-local harness note: this crate carries no fixture module of its own
//! under `server/tests/`; the only support is the shared leased-database
//! fixture at repo-root `tests/support/rust-postgres.rs`, included read-only
//! via `#[path]` exactly as the planning W150 suite does. Like that suite,
//! every test skips when `ERPX_TEST_ADMIN_URL` is absent.
#![allow(dead_code)]
#[path = "../../../../tests/support/rust-postgres.rs"]
mod fixture;

use erpx_collaboration_server::public::push_session::{
    JsString, PgPushSessionUnit, PushActor, PushSessionPorts, PushSessionUnit, RawJson,
    RegisterPush, endpoint_hash, push_disabled, register_push, remove_current_push_session,
    remove_push_device,
    remove_push_session,
};
use erpx_collaboration_server::public::web_push::{
    CurrentPushPreferenceAuthority, PushPreferenceInput, lock_push_preference_sources,
    save_push_preferences,
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};
use std::sync::atomic::{AtomicUsize, Ordering};

type Error = PgTransactionError<BusinessError>;

const C1: &str = "company-1";
const C2: &str = "company-2";
const U1: &str = "user-1";
const U2: &str = "user-2";
const EP_A: &str = "https://fcm.googleapis.com/fcm/send/token-a";
const EP_B: &str = "https://fcm.googleapis.com/fcm/send/token-b";
const EP_C: &str = "https://fcm.googleapis.com/fcm/send/token-c";
const ORIGIN: &str = "https://work.example.test";

/// Minimal relations copied from `migrations/postgres/holding-write/0328`
/// plus the `inbox_deliveries` stub the jobs FK references.
const DDL: &str = "\
CREATE TABLE inbox_deliveries(id TEXT PRIMARY KEY);\
CREATE TABLE push_preferences(\
 company_id TEXT NOT NULL,user_id TEXT NOT NULL,\
 enabled BOOLEAN NOT NULL DEFAULT false,\
 work_enabled BOOLEAN NOT NULL DEFAULT true,\
 mention_enabled BOOLEAN NOT NULL DEFAULT true,\
 system_enabled BOOLEAN NOT NULL DEFAULT true,\
 calendar_enabled BOOLEAN NOT NULL DEFAULT false,\
 notice_enabled BOOLEAN NOT NULL DEFAULT false,\
 quiet_start_minute INTEGER CHECK(quiet_start_minute BETWEEN 0 AND 1439),\
 quiet_end_minute INTEGER CHECK(quiet_end_minute BETWEEN 0 AND 1439),\
 updated_at BIGINT NOT NULL,PRIMARY KEY(company_id,user_id),\
 CHECK((quiet_start_minute IS NULL)=(quiet_end_minute IS NULL)),\
 CHECK(quiet_start_minute IS NULL OR quiet_start_minute<>quiet_end_minute));\
CREATE TABLE push_subscriptions(\
 id TEXT PRIMARY KEY,company_id TEXT NOT NULL,user_id TEXT NOT NULL,\
 session_id TEXT NOT NULL,origin TEXT NOT NULL,inbox_path TEXT NOT NULL,\
 endpoint_hash TEXT NOT NULL,sealed_subscription TEXT NOT NULL,\
 created_at BIGINT NOT NULL,updated_at BIGINT NOT NULL,\
 scan_at BIGINT NOT NULL,cursor_at BIGINT NOT NULL,cursor_id TEXT NOT NULL DEFAULT '',\
 UNIQUE(company_id,endpoint_hash),\
 FOREIGN KEY(company_id,user_id) REFERENCES push_preferences(company_id,user_id) ON DELETE CASCADE);\
CREATE TABLE push_delivery_jobs(\
 id TEXT PRIMARY KEY,company_id TEXT NOT NULL,\
 inbox_delivery_id TEXT NOT NULL REFERENCES inbox_deliveries(id) ON DELETE CASCADE,\
 subscription_id TEXT NOT NULL REFERENCES push_subscriptions(id) ON DELETE CASCADE,\
 status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','sent','dead')),\
 attempts INTEGER NOT NULL DEFAULT 0,next_attempt_at BIGINT NOT NULL,\
 lease_token TEXT,lease_until BIGINT,last_status INTEGER,\
 created_at BIGINT NOT NULL,sent_at BIGINT,\
 UNIQUE(inbox_delivery_id,subscription_id));";

#[derive(Default)]
struct FakePorts {
    configured: bool,
    seal_ok: bool,
    seal_calls: AtomicUsize,
}

impl FakePorts {
    fn live() -> Self {
        Self {
            configured: true,
            seal_ok: true,
            seal_calls: AtomicUsize::new(0),
        }
    }
    fn calls(&self) -> usize {
        self.seal_calls.load(Ordering::SeqCst)
    }
}

impl PushSessionPorts for FakePorts {
    async fn configured(&self) -> bool {
        self.configured
    }
    async fn allowed_origin(&self, origin: &str) -> bool {
        origin == ORIGIN
    }
    async fn seal(
        &self,
        subscription: &erpx_collaboration_server::public::push_session::PushSubscriptionInput,
    ) -> Result<String, BusinessError> {
        let n = self.seal_calls.fetch_add(1, Ordering::SeqCst);
        if self.seal_ok {
            Ok(format!("sealed-{n}:{}", subscription.endpoint))
        } else {
            Err(push_disabled())
        }
    }
}

struct Authority {
    company: String,
    user: String,
}

impl CurrentPushPreferenceAuthority for Authority {
    fn company_id(&self) -> &str {
        &self.company
    }
    fn user_id(&self) -> &str {
        &self.user
    }
    async fn require_current(&self, _c: &mut PgConnection) -> Result<(), Error> {
        Ok(())
    }
}

fn admin_absent() -> bool {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping push-session Postgres: ERPX_TEST_ADMIN_URL absent");
        true
    } else {
        false
    }
}

fn actor(company: &str, user: &str, session: Option<&str>) -> PushActor {
    PushActor {
        company_id: company.into(),
        user_id: user.into(),
        session_id: session.map(str::to_owned),
    }
}

fn raw(endpoint: &str) -> RawJson {
    RawJson::from_value(&json!({
        "endpoint": endpoint,
        "keys": {
            "p256dh": format!("{}AQE", "AQEB".repeat(21)),
            "auth": format!("{}Ag", "AgIC".repeat(5))
        }
    }))
}

async fn seed(pool: &DatabasePool) {
    sqlx::raw_sql(AssertSqlSafe(DDL.to_owned()))
        .execute(pool.raw())
        .await
        .unwrap();
}

async fn seed_pref(pool: &DatabasePool, company: &str, user: &str, enabled: bool, now: i64) {
    sqlx::query(
        "INSERT INTO push_preferences(company_id,user_id,enabled,updated_at) VALUES($1,$2,$3,$4)",
    )
    .bind(company)
    .bind(user)
    .bind(enabled)
    .bind(now)
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_sub(
    pool: &DatabasePool,
    id: &str,
    company: &str,
    user: &str,
    session: &str,
    endpoint: &str,
    sealed: &str,
    now: i64,
) {
    sqlx::query(
        "INSERT INTO push_subscriptions(id,company_id,user_id,session_id,origin,inbox_path,endpoint_hash,sealed_subscription,created_at,updated_at,scan_at,cursor_at,cursor_id) VALUES($1,$2,$3,$4,$5,'/inbox',$6,$7,$8,$8,$8,$8,'')",
    )
    .bind(id)
    .bind(company)
    .bind(user)
    .bind(session)
    .bind(ORIGIN)
    .bind(endpoint_hash(endpoint))
    .bind(sealed)
    .bind(now)
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn sub_count(pool: &DatabasePool, id: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM push_subscriptions WHERE id=$1")
        .bind(id)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn pref(pool: &DatabasePool, company: &str, user: &str) -> Option<(bool, i64)> {
    sqlx::query(
        "SELECT enabled,updated_at FROM push_preferences WHERE company_id=$1 AND user_id=$2",
    )
    .bind(company)
    .bind(user)
    .fetch_optional(pool.raw())
    .await
    .unwrap()
    .map(|r| (r.get("enabled"), r.get("updated_at")))
}

fn business_code(error: &Error) -> &str {
    match error {
        Error::Business(e) => &e.code,
        Error::Persistence(e) => e.code,
    }
}

/// Subscribe: a new owner evicts the previous owner's jobs and row and
/// disables only that previous owner; preferences enable and the sealed
/// subscription land together. Same user+session re-register preserves
/// created/scan/cursor through the conflict update; same user on a new
/// session evicts without disabling.
#[tokio::test]
async fn pg_subscribe_seals_stores_and_evicts_previous_owner() {
    if admin_absent() {
        return;
    }
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        seed_pref(&pool, C1, U2, true, 5).await;
        seed_sub(&pool, "old-sub", C1, U2, "session-2", EP_A, "sealed-old", 5).await;
        sqlx::query("INSERT INTO inbox_deliveries VALUES('d1')")
            .execute(pool.raw())
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO push_delivery_jobs(id,company_id,inbox_delivery_id,subscription_id,next_attempt_at,created_at) VALUES('j1',$1,'d1','old-sub',0,5)",
        )
        .bind(C1)
        .execute(pool.raw())
        .await
        .unwrap();
        let ports = FakePorts::live();

        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let receipt = {
                let mut unit = PgPushSessionUnit::new(&mut tx);
                register_push(
                    &mut unit,
                    &ports,
                    RegisterPush {
                        actor: &actor(C1, U1, Some("session-1")),
                        origin: ORIGIN,
                        inbox_path: "/inbox",
                        raw: &raw(EP_A),
                        now: 10,
                        new_id: "sub-1",
                    },
                )
                .await
                .unwrap()
            };
            assert!(receipt.enabled);
            tx.commit().await.unwrap();
        }
        assert_eq!(ports.calls(), 1, "seal runs once on the subscribe path");
        let row = sqlx::query(
            "SELECT id,user_id,session_id,origin,inbox_path,endpoint_hash,sealed_subscription,created_at,updated_at,scan_at,cursor_at,cursor_id FROM push_subscriptions WHERE company_id=$1",
        )
        .bind(C1)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(row.get::<String, _>("id"), "sub-1");
        assert_eq!(row.get::<String, _>("user_id"), U1);
        assert_eq!(row.get::<String, _>("session_id"), "session-1");
        assert_eq!(row.get::<String, _>("sealed_subscription"), format!("sealed-0:{EP_A}"));
        assert_eq!(row.get::<String, _>("endpoint_hash"), endpoint_hash(EP_A));
        assert_eq!(row.get::<i64, _>("created_at"), 10);
        assert_eq!(row.get::<i64, _>("updated_at"), 10);
        assert_eq!(row.get::<i64, _>("scan_at"), 10);
        assert_eq!(row.get::<i64, _>("cursor_at"), 10);
        assert_eq!(row.get::<String, _>("cursor_id"), "");
        assert_eq!(sub_count(&pool, "old-sub").await, 0);
        let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM push_delivery_jobs WHERE id='j1'")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(jobs, 0, "previous owner's queued jobs are removed first");
        assert_eq!(pref(&pool, C1, U2).await, Some((false, 10)));
        assert_eq!(pref(&pool, C1, U1).await, Some((true, 10)));

        // Same user+session: the conflict update keeps the original row id
        // and its created/scan/cursor, refreshing only the sealed payload.
        sqlx::query("UPDATE push_subscriptions SET scan_at=88,cursor_at=99,cursor_id='cur1' WHERE id='sub-1'")
            .execute(pool.raw())
            .await
            .unwrap();
        sqlx::query("INSERT INTO inbox_deliveries VALUES('d2')")
            .execute(pool.raw())
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO push_delivery_jobs(id,company_id,inbox_delivery_id,subscription_id,next_attempt_at,created_at) VALUES('j2',$1,'d2','sub-1',0,10)",
        )
        .bind(C1)
        .execute(pool.raw())
        .await
        .unwrap();
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            {
                let mut unit = PgPushSessionUnit::new(&mut tx);
                register_push(
                    &mut unit,
                    &ports,
                    RegisterPush {
                        actor: &actor(C1, U1, Some("session-1")),
                        origin: ORIGIN,
                        inbox_path: "/inbox",
                        raw: &raw(EP_A),
                        now: 20,
                        new_id: "sub-ignored",
                    },
                )
                .await
                .unwrap();
            }
            tx.commit().await.unwrap();
        }
        let row = sqlx::query(
            "SELECT id,sealed_subscription,created_at,updated_at,scan_at,cursor_at,cursor_id FROM push_subscriptions WHERE company_id=$1",
        )
        .bind(C1)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(row.get::<String, _>("id"), "sub-1");
        assert_eq!(row.get::<String, _>("sealed_subscription"), format!("sealed-1:{EP_A}"));
        assert_eq!(row.get::<i64, _>("created_at"), 10);
        assert_eq!(row.get::<i64, _>("scan_at"), 88);
        assert_eq!(row.get::<i64, _>("cursor_at"), 99);
        assert_eq!(row.get::<String, _>("cursor_id"), "cur1");
        assert_eq!(row.get::<i64, _>("updated_at"), 20);
        let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM push_delivery_jobs WHERE id='j2'")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(jobs, 1, "same owner+session keeps queued jobs");

        // Same user, new session: evict jobs+row, but never disable the user.
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            {
                let mut unit = PgPushSessionUnit::new(&mut tx);
                register_push(
                    &mut unit,
                    &ports,
                    RegisterPush {
                        actor: &actor(C1, U1, Some("session-9")),
                        origin: ORIGIN,
                        inbox_path: "/inbox",
                        raw: &raw(EP_A),
                        now: 30,
                        new_id: "sub-9",
                    },
                )
                .await
                .unwrap();
            }
            tx.commit().await.unwrap();
        }
        assert_eq!(sub_count(&pool, "sub-1").await, 0);
        assert_eq!(sub_count(&pool, "sub-9").await, 1);
        let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM push_delivery_jobs WHERE id='j2'")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(jobs, 0);
        assert_eq!(pref(&pool, C1, U1).await, Some((true, 30)));
    })
    .await;
}

/// Remove: one endpoint, then the whole session; preferences disable only
/// when the last device for the Company+user is gone. Unconfigured removal
/// is a no-op success that needs no session and touches nothing.
#[tokio::test]
async fn pg_remove_device_disables_only_when_last_device_goes() {
    if admin_absent() {
        return;
    }
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        seed_pref(&pool, C1, U1, true, 1).await;
        seed_sub(&pool, "s-a", C1, U1, "session-1", EP_A, "sealed-a", 1).await;
        seed_sub(&pool, "s-b", C1, U1, "session-1", EP_B, "sealed-b", 1).await;
        seed_sub(&pool, "s-c", C1, U1, "session-2", EP_C, "sealed-c", 1).await;
        let ports = FakePorts::live();

        // Unconfigured: removed without a session, rows untouched.
        let off = FakePorts::default();
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let receipt = {
                let mut unit = PgPushSessionUnit::new(&mut tx);
                remove_push_device(&mut unit, &off, &actor(C1, U1, None), None, 99)
                    .await
                    .unwrap()
            };
            assert!(receipt.removed);
            tx.commit().await.unwrap();
        }
        assert_eq!(sub_count(&pool, "s-b").await, 1);
        assert_eq!(pref(&pool, C1, U1).await, Some((true, 1)));

        // One endpoint out of session-1: the rest keep preferences enabled.
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            {
                let mut unit = PgPushSessionUnit::new(&mut tx);
                let receipt = remove_push_device(
                    &mut unit,
                    &ports,
                    &actor(C1, U1, Some("session-1")),
                    Some(&JsString::from_text(EP_A)),
                    11,
                )
                .await
                .unwrap();
                assert!(receipt.removed);
                // The unit sees its own uncommitted delete.
                let gone = unit.endpoint_owner(C1, &endpoint_hash(EP_A)).await.unwrap();
                assert!(gone.is_none());
                let kept = unit.endpoint_owner(C1, &endpoint_hash(EP_B)).await.unwrap();
                assert_eq!(kept.map(|o| o.id), Some("s-b".to_owned()));
            }
            tx.commit().await.unwrap();
        }
        assert_eq!(sub_count(&pool, "s-a").await, 0);
        assert_eq!(pref(&pool, C1, U1).await, Some((true, 1)));

        // Whole session-1 out: session-2's device still holds preferences on.
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            {
                let mut unit = PgPushSessionUnit::new(&mut tx);
                remove_push_device(
                    &mut unit,
                    &ports,
                    &actor(C1, U1, Some("session-1")),
                    None,
                    12,
                )
                .await
                .unwrap();
            }
            tx.commit().await.unwrap();
        }
        assert_eq!(sub_count(&pool, "s-b").await, 0);
        assert_eq!(sub_count(&pool, "s-c").await, 1);
        assert_eq!(pref(&pool, C1, U1).await, Some((true, 1)));

        // Last device gone: preferences disable at the removal time.
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            {
                let mut unit = PgPushSessionUnit::new(&mut tx);
                remove_push_device(
                    &mut unit,
                    &ports,
                    &actor(C1, U1, Some("session-2")),
                    Some(&JsString::from_text(EP_C)),
                    13,
                )
                .await
                .unwrap();
            }
            tx.commit().await.unwrap();
        }
        assert_eq!(sub_count(&pool, "s-c").await, 0);
        assert_eq!(pref(&pool, C1, U1).await, Some((false, 13)));
    })
    .await;
}

/// Preferences seal + cross-Company revoke: the fence lock gates the save,
/// the save replaces only category/quiet fields (stored `enabled` is
/// retained) and the retained image detects a same-unit rewrite; revoke
/// then deletes the session's devices in every Company and disables only
/// Companies left with no device.
#[tokio::test]
async fn pg_preferences_retain_enabled_and_revoke_cross_company() {
    if admin_absent() {
        return;
    }
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        seed_pref(&pool, C1, U1, true, 1).await;
        seed_pref(&pool, C2, U1, true, 1).await;
        seed_sub(&pool, "a1", C1, U1, "session-1", EP_A, "sealed-a1", 1).await;
        seed_sub(&pool, "a2", C2, U1, "session-1", EP_A, "sealed-a2", 1).await;
        seed_sub(&pool, "keep", C1, U1, "session-2", EP_B, "sealed-keep", 1).await;
        let authority = Authority {
            company: C1.into(),
            user: U1.into(),
        };
        let input = PushPreferenceInput {
            work: false,
            mention: true,
            system: false,
            calendar: true,
            notice: true,
            quiet_start: Some(60),
            quiet_end: Some(120),
        };

        // No fence lock on a serializable unit: the save fails closed.
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let error = match save_push_preferences(&mut tx, &authority, &input, 21).await {
                Ok(_) => panic!("unlocked save must fail closed"),
                Err(error) => error,
            };
            assert_eq!(business_code(&error), "PUSH_PREFERENCE_FENCE_REQUIRED");
            tx.rollback().await.unwrap();
        }

        // Locked unit: a same-unit rewrite after the save breaks the seal.
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            lock_push_preference_sources(&mut tx).await.unwrap();
            let retained = save_push_preferences(&mut tx, &authority, &input, 21)
                .await
                .unwrap();
            retained.require_current(&mut tx, &authority).await.unwrap();
            sqlx::query("UPDATE push_preferences SET work_enabled=true WHERE company_id=$1 AND user_id=$2")
                .bind(C1)
                .bind(U1)
                .execute(&mut *tx)
                .await
                .unwrap();
            let error = retained.require_current(&mut tx, &authority).await.unwrap_err();
            assert_eq!(business_code(&error), "PUSH_CONTEXT_CHANGED");
            tx.rollback().await.unwrap();
        }
        assert_eq!(pref(&pool, C1, U1).await, Some((true, 1)), "rolled back");

        // Locked unit, clean save: enabled retained, categories replaced.
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            lock_push_preference_sources(&mut tx).await.unwrap();
            let retained = save_push_preferences(&mut tx, &authority, &input, 21)
                .await
                .unwrap();
            retained.require_current(&mut tx, &authority).await.unwrap();
            tx.commit().await.unwrap();
        }
        let row = sqlx::query(
            "SELECT enabled,work_enabled,mention_enabled,system_enabled,calendar_enabled,notice_enabled,quiet_start_minute,quiet_end_minute,updated_at FROM push_preferences WHERE company_id=$1 AND user_id=$2",
        )
        .bind(C1)
        .bind(U1)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(row.get::<bool, _>("enabled"), true, "save retains enabled");
        assert_eq!(row.get::<bool, _>("work_enabled"), false);
        assert_eq!(row.get::<bool, _>("mention_enabled"), true);
        assert_eq!(row.get::<bool, _>("system_enabled"), false);
        assert_eq!(row.get::<bool, _>("calendar_enabled"), true);
        assert_eq!(row.get::<bool, _>("notice_enabled"), true);
        assert_eq!(row.get::<Option<i32>, _>("quiet_start_minute"), Some(60));
        assert_eq!(row.get::<Option<i32>, _>("quiet_end_minute"), Some(120));
        assert_eq!(row.get::<i64, _>("updated_at"), 21);

        // Origin mismatch is refused before any revoke happens.
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let error = {
                let mut unit = PgPushSessionUnit::new(&mut tx);
                remove_current_push_session(
                    &mut unit,
                    Some("https://evil.example.test"),
                    ORIGIN,
                    Some((U1, "session-1")),
                    40,
                )
                .await
                .unwrap_err()
            };
            assert_eq!(business_code(&error), "ORIGIN_FORBIDDEN");
            tx.rollback().await.unwrap();
        }
        assert_eq!(sub_count(&pool, "a1").await, 1);

        // Revoke across Companies: both session-1 devices go; C1 keeps its
        // session-2 device (stays enabled), C2 has none left (disabled).
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            {
                let mut unit = PgPushSessionUnit::new(&mut tx);
                let receipt = remove_current_push_session(
                    &mut unit,
                    Some(ORIGIN),
                    ORIGIN,
                    Some((U1, "session-1")),
                    40,
                )
                .await
                .unwrap();
                assert!(receipt.removed);
            }
            tx.commit().await.unwrap();
        }
        assert_eq!(sub_count(&pool, "a1").await, 0);
        assert_eq!(sub_count(&pool, "a2").await, 0);
        assert_eq!(sub_count(&pool, "keep").await, 1);
        assert_eq!(pref(&pool, C1, U1).await, Some((true, 21)));
        assert_eq!(pref(&pool, C2, U1).await, Some((false, 40)));
    })
    .await;
}

/// Transaction boundaries: a rolled-back subscribe leaves no preference or
/// subscription row, and a seal failure (after preferences enable, before
/// store) surfaces its business error with the unit rolled back whole.
#[tokio::test]
async fn pg_subscribe_rollback_and_seal_failure_leave_no_rows() {
    if admin_absent() {
        return;
    }
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let ports = FakePorts::live();
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            {
                let mut unit = PgPushSessionUnit::new(&mut tx);
                register_push(
                    &mut unit,
                    &ports,
                    RegisterPush {
                        actor: &actor(C1, U1, Some("session-1")),
                        origin: ORIGIN,
                        inbox_path: "/inbox",
                        raw: &raw(EP_A),
                        now: 10,
                        new_id: "sub-rb",
                    },
                )
                .await
                .unwrap();
            }
            tx.rollback().await.unwrap();
        }
        assert_eq!(pref(&pool, C1, U1).await, None);
        assert_eq!(sub_count(&pool, "sub-rb").await, 0);

        let failing = FakePorts {
            configured: true,
            seal_ok: false,
            seal_calls: AtomicUsize::new(0),
        };
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let error = {
                let mut unit = PgPushSessionUnit::new(&mut tx);
                register_push(
                    &mut unit,
                    &failing,
                    RegisterPush {
                        actor: &actor(C1, U1, Some("session-1")),
                        origin: ORIGIN,
                        inbox_path: "/inbox",
                        raw: &raw(EP_A),
                        now: 10,
                        new_id: "sub-seal",
                    },
                )
                .await
                .unwrap_err()
            };
            assert_eq!(business_code(&error), "PUSH_DISABLED");
            tx.rollback().await.unwrap();
        }
        assert_eq!(failing.calls(), 1, "seal was attempted before the failure");
        assert_eq!(
            pref(&pool, C1, U1).await,
            None,
            "enable rolled back with the unit"
        );
        assert_eq!(sub_count(&pool, "sub-seal").await, 0);
    })
    .await;
}

/// Missing subscription table: revoke is a no-op success decided by the
/// unit's `to_regclass` probe (`remove_current_push_session` delegates to
/// the same path).
#[tokio::test]
async fn pg_revoke_missing_subscription_table_is_noop() {
    if admin_absent() {
        return;
    }
    fixture::with_database(2, |pool| async move {
        // Only push_preferences exists; push_subscriptions is absent.
        sqlx::raw_sql(AssertSqlSafe(
            "CREATE TABLE push_preferences(company_id TEXT NOT NULL,user_id TEXT NOT NULL,enabled BOOLEAN NOT NULL DEFAULT false,work_enabled BOOLEAN NOT NULL DEFAULT true,mention_enabled BOOLEAN NOT NULL DEFAULT true,system_enabled BOOLEAN NOT NULL DEFAULT true,calendar_enabled BOOLEAN NOT NULL DEFAULT false,notice_enabled BOOLEAN NOT NULL DEFAULT false,quiet_start_minute INTEGER,quiet_end_minute INTEGER,updated_at BIGINT NOT NULL,PRIMARY KEY(company_id,user_id))"
                .to_owned(),
        ))
        .execute(pool.raw())
        .await
        .unwrap();
        let mut conn = pool.raw().acquire().await.unwrap();
        let mut tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        let receipt = {
            let mut unit = PgPushSessionUnit::new(&mut tx);
            remove_push_session(&mut unit, U1, "session-1", 50).await.unwrap()
        };
        assert!(receipt.removed);
        tx.rollback().await.unwrap();
    })
    .await;
}
