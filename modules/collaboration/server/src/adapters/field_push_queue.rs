//! Field-only push queue. Caller retains one transaction for cursor + fanout,
//! and establishes current Account/Company session authority before admission.
use sqlx::{PgConnection, Row};

/// Enabled subscriptions in scanned-at rotation order (25 expired sessions
/// cannot starve later valid ones; `visited` advances the scan stamp).
pub const SQL_FIELD_SUBSCRIPTIONS: &str = "SELECT s.id,s.created_at,s.company_id,s.user_id,s.session_id,s.origin,s.sealed_subscription,s.inbox_path FROM push_subscriptions s JOIN push_preferences p ON p.company_id=s.company_id AND p.user_id=s.user_id LEFT JOIN native_field_push_cursors n ON n.subscription_id=s.id WHERE p.enabled ORDER BY coalesce(n.scanned_at,0),s.id LIMIT 25";
/// Subscription identity recheck under lock before fanout admission.
pub const SQL_FIELD_CURRENT: &str = "SELECT EXISTS(SELECT 1 FROM push_subscriptions WHERE id=$1 AND company_id=$2 AND user_id=$3 AND session_id=$4 AND origin=$5 AND sealed_subscription=$6 AND created_at=$7 FOR UPDATE)";
/// Ensure the diagnostic cursor row exists.
pub const SQL_FIELD_CURSOR_ENSURE: &str = "INSERT INTO native_field_push_cursors(subscription_id)VALUES($1)ON CONFLICT DO NOTHING";
/// Lock the cursor row; the cursor never excludes late commits.
pub const SQL_FIELD_CURSOR_LOCK: &str = "SELECT cursor_at,cursor_id FROM native_field_push_cursors WHERE subscription_id=$1 FOR UPDATE";
/// New Field deliveries at or after subscription creation; jobs already
/// observed for this subscription are excluded by the unique identity.
pub const SQL_FIELD_NEW_DELIVERIES: &str = "SELECT d.id,d.delivered_at,e.category FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id AND e.company_id=d.company_id WHERE d.company_id=$1 AND d.user_id=$2 AND erpx_field_push_source(e.source_type,e.source_id,e.company_id) AND d.delivered_at>=$3 AND NOT EXISTS(SELECT 1 FROM push_delivery_jobs j WHERE j.inbox_delivery_id=d.id AND j.subscription_id=$4) ORDER BY d.delivered_at,d.id LIMIT 50";
/// Queue one delivery: pending only while unread/unarchived and the live
/// category preference permits; otherwise a suppressed observation row.
pub const SQL_FIELD_QUEUE_DELIVERY: &str = "WITH observed AS (INSERT INTO push_delivery_jobs(id,company_id,inbox_delivery_id,subscription_id,next_attempt_at,created_at,status) SELECT $1,$2,$3,$4,$5,$5,CASE WHEN d.read_at IS NULL AND d.archived_at IS NULL AND p.enabled AND CASE $7 WHEN 'work' THEN p.work_enabled WHEN 'mention' THEN p.mention_enabled WHEN 'system' THEN p.system_enabled WHEN 'calendar' THEN p.calendar_enabled WHEN 'notice' THEN p.notice_enabled ELSE false END THEN 'pending' ELSE 'suppressed' END FROM inbox_deliveries d JOIN push_preferences p ON p.company_id=d.company_id AND p.user_id=d.user_id WHERE d.id=$3 AND d.company_id=$2 AND d.user_id=$6 ON CONFLICT(inbox_delivery_id,subscription_id)DO NOTHING RETURNING status) SELECT count(*) FROM observed WHERE status='pending'";
/// Monotonic cursor advance plus scan stamp.
pub const SQL_FIELD_CURSOR_ADVANCE: &str = "UPDATE native_field_push_cursors SET cursor_at=$2,cursor_id=$3,scanned_at=$4 WHERE subscription_id=$1";
/// Claim one Field job with a 30s lease (bound by the caller).
pub const SQL_FIELD_CLAIM: &str = "UPDATE push_delivery_jobs SET lease_token=$1,lease_until=$2,attempts=attempts+1 WHERE id=(SELECT j.id FROM push_delivery_jobs j WHERE j.status='pending' AND j.next_attempt_at<=$3 AND (j.lease_until IS NULL OR j.lease_until<$3) AND erpx_field_push_job(j) ORDER BY j.next_attempt_at,j.id LIMIT 1 FOR UPDATE SKIP LOCKED) RETURNING id,attempts";
/// Lease ownership fence rechecked at settle time.
pub const SQL_FIELD_SETTLE_OWNED: &str = "SELECT subscription_id FROM push_delivery_jobs j WHERE id=$1 AND lease_token=$2 AND lease_until>=$3 AND status='pending' AND attempts=$4 AND erpx_field_push_job(j) FOR UPDATE";
/// Re-read live subscription/preference/inbox state for a claimed job.
pub const SQL_FIELD_DELIVERY: &str = "SELECT s.id,s.created_at,s.company_id,s.user_id,s.session_id,s.origin,s.sealed_subscription,s.inbox_path,p.enabled,p.work_enabled,p.mention_enabled,p.system_enabled,p.calendar_enabled,p.notice_enabled,p.quiet_start_minute,p.quiet_end_minute,d.delivered_at,d.read_at,d.archived_at,e.category FROM push_delivery_jobs j JOIN push_subscriptions s ON s.id=j.subscription_id AND s.company_id=j.company_id JOIN push_preferences p ON p.company_id=s.company_id AND p.user_id=s.user_id JOIN inbox_deliveries d ON d.id=j.inbox_delivery_id AND d.company_id=s.company_id AND d.user_id=s.user_id JOIN inbox_events e ON e.id=d.event_id AND e.company_id=d.company_id WHERE j.id=$1 AND j.lease_token=$2 AND j.status='pending' AND j.lease_until>=$3 AND erpx_field_push_job(j)";
/// Quiet-hours deferral returns the attempt; no quiet bound suppresses.
pub const SQL_FIELD_SUPPRESS: &str = "UPDATE push_delivery_jobs j SET status=CASE WHEN $4::bigint IS NULL THEN 'suppressed' ELSE 'pending' END,next_attempt_at=coalesce($4,next_attempt_at),attempts=CASE WHEN $4::bigint IS NULL THEN attempts ELSE greatest(0,attempts-1) END,lease_token=NULL,lease_until=NULL WHERE j.id=$1 AND j.lease_token=$2 AND j.lease_until>=$3 AND j.status='pending' AND erpx_field_push_job(j)";
/// Rotate scan order without advancing the delivery cursor.
pub const SQL_FIELD_VISITED: &str = "INSERT INTO native_field_push_cursors(subscription_id,scanned_at) SELECT id,$2 FROM push_subscriptions WHERE id=$1 ON CONFLICT(subscription_id)DO UPDATE SET scanned_at=excluded.scanned_at";
#[derive(Clone)]
pub struct FieldPushSubscription {
    pub id: String,
    pub created_at: i64,
    pub company: String,
    pub user: String,
    pub session: String,
    pub origin: String,
    pub sealed: String,
    pub inbox_path: String,
}
pub async fn subscriptions(
    c: &mut PgConnection,
) -> Result<Vec<FieldPushSubscription>, sqlx::Error> {
    let rows=sqlx::query(SQL_FIELD_SUBSCRIPTIONS).fetch_all(c).await?;
    rows.into_iter()
        .map(|r| {
            Ok(FieldPushSubscription {
                id: r.try_get("id")?,
                created_at: r.try_get("created_at")?,
                company: r.try_get("company_id")?,
                user: r.try_get("user_id")?,
                session: r.try_get("session_id")?,
                origin: r.try_get("origin")?,
                sealed: r.try_get("sealed_subscription")?,
                inbox_path: r.try_get("inbox_path")?,
            })
        })
        .collect()
}
/// Subscription lock serializes cursor admission across overlapping worker turns.
/// Existing inbox/subscription unique identity records both eligible and
/// suppressed observations. The cursor is diagnostic: it never excludes a late
/// commit with an earlier delivery timestamp. Pre-subscription history is excluded.
/// A snapshot made stale by a concurrent re-register admits nothing this turn
/// (queued 0) instead of aborting the caller's drain, matching the TS
/// per-subscription skip; the next turn re-reads the live identity.
pub async fn fanout(
    c: &mut PgConnection,
    s: &FieldPushSubscription,
    now: i64,
) -> Result<u64, sqlx::Error> {
    let current:bool=sqlx::query_scalar(SQL_FIELD_CURRENT).bind(&s.id).bind(&s.company).bind(&s.user).bind(&s.session).bind(&s.origin).bind(&s.sealed).bind(s.created_at).fetch_one(&mut *c).await?;
    if !current {
        return Ok(0);
    }
    sqlx::query(SQL_FIELD_CURSOR_ENSURE)
    .bind(&s.id)
    .execute(&mut *c)
    .await?;
    let (at,id):(i64,String)=sqlx::query_as(SQL_FIELD_CURSOR_LOCK).bind(&s.id).fetch_one(&mut *c).await?;
    let rows=sqlx::query(SQL_FIELD_NEW_DELIVERIES).bind(&s.company).bind(&s.user).bind(s.created_at).bind(&s.id).fetch_all(&mut *c).await?;
    sqlx::query("SELECT set_config('erpx.push_runtime','native-rust',true)")
        .execute(&mut *c)
        .await?;
    let mut queued = 0;
    for row in &rows {
        let delivery: String = row.try_get("id")?;
        let category: String = row.try_get("category")?;
        queued+=sqlx::query_scalar::<_, i64>(SQL_FIELD_QUEUE_DELIVERY).bind(format!("field-push-{}-{delivery}",s.id)).bind(&s.company).bind(delivery).bind(&s.id).bind(now).bind(&s.user).bind(category).fetch_one(&mut *c).await? as u64;
    }
    let next = rows
        .last()
        .map(|r| {
            Ok::<_, sqlx::Error>((
                r.try_get::<i64, _>("delivered_at")?,
                r.try_get::<String, _>("id")?,
            ))
        })
        .transpose()?
        .unwrap_or((at, id.clone()));
    let next = std::cmp::max(next, (at, id));
    sqlx::query(SQL_FIELD_CURSOR_ADVANCE).bind(&s.id).bind(next.0).bind(next.1).bind(now).execute(c).await?;
    Ok(queued)
}

/// Claim one native job. Expired leases recover without changing its stable tag.
/// Caller commits before delivery and uses an unpredictable, per-claim token.
pub async fn claim(
    c: &mut PgConnection,
    token: &str,
    now: i64,
) -> Result<Option<(String, i32)>, sqlx::Error> {
    sqlx::query("SELECT set_config('erpx.push_runtime','native-rust',true)")
        .execute(&mut *c)
        .await?;
    sqlx::query_as(SQL_FIELD_CLAIM)
        .bind(token).bind(now.saturating_add(30_000)).bind(now).fetch_optional(c).await
}

/// A lost/expired lease can never acknowledge a newer worker's attempt.
pub async fn settle(
    c: &mut PgConnection,
    id: &str,
    token: &str,
    now: i64,
    status: Option<u16>,
    attempts: u32,
) -> Result<bool, sqlx::Error> {
    use crate::domain::web_push::{PushRetry, retry};
    sqlx::query("SELECT set_config('erpx.push_runtime','native-rust',true)")
        .execute(&mut *c)
        .await?;
    let owned:Option<String>=sqlx::query_scalar(SQL_FIELD_SETTLE_OWNED).bind(id).bind(token).bind(now).bind(i64::from(attempts)).fetch_optional(&mut *c).await?;
    let Some(subscription) = owned else {
        return Ok(false);
    };
    if status.is_some_and(|s| (200..300).contains(&s)) {
        sqlx::query("UPDATE push_delivery_jobs SET status='sent',sent_at=$2,last_status=$3,lease_token=NULL,lease_until=NULL WHERE id=$1").bind(id).bind(now).bind(status.map(i32::from)).execute(c).await?;
    } else {
        match retry(attempts, status, now) {
            PushRetry::RemoveSubscription => {
                sqlx::query("DELETE FROM push_subscriptions WHERE id=$1")
                    .bind(subscription)
                    .execute(c)
                    .await?;
            }
            outcome => {
                let (state, next) = match outcome {
                    PushRetry::Dead => ("dead", now),
                    PushRetry::RetryAt(next) => ("pending", next),
                    _ => unreachable!(),
                };
                sqlx::query("UPDATE push_delivery_jobs SET status=$2,next_attempt_at=$3,last_status=$4,lease_token=NULL,lease_until=NULL WHERE id=$1").bind(id).bind(state).bind(next).bind(status.map(i32::from)).execute(c).await?;
            }
        }
    }
    Ok(true)
}

pub struct FieldPushDelivery {
    pub subscription: FieldPushSubscription,
    pub category: String,
    pub visible: bool,
    pub preferences: crate::domain::web_push::PushPreferences,
}
/// Re-read live preference and Inbox state after claiming; no preview/content is
/// returned to the provider. Company/user equality is required on every join.
pub async fn delivery(
    c: &mut PgConnection,
    id: &str,
    token: &str,
    now: i64,
) -> Result<Option<FieldPushDelivery>, sqlx::Error> {
    let row=sqlx::query(SQL_FIELD_DELIVERY).bind(id).bind(token).bind(now).fetch_optional(c).await?;
    row.map(|r| {
        Ok(FieldPushDelivery {
            subscription: FieldPushSubscription {
                id: r.try_get("id")?,
                created_at: r.try_get("created_at")?,
                company: r.try_get("company_id")?,
                user: r.try_get("user_id")?,
                session: r.try_get("session_id")?,
                origin: r.try_get("origin")?,
                sealed: r.try_get("sealed_subscription")?,
                inbox_path: r.try_get("inbox_path")?,
            },
            category: r.try_get("category")?,
            visible: r.try_get::<i64, _>("delivered_at")? >= r.try_get::<i64, _>("created_at")?
                && r.try_get::<Option<i64>, _>("read_at")?.is_none()
                && r.try_get::<Option<i64>, _>("archived_at")?.is_none(),
            preferences: crate::domain::web_push::PushPreferences {
                enabled: r.try_get("enabled")?,
                work: r.try_get("work_enabled")?,
                mention: r.try_get("mention_enabled")?,
                system: r.try_get("system_enabled")?,
                calendar: r.try_get("calendar_enabled")?,
                notice: r.try_get("notice_enabled")?,
                quiet_start: r
                    .try_get::<Option<i32>, _>("quiet_start_minute")?
                    .map(|v| v as u16),
                quiet_end: r
                    .try_get::<Option<i32>, _>("quiet_end_minute")?
                    .map(|v| v as u16),
            },
        })
    })
    .transpose()
}
/// Delay a quiet-hours claim without consuming an attempt; otherwise suppress a
/// currently ineligible job. Both actions retain the claimed lease identity.
pub async fn suppress(
    c: &mut PgConnection,
    id: &str,
    token: &str,
    now: i64,
    quiet_until: Option<i64>,
) -> Result<bool, sqlx::Error> {
    sqlx::query("SELECT set_config('erpx.push_runtime','native-rust',true)")
        .execute(&mut *c)
        .await?;
    Ok(sqlx::query(SQL_FIELD_SUPPRESS).bind(id).bind(token).bind(now).bind(quiet_until).execute(c).await?.rows_affected()==1)
}

/// Rotate inactive subscription checks without advancing their delivery cursor.
/// Otherwise 25 expired sessions can starve every later valid subscription.
pub async fn visited(c: &mut PgConnection, id: &str, now: i64) -> Result<(), sqlx::Error> {
    sqlx::query(SQL_FIELD_VISITED).bind(id).bind(now).execute(c).await?;
    Ok(())
}

#[cfg(test)]
mod statement_shape_tests {
    use super::*;

    #[test]
    fn subscriptions_sql_rotates_by_scanned_at() {
        assert!(SQL_FIELD_SUBSCRIPTIONS.contains("LEFT JOIN native_field_push_cursors n ON n.subscription_id=s.id"));
        assert!(SQL_FIELD_SUBSCRIPTIONS.contains("WHERE p.enabled ORDER BY coalesce(n.scanned_at,0),s.id LIMIT 25"));
    }

    #[test]
    fn fanout_sql_positive_field_fence_and_cursor() {
        assert!(SQL_FIELD_CURRENT.contains("company_id=$2 AND user_id=$3 AND session_id=$4 AND origin=$5 AND sealed_subscription=$6 AND created_at=$7 FOR UPDATE"));
        assert!(SQL_FIELD_CURSOR_ENSURE.contains("ON CONFLICT DO NOTHING"));
        assert!(SQL_FIELD_CURSOR_LOCK.contains("WHERE subscription_id=$1 FOR UPDATE"));
        assert!(SQL_FIELD_NEW_DELIVERIES.contains("AND erpx_field_push_source(e.source_type,e.source_id,e.company_id)"));
        assert!(!SQL_FIELD_NEW_DELIVERIES.contains("NOT erpx_field_push_source"));
        assert!(SQL_FIELD_NEW_DELIVERIES.contains("d.delivered_at>=$3"));
        assert!(SQL_FIELD_NEW_DELIVERIES.contains("NOT EXISTS(SELECT 1 FROM push_delivery_jobs j WHERE j.inbox_delivery_id=d.id AND j.subscription_id=$4)"));
        assert!(SQL_FIELD_NEW_DELIVERIES.ends_with("ORDER BY d.delivered_at,d.id LIMIT 50"));
        assert!(SQL_FIELD_QUEUE_DELIVERY.contains("ON CONFLICT(inbox_delivery_id,subscription_id)DO NOTHING RETURNING status"));
        assert!(SQL_FIELD_QUEUE_DELIVERY.contains("d.read_at IS NULL AND d.archived_at IS NULL AND p.enabled"));
        assert!(SQL_FIELD_QUEUE_DELIVERY.contains("CASE $7 WHEN 'work' THEN p.work_enabled WHEN 'mention' THEN p.mention_enabled WHEN 'system' THEN p.system_enabled WHEN 'calendar' THEN p.calendar_enabled WHEN 'notice' THEN p.notice_enabled ELSE false END THEN 'pending' ELSE 'suppressed' END"));
        assert!(SQL_FIELD_QUEUE_DELIVERY.contains("SELECT count(*) FROM observed WHERE status='pending'"));
        assert!(SQL_FIELD_CURSOR_ADVANCE.contains("SET cursor_at=$2,cursor_id=$3,scanned_at=$4 WHERE subscription_id=$1"));
    }

    #[test]
    fn claim_sql_positive_field_job_exact() {
        assert!(SQL_FIELD_CLAIM.contains("AND erpx_field_push_job(j)"));
        assert!(!SQL_FIELD_CLAIM.contains("NOT erpx_field_push_job"));
        assert!(SQL_FIELD_CLAIM.contains("attempts=attempts+1"));
        assert!(SQL_FIELD_CLAIM.contains("FOR UPDATE SKIP LOCKED"));
        assert!(SQL_FIELD_CLAIM.contains("j.status='pending'"));
        assert!(SQL_FIELD_CLAIM.contains("j.next_attempt_at<=$3 AND (j.lease_until IS NULL OR j.lease_until<$3)"));
    }

    #[test]
    fn settle_and_delivery_sql_positive_fence_exact() {
        assert!(SQL_FIELD_SETTLE_OWNED.contains("lease_token=$2 AND lease_until>=$3"));
        assert!(SQL_FIELD_SETTLE_OWNED.contains("status='pending' AND attempts=$4 AND erpx_field_push_job(j) FOR UPDATE"));
        assert!(!SQL_FIELD_SETTLE_OWNED.contains("NOT erpx_field_push_job"));
        assert!(SQL_FIELD_DELIVERY.contains("AND erpx_field_push_job(j)"));
        assert!(!SQL_FIELD_DELIVERY.contains("NOT erpx_field_push_job"));
        assert!(SQL_FIELD_DELIVERY.contains("s.company_id=j.company_id"));
        assert!(SQL_FIELD_DELIVERY.contains("p.company_id=s.company_id AND p.user_id=s.user_id"));
        assert!(SQL_FIELD_DELIVERY.contains("d.company_id=s.company_id AND d.user_id=s.user_id"));
        assert!(SQL_FIELD_DELIVERY.contains("e.company_id=d.company_id"));
    }

    #[test]
    fn suppress_and_visited_sql_exact() {
        assert!(SQL_FIELD_SUPPRESS.contains("CASE WHEN $4::bigint IS NULL THEN 'suppressed' ELSE 'pending' END"));
        assert!(SQL_FIELD_SUPPRESS.contains("attempts=CASE WHEN $4::bigint IS NULL THEN attempts ELSE greatest(0,attempts-1) END"));
        assert!(SQL_FIELD_SUPPRESS.contains("j.lease_token=$2 AND j.lease_until>=$3 AND j.status='pending' AND erpx_field_push_job(j)"));
        assert!(!SQL_FIELD_SUPPRESS.contains("NOT erpx_field_push_job"));
        assert!(SQL_FIELD_VISITED.contains("ON CONFLICT(subscription_id)DO UPDATE SET scanned_at=excluded.scanned_at"));
        assert!(!SQL_FIELD_VISITED.contains("cursor_at"));
    }

    /// A subscription re-registered after `subscriptions` read it (its sealed
    /// value rotates on every register) must admit nothing this turn without
    /// aborting the caller's whole drain, matching the TS per-subscription
    /// skip. Opt-in scratch DB via ERPX_FIELD_PUSH_QUEUE_TEST_DATABASE_URL;
    /// skipped when unset. Only `push_subscriptions` is touched on this path.
    #[tokio::test]
    async fn fanout_stale_snapshot_skips_without_aborting_turn() {
        let Ok(url) = std::env::var("ERPX_FIELD_PUSH_QUEUE_TEST_DATABASE_URL") else {
            return;
        };
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect(&url)
            .await
            .expect("scratch database connects");
        let mut c = pool.acquire().await.expect("scratch connection");
        sqlx::query("CREATE TABLE IF NOT EXISTS push_subscriptions(id text PRIMARY KEY,company_id text,user_id text,session_id text,origin text,sealed_subscription text,created_at bigint)")
            .execute(&mut *c)
            .await
            .expect("scratch schema");
        sqlx::query("DELETE FROM push_subscriptions WHERE id='stale-push-test'")
            .execute(&mut *c)
            .await
            .expect("clear stale row");
        sqlx::query("INSERT INTO push_subscriptions(id,company_id,user_id,session_id,origin,sealed_subscription,created_at)VALUES('stale-push-test','company','user','session','https://example.test','live-sealed',10)")
            .execute(&mut *c)
            .await
            .expect("insert live subscription");
        let stale = FieldPushSubscription {
            id: "stale-push-test".into(),
            created_at: 10,
            company: "company".into(),
            user: "user".into(),
            session: "session".into(),
            origin: "https://example.test".into(),
            sealed: "stale-sealed".into(),
            inbox_path: "/inbox".into(),
        };
        assert_eq!(fanout(&mut c, &stale, 100).await.expect("stale snapshot must skip, not abort"), 0);
        sqlx::query("DELETE FROM push_subscriptions WHERE id='stale-push-test'")
            .execute(&mut *c)
            .await
            .expect("clear stale row");
    }

    #[test]
    fn partition_is_disjoint_from_generic() {
        for sql in [
            SQL_FIELD_SUBSCRIPTIONS,
            SQL_FIELD_CURRENT,
            SQL_FIELD_CURSOR_ENSURE,
            SQL_FIELD_CURSOR_LOCK,
            SQL_FIELD_NEW_DELIVERIES,
            SQL_FIELD_QUEUE_DELIVERY,
            SQL_FIELD_CURSOR_ADVANCE,
            SQL_FIELD_CLAIM,
            SQL_FIELD_SETTLE_OWNED,
            SQL_FIELD_DELIVERY,
            SQL_FIELD_SUPPRESS,
            SQL_FIELD_VISITED,
        ] {
            assert!(!sql.contains("NOT erpx_field_push"), "field sql must not negate the fence: {sql}");
        }
    }
}
