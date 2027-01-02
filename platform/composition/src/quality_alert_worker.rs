//! Native scheduled Quality alert sweep. The Quality owner port owns the two
//! idempotent due-soon/overdue escalations; this loop is its composition caller.
use erpx_identity_access_server::public::SystemAccountClock;
use erpx_quality_server::public::quality_alerts::{
    QUALITY_ALERT_WARNING_WINDOW_MS, drain_quality_alerts, route_quality_alert_notifications_pooled,
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PoolLimits};
use erpx_platform_shared_server::public::{BusinessError, Clock};
use std::time::Duration;

/// One scheduled sweep of the caller's Holding database.
pub async fn run_once(write: &DatabasePool, now: i64) -> Result<(u64, u64), BusinessError> {
    let escalated =
        drain_quality_alerts(write.clone(), now, QUALITY_ALERT_WARNING_WINDOW_MS).await?;
    let production = std::env::var("NODE_ENV").ok().as_deref() == Some("production");
    let notified = route_quality_alert_notifications_pooled(write.clone(), now, production).await?;
    Ok((escalated.0, escalated.1 + notified))
}

#[cfg(any(feature = "private-field-api", test))]
async fn connect_pending(
    pools: &mut [Option<DatabasePool>],
    databases: &[crate::runtime_database::RuntimeDatabase],
    limits: PoolLimits,
) {
    for (pool, database) in pools.iter_mut().zip(databases) {
        if pool.is_none() {
            match database.connect(limits).await {
                Ok(connected) => *pool = Some(connected),
                Err(_) => eprintln!("QUALITY_ALERT_WORKER_UNAVAILABLE"),
            }
        }
    }
}

#[cfg(feature = "private-field-api")]
pub(crate) async fn run(
    databases: Vec<crate::runtime_database::RuntimeDatabase>,
    mut stop: tokio::sync::watch::Receiver<bool>,
) {
    if databases.is_empty() {
        return;
    }
    let limits = PoolLimits {
        max_connections: 2,
        acquire_timeout: Duration::from_secs(5),
    };
    let mut pools: Vec<Option<DatabasePool>> = (0..databases.len()).map(|_| None).collect();
    loop {
        if *stop.borrow() {
            return;
        }
        connect_pending(&mut pools, &databases, limits).await;
        let now = SystemAccountClock.now().get();
        for pool in pools.iter().flatten() {
            if run_once(pool, now).await.is_err() {
                eprintln!("QUALITY_ALERTS_UNAVAILABLE");
            }
        }
        tokio::select! {
            _ = stop.changed() => return,
            _ = tokio::time::sleep(Duration::from_secs(120)) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::DatabaseConfig;

    fn unavailable(database: &str) -> crate::runtime_database::RuntimeDatabase {
        crate::runtime_database::RuntimeDatabase::Durable {
            configuration: DatabaseConfig::from_url(&format!(
                "postgres://quality_app:pw@127.0.0.1:5432/{database}_other"
            ))
            .unwrap(),
            identity: (database.to_owned(), "quality_app".to_owned()),
        }
    }

    #[tokio::test]
    async fn connect_pending_isolates_failures_and_stays_retryable() {
        let databases = vec![
            unavailable("erpx_dev_quality_a"),
            unavailable("erpx_dev_quality_b"),
        ];
        let limits = PoolLimits {
            max_connections: 2,
            acquire_timeout: Duration::from_secs(5),
        };
        let mut pools: Vec<Option<DatabasePool>> = (0..databases.len()).map(|_| None).collect();
        connect_pending(&mut pools, &databases, limits).await;
        assert_eq!(pools.iter().filter(|pool| pool.is_some()).count(), 0);
        connect_pending(&mut pools, &databases, limits).await;
        assert_eq!(pools.iter().filter(|pool| pool.is_some()).count(), 0);
    }

    #[cfg(feature = "private-field-api")]
    #[tokio::test]
    async fn run_without_scope_returns_without_executing() {
        let (_tx, rx) = tokio::sync::watch::channel(false);
        run(vec![], rx).await;
    }
}
