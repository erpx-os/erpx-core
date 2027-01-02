//! Self-contained L05 Billing composition slice for the R3 native reads.
//!
//! The target read is owner-local SQL in the Billing crate; this module only
//! binds the two exact registered Platform hosts and the Control pool. The
//! forecast read reuses the existing `BillingService`/`BillingBackend`
//! authority through a lazily resolved backend factory registered by the
//! already assembled Billing backend, so no owner SQL or session policy is
//! duplicated here. Lead integration line:
//!
//! `router = crate::billing_forecast::mount(router, config, pools)?;`

use crate::private_development_api::DevelopmentApiConfiguration;
use axum::Router;
use erpx_billing_server::public::forecast_http::{
    BillingForecastHttpBackend, BillingForecastHttpFuture, BillingForecastHttpRequest,
    BillingForecastHttpResponse, BillingForecastHttpTarget, billing_forecast_router,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, HoldingId};
use std::{collections::BTreeSet, sync::Arc};

/// Exact registered Platform surfaces for the target read. The owner router
/// refuses every other Host with `404 NOT_FOUND`.
pub const TARGET_HOSTS: [&str; 2] = [
    "admin.jesadakorn.com",
    "erpx-internal.jesadakorn.com",
];

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BILLING_FORECAST_BACKEND_UNAVAILABLE",
        "The native Billing forecast backend is unavailable.",
    )
}

fn target_hosts() -> Vec<String> {
    TARGET_HOSTS.iter().map(|host| (*host).to_owned()).collect()
}

#[derive(Clone, Debug)]
struct ForecastSpec {
    host: String,
    holding_slug: String,
    company_id: String,
    holding_id: HoldingId,
    origin: String,
}

#[derive(Clone, Debug)]
struct UsageHoldingSpec {
    host: String,
    holding_slug: String,
    holding_id: HoldingId,
    holding_name: String,
}

fn usage_holding_specs(config: &DevelopmentApiConfiguration) -> Vec<UsageHoldingSpec> {
    config
        .holdings
        .iter()
        .map(|holding| UsageHoldingSpec {
            host: holding.host.clone(),
            holding_slug: holding.registration.slug.clone(),
            holding_id: holding.registration.holding_id.clone(),
            holding_name: holding.registration.slug.clone(),
        })
        .collect()
}

fn split_pools(
    pools: &[DatabasePool],
) -> Result<(&DatabasePool, &[DatabasePool]), &'static str> {
    pools
        .split_first()
        .ok_or("PRIVATE_API_BILLING_R3_CONTROL_POOL_REQUIRED")
}

fn usage_platform_bindings(
    specs: &[UsageHoldingSpec],
) -> Vec<erpx_commercial_server::public::usage_report::UsageBinding> {
    specs
        .iter()
        .filter(|spec| spec.holding_id.as_str() != "h003")
        .map(|spec| erpx_commercial_server::public::usage_report::UsageBinding {
            id: spec.holding_id.as_str().to_owned(),
            slug: spec.holding_slug.clone(),
            display_name: spec.holding_name.clone(),
        })
        .collect()
}

fn usage_holding_targets(
    specs: &[UsageHoldingSpec],
    control: &DatabasePool,
    holding_pools: &[DatabasePool],
) -> Result<
    Vec<erpx_commercial_server::public::usage_report::UsageHoldingTarget>,
    &'static str,
> {
    if holding_pools.len() != specs.len() {
        return Err("PRIVATE_API_PLATFORM_BILLING_USAGE_INVALID");
    }
    let mut hosts = BTreeSet::new();
    let mut slugs = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for spec in specs {
        if spec.host.is_empty()
            || spec.holding_slug.is_empty()
            || spec.holding_name.is_empty()
            || !hosts.insert((spec.host.clone(), spec.holding_slug.clone()))
            || !slugs.insert(spec.holding_slug.clone())
            || !ids.insert(spec.holding_id.as_str().to_owned())
        {
            return Err("PRIVATE_API_PLATFORM_BILLING_USAGE_INVALID");
        }
    }
    let mut targets = Vec::with_capacity(specs.len());
    for (index, spec) in specs.iter().enumerate() {
        let Some(pool) = holding_pools.get(index) else {
            return Err("PRIVATE_API_PLATFORM_BILLING_USAGE_INVALID");
        };
        targets.push(erpx_commercial_server::public::usage_report::UsageHoldingTarget {
            host: spec.host.clone(),
            holding_slug: spec.holding_slug.clone(),
            holding_id: spec.holding_id.clone().into(),
            holding_name: spec.holding_name.clone(),
            reader: Arc::new(
                erpx_commercial_server::public::usage_report::PgHoldingUsageRead::new(
                    pool.clone(),
                    control.clone(),
                ),
            ),
        });
    }
    Ok(targets)
}

fn forecast_specs(config: &DevelopmentApiConfiguration) -> Vec<ForecastSpec> {
    config
        .holdings
        .iter()
        .map(|holding| ForecastSpec {
            host: holding.host.clone(),
            holding_slug: holding.registration.slug.clone(),
            company_id: config
                .holding_company(&holding.registration.holding_id)
                .unwrap_or_else(|| holding.registration.holding_id.as_str().to_owned()),
            holding_id: holding.registration.holding_id.clone(),
            origin: format!("https://{}", holding.host),
        })
        .collect()
}

/// Transport-only validation; the owner router repeats it on every request.
fn validate_forecast_specs(specs: &[ForecastSpec]) -> Result<(), &'static str> {
    let mut targets = BTreeSet::new();
    for spec in specs {
        if spec.host.is_empty()
            || spec.holding_slug.is_empty()
            || spec.holding_slug.len() > 128
            || !spec.holding_slug.bytes().all(|byte| {
                byte.is_ascii_lowercase()
                    || byte.is_ascii_digit()
                    || matches!(byte, b'_' | b'-')
            })
            || spec.origin != format!("https://{}", spec.host)
            || !targets.insert((spec.host.clone(), spec.holding_slug.clone()))
        {
            return Err("PRIVATE_API_BILLING_R3_FORECAST_INVALID");
        }
    }
    Ok(())
}

/// Resolves the already assembled Billing backend by Holding. The factory is
/// registered by `crate::billing::BillingBackend::new`, which owns the Account
/// policy, scope headers and `BillingService`; this adapter owns no policy and
/// executes no SQL.
struct LazyForecastBackend {
    holding: HoldingId,
}

impl BillingForecastHttpBackend for LazyForecastBackend {
    fn forecast<'a>(
        &'a self,
        request: BillingForecastHttpRequest<'a>,
    ) -> BillingForecastHttpFuture<'a, BillingForecastHttpResponse> {
        Box::pin(async move {
            let backend = crate::billing::forecast_backend(self.holding.as_str())
                .ok_or_else(unavailable)?;
            backend.forecast(request).await
        })
    }
}

/// Merge both native L05 reads into the private API router. `pools[0]` is the
/// Control pool; the forecast targets are resolved from the registered
/// Holdings by the owner router on each request.
pub fn mount(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Router, &'static str> {
    let (control, holding_pools) = split_pools(pools)?;
    let specs = forecast_specs(config);
    validate_forecast_specs(&specs)?;
    let forecast_targets = specs
        .into_iter()
        .map(|spec| BillingForecastHttpTarget {
            host: spec.host,
            holding_slug: spec.holding_slug,
            company_id: spec.company_id,
            origin: spec.origin,
            backend: Arc::new(LazyForecastBackend {
                holding: spec.holding_id,
            }) as Arc<dyn BillingForecastHttpBackend>,
        })
        .collect();
    let target = erpx_billing_server::public::native_r3_platform_billing_target::router(
        target_hosts(),
        control.clone(),
    );
    let forecast = billing_forecast_router(forecast_targets)
        .map_err(|_| "PRIVATE_API_BILLING_R3_FORECAST_INVALID")?;
    let usage_specs = usage_holding_specs(config);
    let usage_bindings = usage_platform_bindings(&usage_specs);
    let usage_platforms = target_hosts()
        .into_iter()
        .map(|host| erpx_commercial_server::public::usage_report::UsagePlatformTarget {
            host,
            bindings: usage_bindings.clone(),
            reader: Arc::new(
                erpx_commercial_server::public::usage_report::PgPlatformUsageRead::new(
                    control.clone(),
                ),
            ) as Arc<dyn erpx_commercial_server::public::usage_report::PlatformUsageRead>,
        })
        .collect();
    let usage_holdings = usage_holding_targets(&usage_specs, control, holding_pools)?;
    let usage = erpx_commercial_server::public::usage_report::router_with_readers(
        usage_holdings,
        usage_platforms,
    )
    .map_err(|_| "PRIVATE_API_PLATFORM_BILLING_USAGE_INVALID")?;
    Ok(router.merge(target).merge(forecast).merge(usage))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderMap;
    use std::future::Future;

    fn lazy_pool() -> DatabasePool {
        let config = erpx_platform_runtime_server::public::postgres::DatabaseConfig::from_url(
            "postgres://unused.invalid/erpx",
        )
        .unwrap();
        erpx_platform_runtime_server::public::postgres::connect_pool_lazy(
            &config,
            erpx_platform_runtime_server::public::postgres::PoolLimits {
                max_connections: 1,
                acquire_timeout: std::time::Duration::from_secs(1),
            },
        )
        .unwrap()
    }

    fn usage_spec(host: &str, slug: &str, holding_id: &str, name: &str) -> UsageHoldingSpec {
        UsageHoldingSpec {
            host: host.to_owned(),
            holding_slug: slug.to_owned(),
            holding_id: HoldingId::new(holding_id).unwrap(),
            holding_name: name.to_owned(),
        }
    }

    #[test]
    fn usage_holding_targets_bind_each_spec_in_order() {
        block_on(async {
            let specs = [
                usage_spec("acme.jesadakorn.com", "acme", "h001", "Acme Group"),
                usage_spec(
                    "northstar.jesadakorn.com",
                    "northstar",
                    "h002",
                    "Northstar Labs",
                ),
            ];
            let targets =
                usage_holding_targets(&specs, &lazy_pool(), &[lazy_pool(), lazy_pool()])
                    .unwrap();
            assert_eq!(targets.len(), 2);
            assert_eq!(targets[0].host, "acme.jesadakorn.com");
            assert_eq!(targets[0].holding_slug, "acme");
            assert_eq!(targets[0].holding_id, "h001");
            assert_eq!(targets[0].holding_name, "Acme Group");
            assert_eq!(targets[1].host, "northstar.jesadakorn.com");
            assert_eq!(targets[1].holding_slug, "northstar");
            assert_eq!(targets[1].holding_id, "h002");
            assert_eq!(targets[1].holding_name, "Northstar Labs");
        });
    }

    #[test]
    fn usage_holding_targets_reject_short_pool_slice() {
        block_on(async {
            let specs = [
                usage_spec("acme.jesadakorn.com", "acme", "h001", "Acme Group"),
                usage_spec(
                    "northstar.jesadakorn.com",
                    "northstar",
                    "h002",
                    "Northstar Labs",
                ),
            ];
            let result = usage_holding_targets(&specs, &lazy_pool(), &[lazy_pool()]);
            assert!(matches!(
                result,
                Err("PRIVATE_API_PLATFORM_BILLING_USAGE_INVALID")
            ));
        });
    }

    #[test]
    fn split_pools_rejects_empty_without_panicking() {
        block_on(async {
            assert!(matches!(
                split_pools(&[]),
                Err("PRIVATE_API_BILLING_R3_CONTROL_POOL_REQUIRED")
            ));
            let pools = [lazy_pool()];
            let (control, holding_pools) = split_pools(&pools).unwrap();
            assert!(std::ptr::eq(control, &pools[0]));
            assert!(holding_pools.is_empty());
            let pools = [lazy_pool(), lazy_pool(), lazy_pool()];
            let (control, holding_pools) = split_pools(&pools).unwrap();
            assert!(std::ptr::eq(control, &pools[0]));
            assert_eq!(holding_pools.len(), 2);
            assert!(std::ptr::eq(&holding_pools[0], &pools[1]));
            assert!(std::ptr::eq(&holding_pools[1], &pools[2]));
        });
    }

    #[test]
    fn usage_holding_targets_reject_empty_and_extra_pool_slices() {
        block_on(async {
            let specs = [usage_spec(
                "acme.jesadakorn.com",
                "acme",
                "h001",
                "Acme Group",
            )];
            for pools in [Vec::new(), vec![lazy_pool(), lazy_pool()]] {
                assert!(matches!(
                    usage_holding_targets(&specs, &lazy_pool(), &pools),
                    Err("PRIVATE_API_PLATFORM_BILLING_USAGE_INVALID")
                ));
            }
            assert!(usage_holding_targets(&[], &lazy_pool(), &[]).unwrap().is_empty());
        });
    }

    #[test]
    fn usage_holding_targets_reject_duplicate_or_empty_identity() {
        block_on(async {
            let control = lazy_pool();
            let pair = |first: UsageHoldingSpec, second: UsageHoldingSpec| {
                usage_holding_targets(&[first, second], &control, &[lazy_pool(), lazy_pool()])
            };
            for specs in [
                pair(
                    usage_spec("acme.jesadakorn.com", "acme", "h001", "Acme Group"),
                    usage_spec("northstar.jesadakorn.com", "northstar", "h001", "Northstar Labs"),
                ),
                pair(
                    usage_spec("acme.jesadakorn.com", "acme", "h001", "Acme Group"),
                    usage_spec("other.jesadakorn.com", "acme", "h002", "Acme Group"),
                ),
                pair(
                    usage_spec("acme.jesadakorn.com", "acme", "h001", "Acme Group"),
                    usage_spec("acme.jesadakorn.com", "acme", "h001", "Acme Group"),
                ),
                pair(
                    usage_spec("", "acme", "h001", "Acme Group"),
                    usage_spec("northstar.jesadakorn.com", "northstar", "h002", "Northstar Labs"),
                ),
                pair(
                    usage_spec("acme.jesadakorn.com", "", "h001", "Acme Group"),
                    usage_spec("northstar.jesadakorn.com", "northstar", "h002", "Northstar Labs"),
                ),
                pair(
                    usage_spec("acme.jesadakorn.com", "acme", "h001", ""),
                    usage_spec("northstar.jesadakorn.com", "northstar", "h002", "Northstar Labs"),
                ),
            ] {
                assert!(matches!(
                    specs,
                    Err("PRIVATE_API_PLATFORM_BILLING_USAGE_INVALID")
                ));
            }
        });
    }

    #[test]
    fn usage_platform_bindings_share_spec_identity_and_exclude_h003() {
        let specs = [
            usage_spec("acme.jesadakorn.com", "acme", "h001", "Acme Group"),
            usage_spec("erpx-internal.jesadakorn.com", "erpx", "h003", "Demo"),
            usage_spec(
                "northstar.jesadakorn.com",
                "northstar",
                "h002",
                "Northstar Labs",
            ),
        ];
        let bindings = usage_platform_bindings(&specs);
        assert_eq!(bindings.len(), 2);
        assert_eq!(bindings[0].id, "h001");
        assert_eq!(bindings[0].slug, "acme");
        assert_eq!(bindings[0].display_name, "Acme Group");
        assert_eq!(bindings[1].id, "h002");
        assert_eq!(bindings[1].slug, "northstar");
        assert_eq!(bindings[1].display_name, "Northstar Labs");
        for binding in &bindings {
            let spec = specs
                .iter()
                .find(|spec| spec.holding_id.as_str() == binding.id)
                .unwrap();
            assert_eq!(binding.slug, spec.holding_slug);
            assert_eq!(binding.display_name, spec.holding_name);
        }
    }

    fn spec(host: &str, slug: &str) -> ForecastSpec {
        ForecastSpec {
            host: host.to_owned(),
            holding_slug: slug.to_owned(),
            company_id: slug.to_owned(),
            holding_id: HoldingId::new(slug).unwrap(),
            origin: format!("https://{host}"),
        }
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    #[test]
    fn target_hosts_are_the_two_registered_platform_surfaces() {
        assert_eq!(target_hosts(), [
            "admin.jesadakorn.com".to_owned(),
            "erpx-internal.jesadakorn.com".to_owned(),
        ]);
    }

    #[test]
    fn forecast_targets_are_distinct_and_exactly_bound() {
        assert!(validate_forecast_specs(&[
            spec("acme.jesadakorn.com", "acme"),
            spec("erpx-internal.jesadakorn.com", "erpx"),
        ])
        .is_ok());
        for invalid in [
            vec![spec("acme.jesadakorn.com", "acme"); 2],
            vec![spec("", "acme")],
            vec![spec("acme.jesadakorn.com", "ACME")],
            vec![ForecastSpec {
                origin: "https://other.test".to_owned(),
                ..spec("acme.jesadakorn.com", "acme")
            }],
        ] {
            assert_eq!(
                validate_forecast_specs(&invalid),
                Err("PRIVATE_API_BILLING_R3_FORECAST_INVALID")
            );
        }
    }

    #[test]
    fn unresolved_forecast_backend_fails_closed() {
        let backend = LazyForecastBackend {
            holding: HoldingId::new("missing-holding").unwrap(),
        };
        let headers = HeaderMap::new();
        let request = BillingForecastHttpRequest {
            host: "acme.jesadakorn.com",
            holding_slug: "acme",
            headers: &headers,
            platform_customer: None,
        };
        let error = block_on(backend.forecast(request)).err().unwrap();
        assert_eq!(error.code, "BILLING_FORECAST_BACKEND_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn holding_owner_authority_predicate_rejects_non_owners() {
        use erpx_identity_access_server::public::work_context::WorkScopeKind;
        assert!(crate::billing::forecast_holding_scope(
            "holding_owner",
            WorkScopeKind::Holding,
            false,
            false,
        )
        .is_ok());
        assert!(crate::billing::forecast_company_authority(true).is_ok());
        for role in ["company_user", "it_admin", "platform_admin"] {
            let error = crate::billing::forecast_holding_scope(
                role,
                WorkScopeKind::Holding,
                false,
                false,
            )
            .err()
            .unwrap();
            assert_eq!(error.code, "FORBIDDEN");
        }
        for (scope, branch, department) in [
            (WorkScopeKind::Branch, true, false),
            (WorkScopeKind::Department, false, true),
        ] {
            assert_eq!(
                crate::billing::forecast_holding_scope(
                    "holding_owner",
                    scope,
                    branch,
                    department,
                )
                .err()
                .unwrap()
                .code,
                "FORBIDDEN"
            );
        }
        assert_eq!(
            crate::billing::forecast_company_authority(false)
                .err()
                .unwrap()
                .code,
            "COMPANY_AUTHORITY_REQUIRED"
        );
    }
}
