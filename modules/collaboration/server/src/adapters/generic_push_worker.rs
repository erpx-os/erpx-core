//! Generic push composition inside Collaboration: IAM owns session
//! decisions, this crate owns the non-Field queue, and the provider sees
//! only a stable tag/Inbox path. Mirrors the Field worker mount shape
//! (target + `run_once`) so composition can mount it for every holding;
//! the queue fence keeps it off Field-owned jobs. An absent provider
//! leaves cursors and pending jobs untouched (jobs retained).
use erpx_platform_shared_server::public::Clock;
use sqlx::PgPool;

#[cfg(feature = "push-provider")]
use crate::adapters::web_push_provider::NativePushProvider;
#[cfg(feature = "push-provider")]
use ring::rand::{SecureRandom, SystemRandom};

pub struct GenericPushTarget {
    pub control: PgPool,
    pub holding: PgPool,
    pub audience: String,
    pub origin: String,
    pub environment: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GenericPushTurn {
    Disabled,
    Enabled,
}

/// Supervisor-mountable worker handle over one holding target.
pub struct GenericPushWorker {
    pub target: GenericPushTarget,
}

impl GenericPushWorker {
    pub fn new(target: GenericPushTarget) -> Self {
        Self { target }
    }

    #[cfg(feature = "push-provider")]
    pub async fn run_once(
        &self,
        provider: Option<&NativePushProvider>,
        clock: &(dyn Clock + Send + Sync),
    ) -> Result<GenericPushTurn, sqlx::Error> {
        run_once(&self.target, provider, clock).await
    }

    #[cfg(not(feature = "push-provider"))]
    pub async fn run_once(
        &self,
        clock: &(dyn Clock + Send + Sync),
    ) -> Result<GenericPushTurn, sqlx::Error> {
        run_once(&self.target, clock).await
    }
}

#[cfg(feature = "push-provider")]
async fn current(
    target: &GenericPushTarget,
    c: &mut sqlx::PgConnection,
    s: &crate::adapters::generic_push_queue::GenericPushSubscription,
    now: i64,
) -> Result<bool, sqlx::Error> {
    if s.origin != target.origin {
        return Ok(false);
    }
    let mut control = target.control.begin().await?;
    let valid = erpx_identity_access_server::public::push_session::current_account(
        &mut control,
        &s.session,
        &s.user,
        &target.audience,
        &target.environment,
        now,
    )
    .await?;
    control.commit().await?;
    Ok(valid
        && erpx_identity_access_server::public::push_session::current_company(
            c,
            &s.session,
            &s.user,
            &s.company,
            now,
        )
        .await?)
}

#[cfg(feature = "push-provider")]
fn lease_token() -> String {
    let mut bytes = [0u8; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .expect("system random source available");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// One generic drain turn: fan out at most 25 subscriptions, then lease at
/// most 25 non-Field jobs. Origin/session-invalid subscriptions are removed
/// during fanout; inactive claims go dead; quiet-hours claims defer without
/// consuming an attempt.
#[cfg(feature = "push-provider")]
pub async fn run_once(
    target: &GenericPushTarget,
    provider: Option<&NativePushProvider>,
    clock: &(dyn Clock + Send + Sync),
) -> Result<GenericPushTurn, sqlx::Error> {
    use crate::adapters::generic_push_queue as queue;
    let Some(provider) = provider else {
        return Ok(GenericPushTurn::Disabled);
    };
    let mut tx = target.holding.begin().await?;
    let subscriptions = queue::subscriptions(&mut tx).await?;
    tx.commit().await?;
    for s in subscriptions {
        let now = clock.now().get();
        let mut tx = target.holding.begin().await?;
        if current(target, &mut tx, &s, now).await? {
            queue::fanout(&mut tx, &s, now).await?;
        } else {
            queue::remove_subscription(&mut tx, &s.id).await?;
        }
        tx.commit().await?;
    }
    for _ in 0..25 {
        let now = clock.now().get();
        let token = lease_token();
        let mut tx = target.holding.begin().await?;
        let claimed = queue::claim(&mut tx, &token, now).await?;
        tx.commit().await?;
        let Some((id, attempts)) = claimed else { break };
        let mut tx = target.holding.begin().await?;
        let row = queue::delivery(&mut tx, &id, &token, now).await?;
        let Some(row) = row else {
            tx.commit().await?;
            continue;
        };
        let s = &row.subscription;
        let valid = row.visible
            && row.preferences.permits(&row.category)
            && s.inbox_path.starts_with('/')
            && !s.inbox_path.starts_with("//")
            && !s.inbox_path.contains('\\')
            && s.inbox_path.len() <= 2048
            && !s.inbox_path.chars().any(char::is_control)
            && current(target, &mut tx, s, now).await?;
        if !valid {
            queue::mark_dead(&mut tx, &id, &token, now).await?;
            tx.commit().await?;
            continue;
        }
        let delay = row.preferences.quiet_delay(now);
        if delay > 0 {
            queue::defer_quiet(&mut tx, &id, &token, now, now.saturating_add(delay)).await?;
            tx.commit().await?;
            continue;
        }
        let payload = serde_json::to_vec(&serde_json::json!({"tag":id,"path":s.inbox_path}))
            .expect("fixed JSON strings");
        let request = provider.prepare(&s.sealed, &payload, now);
        tx.commit().await?;
        // TS parity: an open/prepare failure throws without a statusCode,
        // so the drain retries with backoff (status null) instead of dying.
        let status = match request {
            Ok(request) => provider.send(request).await.ok(),
            Err(_) => None,
        };
        // Sampled after network I/O so an expired lease cannot be
        // acknowledged merely because the worker began sending before expiry.
        let finished = clock.now().get();
        let mut tx = target.holding.begin().await?;
        queue::settle(&mut tx, &id, &token, finished, status, attempts as u32).await?;
        tx.commit().await?;
    }
    Ok(GenericPushTurn::Enabled)
}

/// Without the `push-provider` feature no sender can be configured, so the
/// turn is always the disabled no-op and queued work is retained.
#[cfg(not(feature = "push-provider"))]
pub async fn run_once(
    target: &GenericPushTarget,
    clock: &(dyn Clock + Send + Sync),
) -> Result<GenericPushTurn, sqlx::Error> {
    let _ = (target, clock);
    Ok(GenericPushTurn::Disabled)
}

/// Partial/invalid provider configuration is an explicit startup error.
/// Completely absent configuration disables this channel without consuming
/// queued work. Env: `ERPX_PUSH_VAPID_PUBLIC_KEY`, `ERPX_PUSH_VAPID_PRIVATE_KEY`,
/// `ERPX_PUSH_VAPID_SUBJECT`, `ERPX_PUSH_DATA_KEY`.
#[cfg(feature = "push-provider")]
pub fn configured_provider() -> Result<Option<NativePushProvider>, &'static str> {
    let names = [
        "ERPX_PUSH_VAPID_PUBLIC_KEY",
        "ERPX_PUSH_VAPID_PRIVATE_KEY",
        "ERPX_PUSH_VAPID_SUBJECT",
        "ERPX_PUSH_DATA_KEY",
    ];
    let values = names.map(|name| std::env::var(name).ok());
    if values.iter().all(Option::is_none) {
        return Ok(None);
    }
    let [Some(public), Some(private), Some(subject), Some(data)] = values else {
        return Err("GENERIC_PUSH_CONFIGURATION_INVALID");
    };
    NativePushProvider::new(&public, &private, &subject, &data)
        .map(Some)
        .map_err(|_| "GENERIC_PUSH_CONFIGURATION_INVALID")
}

#[cfg(test)]
mod disabled_tests {
    use super::*;
    use erpx_platform_shared_server::public::TimestampMillis;

    struct FixedClock;
    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(1_700_000_000_000)
        }
    }

    fn unreachable_target() -> GenericPushTarget {
        // Lazy pools never connect; a disabled turn must not touch them.
        let url = "postgres://127.0.0.1:1/erpx_generic_push_pair";
        let pool = || {
            sqlx::postgres::PgPoolOptions::new()
                .connect_lazy(url)
                .expect("lazy pool construction")
        };
        GenericPushTarget {
            control: pool(),
            holding: pool(),
            audience: "holding:test:test".into(),
            origin: "https://example.invalid".into(),
            environment: "test".into(),
        }
    }

    #[tokio::test]
    async fn disabled_without_provider_retains_jobs() {
        let worker = GenericPushWorker::new(unreachable_target());
        #[cfg(feature = "push-provider")]
        let turn = worker.run_once(None, &FixedClock).await.unwrap();
        #[cfg(not(feature = "push-provider"))]
        let turn = worker.run_once(&FixedClock).await.unwrap();
        assert_eq!(turn, GenericPushTurn::Disabled);
    }
}
