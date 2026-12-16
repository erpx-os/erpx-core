//! Generic (non-Field) push queue: the mirror partition of
//! [`super::field_push_queue`]. Every statement negates the Field fence
//! (`NOT erpx_field_push_source` / `NOT erpx_field_push_job(j)`) so the two
//! workers can never claim each other's jobs, and fanout uses the legacy
//! `push_subscriptions.cursor_at/cursor_id` cursor exactly as the retired TS
//! `drainWebPush` did. Caller retains one transaction per step and commits
//! before any network send.
use sqlx::{PgConnection, Row};

/// Enabled subscriptions in legacy scan order (TS `web_push_fanout_subscriptions`).
pub const SQL_GENERIC_SUBSCRIPTIONS: &str = "SELECT s.id,s.company_id,s.user_id,s.session_id,s.origin,s.sealed_subscription,s.inbox_path,s.cursor_at,s.cursor_id,p.enabled,p.work_enabled,p.mention_enabled,p.system_enabled,p.calendar_enabled,p.notice_enabled,p.quiet_start_minute,p.quiet_end_minute FROM push_subscriptions s JOIN push_preferences p ON p.company_id=s.company_id AND p.user_id=s.user_id WHERE p.enabled ORDER BY s.scan_at,s.id LIMIT 25";
/// New non-Field deliveries after the legacy cursor (TS `web_push_new_deliveries`).
pub const SQL_GENERIC_NEW_DELIVERIES: &str = "SELECT d.id,d.delivered_at,e.category FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id WHERE d.company_id=$1 AND d.user_id=$2 AND NOT erpx_field_push_source(e.source_type,e.source_id,e.company_id) AND (d.delivered_at,d.id)>($3,$4) ORDER BY d.delivered_at,d.id LIMIT 50";
/// Queue one delivery; only still-unread/unarchived rows for this company/user
/// admit a job (TS `push_delivery_queue`).
pub const SQL_GENERIC_QUEUE_DELIVERY: &str = "INSERT INTO push_delivery_jobs(id,company_id,inbox_delivery_id,subscription_id,next_attempt_at,created_at) SELECT $1,$2,$3,$4,$5,$5 WHERE EXISTS(SELECT 1 FROM inbox_deliveries WHERE id=$6 AND company_id=$7 AND user_id=$8 AND read_at IS NULL AND archived_at IS NULL) ON CONFLICT(inbox_delivery_id,subscription_id) DO NOTHING";
/// Optimistic legacy cursor advance (TS `push_cursor_advance`).
pub const SQL_GENERIC_CURSOR_ADVANCE: &str = "UPDATE push_subscriptions SET scan_at=$1,cursor_at=$2,cursor_id=$3 WHERE id=$4 AND cursor_at=$5 AND cursor_id=$6";
/// Remove a subscription whose origin/session is no longer current (TS fanout).
pub const SQL_GENERIC_REMOVE_SUBSCRIPTION: &str = "DELETE FROM push_subscriptions WHERE id=$1";
/// Claim one non-Field job with a 30s lease (TS `push_delivery_lease` fence).
pub const SQL_GENERIC_CLAIM: &str = "UPDATE push_delivery_jobs SET lease_token=$1,lease_until=$2,attempts=attempts+1 WHERE id=(SELECT j.id FROM push_delivery_jobs j WHERE j.status='pending' AND j.next_attempt_at<=$3 AND (j.lease_until IS NULL OR j.lease_until<$3) AND NOT erpx_field_push_job(j) ORDER BY j.next_attempt_at,j.id LIMIT 1 FOR UPDATE SKIP LOCKED) RETURNING id,attempts";
/// Re-read live subscription/preference/inbox state for a claimed job.
pub const SQL_GENERIC_DELIVERY: &str = "SELECT s.id,s.company_id,s.user_id,s.session_id,s.origin,s.sealed_subscription,s.inbox_path,p.enabled,p.work_enabled,p.mention_enabled,p.system_enabled,p.calendar_enabled,p.notice_enabled,p.quiet_start_minute,p.quiet_end_minute,d.delivered_at,d.read_at,d.archived_at,e.category FROM push_delivery_jobs j JOIN push_subscriptions s ON s.id=j.subscription_id AND s.company_id=j.company_id JOIN push_preferences p ON p.company_id=s.company_id AND p.user_id=s.user_id JOIN inbox_deliveries d ON d.id=j.inbox_delivery_id AND d.company_id=s.company_id AND d.user_id=s.user_id JOIN inbox_events e ON e.id=d.event_id AND e.company_id=d.company_id WHERE j.id=$1 AND j.lease_token=$2 AND j.status='pending' AND j.lease_until>=$3 AND NOT erpx_field_push_job(j)";
/// Lease ownership fence rechecked at settle time.
pub const SQL_GENERIC_SETTLE_OWNED: &str = "SELECT subscription_id FROM push_delivery_jobs j WHERE id=$1 AND lease_token=$2 AND lease_until>=$3 AND status='pending' AND attempts=$4 AND NOT erpx_field_push_job(j) FOR UPDATE";
/// Quiet-hours deferral: back to pending without consuming the attempt (TS `push_delivery_defer`).
pub const SQL_GENERIC_DEFER_QUIET: &str = "UPDATE push_delivery_jobs j SET status='pending',next_attempt_at=$4,attempts=greatest(0,attempts-1),lease_token=NULL,lease_until=NULL WHERE j.id=$1 AND j.lease_token=$2 AND j.lease_until>=$3 AND j.status='pending' AND NOT erpx_field_push_job(j)";
/// Inactive claim is dead, never sent (TS `push_delivery_dead`).
pub const SQL_GENERIC_MARK_DEAD: &str = "UPDATE push_delivery_jobs j SET status='dead',lease_token=NULL,lease_until=NULL WHERE j.id=$1 AND j.lease_token=$2 AND j.lease_until>=$3 AND j.status='pending' AND NOT erpx_field_push_job(j)";

#[derive(Clone)]
pub struct GenericPushSubscription {
    pub id: String,
    pub company: String,
    pub user: String,
    pub session: String,
    pub origin: String,
    pub sealed: String,
    pub inbox_path: String,
    pub cursor_at: i64,
    pub cursor_id: String,
    pub preferences: crate::domain::web_push::PushPreferences,
}

fn preferences(r: &sqlx::postgres::PgRow) -> Result<crate::domain::web_push::PushPreferences, sqlx::Error> {
    Ok(crate::domain::web_push::PushPreferences {
        enabled: r.try_get("enabled")?,
        work: r.try_get("work_enabled")?,
        mention: r.try_get("mention_enabled")?,
        system: r.try_get("system_enabled")?,
        calendar: r.try_get("calendar_enabled")?,
        notice: r.try_get("notice_enabled")?,
        quiet_start: r.try_get::<Option<i32>, _>("quiet_start_minute")?.map(|v| v as u16),
        quiet_end: r.try_get::<Option<i32>, _>("quiet_end_minute")?.map(|v| v as u16),
    })
}

pub async fn subscriptions(
    c: &mut PgConnection,
) -> Result<Vec<GenericPushSubscription>, sqlx::Error> {
    let rows = sqlx::query(SQL_GENERIC_SUBSCRIPTIONS).fetch_all(c).await?;
    rows.into_iter()
        .map(|r| {
            Ok(GenericPushSubscription {
                id: r.try_get("id")?,
                company: r.try_get("company_id")?,
                user: r.try_get("user_id")?,
                session: r.try_get("session_id")?,
                origin: r.try_get("origin")?,
                sealed: r.try_get("sealed_subscription")?,
                inbox_path: r.try_get("inbox_path")?,
                cursor_at: r.try_get("cursor_at")?,
                cursor_id: r.try_get("cursor_id")?,
                preferences: preferences(&r)?,
            })
        })
        .collect()
}

/// Fan out after the subscription's legacy cursor: at most 50 deliveries,
/// category-disabled rows queue nothing, and the cursor advances past every
/// scanned row (queued or not) under the optimistic snapshot guard.
pub async fn fanout(
    c: &mut PgConnection,
    s: &GenericPushSubscription,
    now: i64,
) -> Result<u64, sqlx::Error> {
    let rows = sqlx::query(SQL_GENERIC_NEW_DELIVERIES)
        .bind(&s.company)
        .bind(&s.user)
        .bind(s.cursor_at)
        .bind(&s.cursor_id)
        .fetch_all(&mut *c)
        .await?;
    sqlx::query("SELECT set_config('erpx.push_runtime','native-rust',true)")
        .execute(&mut *c)
        .await?;
    let mut queued = 0u64;
    for row in &rows {
        let delivery: String = row.try_get("id")?;
        let category: String = row.try_get("category")?;
        if !s.preferences.permits(&category) {
            continue;
        }
        queued += sqlx::query(SQL_GENERIC_QUEUE_DELIVERY)
            .bind(format!("generic-push-{}-{delivery}", s.id))
            .bind(&s.company)
            .bind(&delivery)
            .bind(&s.id)
            .bind(now)
            .bind(&delivery)
            .bind(&s.company)
            .bind(&s.user)
            .execute(&mut *c)
            .await?
            .rows_affected();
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
        .unwrap_or((s.cursor_at, s.cursor_id.clone()));
    sqlx::query(SQL_GENERIC_CURSOR_ADVANCE)
        .bind(now)
        .bind(next.0)
        .bind(next.1)
        .bind(&s.id)
        .bind(s.cursor_at)
        .bind(&s.cursor_id)
        .execute(c)
        .await?;
    Ok(queued)
}

/// Delete a subscription the worker no longer admits (origin/session-invalid).
pub async fn remove_subscription(c: &mut PgConnection, id: &str) -> Result<(), sqlx::Error> {
    sqlx::query(SQL_GENERIC_REMOVE_SUBSCRIPTION)
        .bind(id)
        .execute(c)
        .await?;
    Ok(())
}

/// Claim one non-Field job. Expired leases recover without changing identity.
pub async fn claim(
    c: &mut PgConnection,
    token: &str,
    now: i64,
) -> Result<Option<(String, i32)>, sqlx::Error> {
    sqlx::query("SELECT set_config('erpx.push_runtime','native-rust',true)")
        .execute(&mut *c)
        .await?;
    sqlx::query_as(SQL_GENERIC_CLAIM)
        .bind(token)
        .bind(now.saturating_add(30_000))
        .bind(now)
        .fetch_optional(c)
        .await
}

/// A lost/expired lease can never acknowledge a newer worker's attempt.
/// 2xx settles `sent`; 404/410 removes the subscription; `attempts>=5` or a
/// non-429 4xx is dead; anything else retries with capped exponential backoff.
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
    let owned: Option<String> = sqlx::query_scalar(SQL_GENERIC_SETTLE_OWNED)
        .bind(id)
        .bind(token)
        .bind(now)
        .bind(i64::from(attempts))
        .fetch_optional(&mut *c)
        .await?;
    let Some(subscription) = owned else {
        return Ok(false);
    };
    if status.is_some_and(|s| (200..300).contains(&s)) {
        sqlx::query("UPDATE push_delivery_jobs SET status='sent',sent_at=$2,last_status=$3,lease_token=NULL,lease_until=NULL WHERE id=$1")
            .bind(id)
            .bind(now)
            .bind(status.map(i32::from))
            .execute(c)
            .await?;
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
                sqlx::query("UPDATE push_delivery_jobs SET status=$2,next_attempt_at=$3,last_status=$4,lease_token=NULL,lease_until=NULL WHERE id=$1")
                    .bind(id)
                    .bind(state)
                    .bind(next)
                    .bind(status.map(i32::from))
                    .execute(c)
                    .await?;
            }
        }
    }
    Ok(true)
}

pub struct GenericPushDelivery {
    pub subscription: GenericPushSubscription,
    pub category: String,
    pub visible: bool,
    pub preferences: crate::domain::web_push::PushPreferences,
}

/// Re-read live preference and Inbox state after claiming; no preview or
/// content is returned to the provider. Company/user equality is required
/// on every join. `visible` is the unread/unarchived test; exclusion of
/// pre-subscription history comes from the legacy cursor, not `created_at`.
pub async fn delivery(
    c: &mut PgConnection,
    id: &str,
    token: &str,
    now: i64,
) -> Result<Option<GenericPushDelivery>, sqlx::Error> {
    let row = sqlx::query(SQL_GENERIC_DELIVERY)
        .bind(id)
        .bind(token)
        .bind(now)
        .fetch_optional(c)
        .await?;
    row.map(|r| {
        let prefs = preferences(&r)?;
        Ok(GenericPushDelivery {
            subscription: GenericPushSubscription {
                id: r.try_get("id")?,
                company: r.try_get("company_id")?,
                user: r.try_get("user_id")?,
                session: r.try_get("session_id")?,
                origin: r.try_get("origin")?,
                sealed: r.try_get("sealed_subscription")?,
                inbox_path: r.try_get("inbox_path")?,
                cursor_at: 0,
                cursor_id: String::new(),
                preferences: prefs,
            },
            category: r.try_get("category")?,
            visible: r.try_get::<Option<i64>, _>("read_at")?.is_none()
                && r.try_get::<Option<i64>, _>("archived_at")?.is_none(),
            preferences: prefs,
        })
    })
    .transpose()
}

/// Quiet-hours deferral retains the job as pending and returns the attempt.
pub async fn defer_quiet(
    c: &mut PgConnection,
    id: &str,
    token: &str,
    now: i64,
    quiet_until: i64,
) -> Result<bool, sqlx::Error> {
    sqlx::query("SELECT set_config('erpx.push_runtime','native-rust',true)")
        .execute(&mut *c)
        .await?;
    Ok(sqlx::query(SQL_GENERIC_DEFER_QUIET)
        .bind(id)
        .bind(token)
        .bind(now)
        .bind(quiet_until)
        .execute(c)
        .await?
        .rows_affected()
        == 1)
}

/// Mark a claimed but currently inactive job dead (TS `deadDelivery`).
pub async fn mark_dead(
    c: &mut PgConnection,
    id: &str,
    token: &str,
    now: i64,
) -> Result<bool, sqlx::Error> {
    sqlx::query("SELECT set_config('erpx.push_runtime','native-rust',true)")
        .execute(&mut *c)
        .await?;
    Ok(sqlx::query(SQL_GENERIC_MARK_DEAD)
        .bind(id)
        .bind(token)
        .bind(now)
        .execute(c)
        .await?
        .rows_affected()
        == 1)
}

#[cfg(test)]
mod statement_shape_tests {
    use super::*;

    #[test]
    fn fanout_sql_negates_field_source_exact() {
        assert!(
            SQL_GENERIC_NEW_DELIVERIES.contains(
                "NOT erpx_field_push_source(e.source_type,e.source_id,e.company_id)"
            )
        );
        assert!(!SQL_GENERIC_NEW_DELIVERIES.contains("AND erpx_field_push_source"));
        assert!(SQL_GENERIC_NEW_DELIVERIES.contains("(d.delivered_at,d.id)>($3,$4)"));
        assert!(SQL_GENERIC_NEW_DELIVERIES.ends_with("LIMIT 50"));
        assert!(
            SQL_GENERIC_QUEUE_DELIVERY.contains("ON CONFLICT(inbox_delivery_id,subscription_id) DO NOTHING")
        );
        assert!(SQL_GENERIC_QUEUE_DELIVERY.contains("read_at IS NULL AND archived_at IS NULL"));
        assert!(SQL_GENERIC_CURSOR_ADVANCE.contains("scan_at=$1,cursor_at=$2,cursor_id=$3"));
        assert!(SQL_GENERIC_CURSOR_ADVANCE.contains("WHERE id=$4 AND cursor_at=$5 AND cursor_id=$6"));
        assert!(SQL_GENERIC_SUBSCRIPTIONS.contains("ORDER BY s.scan_at,s.id LIMIT 25"));
    }

    #[test]
    fn claim_sql_negates_field_job_exact() {
        assert!(SQL_GENERIC_CLAIM.contains("NOT erpx_field_push_job(j)"));
        assert!(!SQL_GENERIC_CLAIM.contains("AND erpx_field_push_job(j)"));
        assert!(SQL_GENERIC_CLAIM.contains("attempts=attempts+1"));
        assert!(SQL_GENERIC_CLAIM.contains("FOR UPDATE SKIP LOCKED"));
        assert!(SQL_GENERIC_CLAIM.contains("j.status='pending'"));
    }

    #[test]
    fn settle_sql_negates_field_job_exact() {
        assert!(SQL_GENERIC_SETTLE_OWNED.contains("NOT erpx_field_push_job(j)"));
        assert!(!SQL_GENERIC_SETTLE_OWNED.contains("AND erpx_field_push_job(j)"));
        assert!(SQL_GENERIC_SETTLE_OWNED.contains("lease_token=$2 AND lease_until>=$3"));
        assert!(SQL_GENERIC_SETTLE_OWNED.contains("status='pending' AND attempts=$4"));
        assert!(SQL_GENERIC_DEFER_QUIET.contains("NOT erpx_field_push_job(j)"));
        assert!(SQL_GENERIC_DEFER_QUIET.contains("greatest(0,attempts-1)"));
        assert!(SQL_GENERIC_MARK_DEAD.contains("NOT erpx_field_push_job(j)"));
        assert!(SQL_GENERIC_MARK_DEAD.contains("status='dead'"));
        assert!(SQL_GENERIC_DELIVERY.contains("NOT erpx_field_push_job(j)"));
        assert!(!SQL_GENERIC_DELIVERY.contains("AND erpx_field_push_job(j)"));
    }
}
