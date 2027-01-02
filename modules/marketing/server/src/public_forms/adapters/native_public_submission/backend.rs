//! Owner-local backend assembly for the native public-submission router.
//!
//! Composition supplies registered Holdings and one `DatabasePool` per
//! Holding behind [`MarketingPublicConfig`] (the
//! `ERPX_NATIVE_MARKETING_PUBLIC_CONFIG` document: host derived from each
//! Holding `origin`, plus `holdingSlug`); this module binds the existing
//! pool-backed [`PgBackend`] over [`submit_on_connection`](super::postgres::submit_on_connection)
//! per Holding and delegates route validation to [`router`](super::http::router).
//! The default [`UnmountedMarketingPublicConfig`] yields no Holdings, so the
//! route stays unmounted (fail closed) until composition registers real
//! targets. A present-but-incomplete configuration errors instead of
//! silently dropping a Holding. The purchase witness stays composition-owned
//! around `submit_on_connection`; see [`PgBackend`](super::postgres::PgBackend).
use super::http::{self, Backend, Target};
use super::postgres::PgBackend;
use erpx_platform_runtime_server::public::http_support::Router;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use std::collections::BTreeSet;
use std::sync::Arc;

/// One registered Holding target for the public-submission router.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublicHolding {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

/// Configuration port supplied by composition. Implementations map each
/// registered Holding to its own pool; a Holding is never served from
/// another Holding's pool.
pub trait MarketingPublicConfig: Send + Sync {
    fn holdings(&self) -> Vec<PublicHolding>;
    fn pool_for(&self, host: &str, holding_slug: &str) -> Option<DatabasePool>;
}

/// Fail-closed default: no Holdings, no pools. `router_from_config` over
/// this value returns `Ok(None)` so composition leaves the route unmounted.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnmountedMarketingPublicConfig;

impl MarketingPublicConfig for UnmountedMarketingPublicConfig {
    fn holdings(&self) -> Vec<PublicHolding> {
        Vec::new()
    }

    fn pool_for(&self, _host: &str, _holding_slug: &str) -> Option<DatabasePool> {
        None
    }
}

/// In-memory configuration over explicit `(holding, pool)` entries.
#[derive(Clone)]
pub struct StaticMarketingPublicConfig {
    entries: Vec<(PublicHolding, DatabasePool)>,
}

impl StaticMarketingPublicConfig {
    pub fn new(entries: Vec<(PublicHolding, DatabasePool)>) -> Self {
        Self { entries }
    }
}

impl MarketingPublicConfig for StaticMarketingPublicConfig {
    fn holdings(&self) -> Vec<PublicHolding> {
        self.entries
            .iter()
            .map(|(holding, _)| holding.clone())
            .collect()
    }

    fn pool_for(&self, host: &str, holding_slug: &str) -> Option<DatabasePool> {
        self.entries
            .iter()
            .find(|(holding, _)| holding.host == host && holding.holding_slug == holding_slug)
            .map(|(_, pool)| pool.clone())
    }
}

fn validate_holding(holding: &PublicHolding) -> Result<(), BusinessError> {
    if holding.host.is_empty()
        || !http::valid_slug(&holding.holding_slug)
        || !holding.origin.starts_with("https://")
    {
        return Err(http::configuration_invalid());
    }
    Ok(())
}

/// Validated public-submission backend: one owner backend per Holding.
pub struct PublicSubmissionBackend {
    targets: Vec<Target>,
}

impl PublicSubmissionBackend {
    /// Build over injected backends (validation shared with the Pg path).
    pub fn with_backends(
        entries: Vec<(PublicHolding, Arc<dyn Backend>)>,
    ) -> Result<Self, BusinessError> {
        if entries.is_empty() {
            return Err(http::configuration_invalid());
        }
        let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
        let mut targets = Vec::with_capacity(entries.len());
        for (holding, backend) in entries {
            validate_holding(&holding)?;
            if !seen.insert((holding.host.clone(), holding.holding_slug.clone())) {
                return Err(http::configuration_invalid());
            }
            targets.push(Target {
                host: holding.host,
                holding_slug: holding.holding_slug,
                origin: holding.origin,
                backend,
            });
        }
        Ok(Self { targets })
    }

    /// Build the Pg-backed backend from a configuration port. Empty
    /// configuration or a Holding without a pool fails closed.
    pub fn from_config(config: &dyn MarketingPublicConfig) -> Result<Self, BusinessError> {
        let holdings = config.holdings();
        if holdings.is_empty() {
            return Err(http::configuration_invalid());
        }
        let mut entries = Vec::with_capacity(holdings.len());
        for holding in holdings {
            validate_holding(&holding)?;
            let pool = config
                .pool_for(&holding.host, &holding.holding_slug)
                .ok_or_else(http::configuration_invalid)?;
            entries.push((holding, Arc::new(PgBackend::new(pool)) as Arc<dyn Backend>));
        }
        Self::with_backends(entries)
    }

    /// Owner-local router over the bound backends.
    pub fn router(&self) -> Result<Router, BusinessError> {
        http::router(
            self.targets
                .iter()
                .map(|target| Target {
                    host: target.host.clone(),
                    holding_slug: target.holding_slug.clone(),
                    origin: target.origin.clone(),
                    backend: Arc::clone(&target.backend),
                })
                .collect(),
        )
    }

    /// Fail-closed router whose backends always answer 503.
    pub fn router_unmounted(&self) -> Result<Router, BusinessError> {
        http::router_unmounted(
            self.targets
                .iter()
                .map(|target| {
                    (
                        target.host.clone(),
                        target.holding_slug.clone(),
                        target.origin.clone(),
                    )
                })
                .collect(),
        )
    }
}

/// Router from a configuration port: `Ok(None)` when no Holding is
/// registered (route stays unmounted); `Err` when registration is present
/// but incomplete or invalid.
pub fn router_from_config(
    config: &dyn MarketingPublicConfig,
) -> Result<Option<Router>, BusinessError> {
    if config.holdings().is_empty() {
        return Ok(None);
    }
    PublicSubmissionBackend::from_config(config).and_then(|backend| backend.router().map(Some))
}

/// Router with one Pg pool per registered Holding (sibling-router parity).
pub fn router_for_holdings(
    entries: Vec<(PublicHolding, DatabasePool)>,
) -> Result<Router, BusinessError> {
    PublicSubmissionBackend::from_config(&StaticMarketingPublicConfig::new(entries))?.router()
}

#[cfg(test)]
mod tests {
    use super::super::http::UnmountedBackend;
    use super::*;
    use erpx_platform_shared_server::public::FailureKind;
    use std::future::Future;

    fn holding() -> PublicHolding {
        PublicHolding {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
        }
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        use std::task::{Context, Poll, Waker};
        let mut future = Box::pin(future);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    struct PoollessConfig {
        holdings: Vec<PublicHolding>,
    }

    impl MarketingPublicConfig for PoollessConfig {
        fn holdings(&self) -> Vec<PublicHolding> {
            self.holdings.clone()
        }

        fn pool_for(&self, _host: &str, _holding_slug: &str) -> Option<DatabasePool> {
            None
        }
    }

    #[test]
    fn unmounted_default_stays_unmounted_and_fails_closed() {
        let config = UnmountedMarketingPublicConfig;
        assert!(config.holdings().is_empty());
        assert!(config.pool_for("acme.example.test", "acme").is_none());
        assert!(router_from_config(&config).unwrap().is_none());
        assert_eq!(
            PublicSubmissionBackend::from_config(&config)
                .err()
                .map(|error| error.code),
            Some("MARKETING_PUBLIC_SUBMISSION_CONFIG_INVALID")
        );
        let empty_static = StaticMarketingPublicConfig::new(Vec::new());
        assert!(router_from_config(&empty_static).unwrap().is_none());
        assert!(empty_static.pool_for("acme.example.test", "acme").is_none());
    }

    #[test]
    fn missing_pool_for_registered_holding_is_an_error() {
        let config = PoollessConfig {
            holdings: vec![holding()],
        };
        assert_eq!(
            router_from_config(&config).err().map(|error| error.code),
            Some("MARKETING_PUBLIC_SUBMISSION_CONFIG_INVALID")
        );
        assert!(router_for_holdings(Vec::new()).is_err());
    }

    #[test]
    fn with_backends_validates_and_builds_router() {
        let backend: Arc<dyn Backend> = Arc::new(UnmountedBackend);
        let built = PublicSubmissionBackend::with_backends(vec![(holding(), backend.clone())]);
        assert!(built.is_ok());
        assert!(built.unwrap().router().is_ok());

        let code = |entries: Vec<(PublicHolding, Arc<dyn Backend>)>| {
            PublicSubmissionBackend::with_backends(entries)
                .err()
                .map(|error| error.code)
        };
        assert_eq!(
            code(Vec::new()),
            Some("MARKETING_PUBLIC_SUBMISSION_CONFIG_INVALID")
        );
        assert_eq!(
            code(vec![
                (holding(), backend.clone()),
                (holding(), backend.clone())
            ]),
            Some("MARKETING_PUBLIC_SUBMISSION_CONFIG_INVALID")
        );
        let mut empty_host = holding();
        empty_host.host = String::new();
        assert_eq!(
            code(vec![(empty_host, backend.clone())]),
            Some("MARKETING_PUBLIC_SUBMISSION_CONFIG_INVALID")
        );
        for slug in ["", "Acme", "acme/x", "acme x"] {
            let mut bad = holding();
            bad.holding_slug = slug.into();
            assert_eq!(
                code(vec![(bad, backend.clone())]),
                Some("MARKETING_PUBLIC_SUBMISSION_CONFIG_INVALID"),
                "slug {slug:?}"
            );
        }
        let mut oversized = holding();
        oversized.holding_slug = "a".repeat(129);
        assert_eq!(
            code(vec![(oversized, backend.clone())]),
            Some("MARKETING_PUBLIC_SUBMISSION_CONFIG_INVALID")
        );
        for origin in ["", "http://acme.example.test", "acme.example.test"] {
            let mut bad = holding();
            bad.origin = origin.into();
            assert_eq!(
                code(vec![(bad, backend.clone())]),
                Some("MARKETING_PUBLIC_SUBMISSION_CONFIG_INVALID"),
                "origin {origin:?}"
            );
        }
    }

    #[test]
    fn unmounted_backend_fails_closed_with_503() {
        let body = super::super::domain::Body {
            contact_name: "Test guest".into(),
            contact_detail: "guest@example.invalid".into(),
            brief: "Room inquiry".into(),
            consent_accepted: true,
            source: "hotel site".into(),
            campaign_id: None,
            form_version: Some(2),
        };
        let error = block_on(UnmountedBackend.submit(http::SubmissionRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            form_id: "form-1",
            key: "public-key-123456",
            ip: "local",
            versioned: true,
            body: &body,
            now_ms: 0,
        }))
        .unwrap_err();
        assert_eq!(error.code, "MARKETING_PUBLIC_SUBMISSION_UNAVAILABLE");
        assert!(matches!(error.kind, FailureKind::Unavailable));
    }
}
