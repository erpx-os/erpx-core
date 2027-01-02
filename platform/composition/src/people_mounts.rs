use crate::private_development_api::DevelopmentApiConfiguration;
use axum::Router;
use erpx_platform_runtime_server::public::postgres::DatabasePool;

pub fn mount_people_payroll_lanes_6_9(
    mut router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Router, &'static str> {
    // People & Payroll lane 6: calendar availability leave days.
    router = router.merge(
        erpx_people_payroll_server::public::native_lane_6::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_lane_6::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_LANE6_INVALID")?,
    );

    // People & Payroll lane 9: person-image evidence.
    router = router.merge(
        erpx_people_payroll_server::public::native_lane_9::router_for_holdings(
            config
                .holdings
                .iter()
                .enumerate()
                .map(|(i, holding)| {
                    (
                        erpx_people_payroll_server::public::native_lane_9::LaneTarget {
                            host: holding.host.clone(),
                            holding_slug: holding.registration.slug.clone(),
                        },
                        pools[i + 1].clone(),
                    )
                })
                .collect(),
        )
        .map_err(|_| "PRIVATE_API_PEOPLE_PAYROLL_LANE9_INVALID")?,
    );
    Ok(router)
}
