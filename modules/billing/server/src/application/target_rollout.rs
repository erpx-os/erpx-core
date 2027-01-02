//! Billing target-rollout readiness read. The repository supplies only the
//! Control evidence rows; the domain evaluates the two shadow cycles, margin
//! and capacity. No rollout approval or price assignment is performed here.
use crate::domain::target_rollout::{
    AvailableOperatingCostsRow, CapacityReviewRow, EffectivePriceRow, RatedShadowPeriodRow,
    RolloutUsageSnapshotRow, TargetRolloutFacts, TargetRolloutMonthFacts, TargetRolloutReadiness,
    evaluate_target_rollout_readiness, previous_month,
};
use erpx_platform_shared_server::public::{BusinessError, HoldingId, TimestampMillis};
use std::future::Future;

#[derive(Clone, Copy, Debug)]
pub struct RolloutFacts<'a> {
    pub holding: &'a HoldingId,
    pub effective_month: &'a str,
    pub shadow_month_1: &'a str,
    pub shadow_month_2: &'a str,
    pub minimum_margin_bps: i64,
    pub now: TimestampMillis,
    pub storage_limit: i64,
}

pub trait TargetRolloutRepository {
    type Error: From<BusinessError> + Send;

    fn effective_price(
        &mut self,
        effective_month: &str,
    ) -> impl Future<Output = Result<Option<EffectivePriceRow>, Self::Error>> + Send;

    fn rated_shadow_period(
        &mut self,
        holding: &HoldingId,
        month: &str,
    ) -> impl Future<Output = Result<Option<RatedShadowPeriodRow>, Self::Error>> + Send;

    fn usage_snapshot(
        &mut self,
        holding: &HoldingId,
        month: &str,
    ) -> impl Future<Output = Result<Option<RolloutUsageSnapshotRow>, Self::Error>> + Send;

    fn available_operating_costs(
        &mut self,
        holding: &HoldingId,
        month: &str,
    ) -> impl Future<Output = Result<Vec<AvailableOperatingCostsRow>, Self::Error>> + Send;

    fn capacity_review(
        &mut self,
        holding: &HoldingId,
        effective_month: &str,
    ) -> impl Future<Output = Result<Option<CapacityReviewRow>, Self::Error>> + Send;
}

/// Read and evaluate a target rollout without approving it. `storage_limit` is
/// the trusted Beta storage limit resolved by composition.
pub async fn read_target_rollout_readiness<R: TargetRolloutRepository>(
    repository: &mut R,
    holding: &HoldingId,
    effective_month: &str,
    minimum_margin_bps: i64,
    now: TimestampMillis,
    storage_limit: i64,
) -> Result<TargetRolloutReadiness, R::Error> {
    let second = previous_month(effective_month, 1)?;
    let first = previous_month(effective_month, 32)?;
    read_target_rollout_readiness_for_months(
        repository,
        RolloutFacts {
            holding,
            effective_month,
            shadow_month_1: &first,
            shadow_month_2: &second,
            minimum_margin_bps,
            now,
            storage_limit,
        },
    )
    .await
}

/// Evaluate a rollout for an exact pair of completed shadow months. The
/// migration command uses the two months that ended before the current month
/// so a future effective month can be approved without an unclosed shadow
/// cycle. The read-only installed parity above keeps effective-month arithmetic.
pub async fn read_target_rollout_readiness_for_months<R: TargetRolloutRepository>(
    repository: &mut R,
    facts: RolloutFacts<'_>,
) -> Result<TargetRolloutReadiness, R::Error> {
    let RolloutFacts {
        holding,
        effective_month,
        shadow_month_1,
        shadow_month_2,
        minimum_margin_bps,
        now,
        storage_limit,
    } = facts;
    crate::domain::target_pricing::month_bounds(effective_month)?;
    crate::domain::target_pricing::month_bounds(shadow_month_1)?;
    crate::domain::target_pricing::month_bounds(shadow_month_2)?;
    if shadow_month_1 >= shadow_month_2 || shadow_month_2 >= effective_month {
        return Err(BusinessError::invalid(
            "INVALID_BILLING_MONTH",
            "Shadow months must be completed before the effective month.",
        )
        .into());
    }
    if !(0..=10_000).contains(&minimum_margin_bps) {
        return Err(BusinessError::invalid(
            "INVALID_MARGIN_THRESHOLD",
            "The Billing target rollout request is invalid.",
        )
        .into());
    }
    let first = shadow_month_1.to_owned();
    let second = shadow_month_2.to_owned();
    let price = repository.effective_price(effective_month).await?;
    let mut months = Vec::with_capacity(2);
    for month in [first, second] {
        let rated = repository.rated_shadow_period(holding, &month).await?;
        let snapshot = repository.usage_snapshot(holding, &month).await?;
        let operating_costs = repository
            .available_operating_costs(holding, &month)
            .await?;
        months.push(TargetRolloutMonthFacts {
            month,
            rated,
            snapshot,
            operating_costs,
        });
    }
    let capacity = repository.capacity_review(holding, effective_month).await?;
    let months: [TargetRolloutMonthFacts; 2] = months
        .try_into()
        .map_err(|_| BusinessError::invalid("INVALID_BILLING_MONTH", "Invalid Billing month."))?;
    evaluate_target_rollout_readiness(
        holding.as_str(),
        effective_month,
        minimum_margin_bps,
        now.get(),
        storage_limit,
        &TargetRolloutFacts {
            price,
            months,
            capacity,
        },
    )
    .map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::target_pricing::month_bounds;

    struct Fake {
        state: &'static str,
    }

    impl TargetRolloutRepository for Fake {
        type Error = BusinessError;

        async fn effective_price(
            &mut self,
            _effective_month: &str,
        ) -> Result<Option<EffectivePriceRow>, Self::Error> {
            Ok(Some(EffectivePriceRow {
                id: "price-2026-10".into(),
                included_original_bytes: "20000000000".into(),
                seat_terms_status: "defined".into(),
                rating_enabled: true,
            }))
        }

        async fn rated_shadow_period(
            &mut self,
            _holding: &HoldingId,
            month: &str,
        ) -> Result<Option<RatedShadowPeriodRow>, Self::Error> {
            Ok(Some(RatedShadowPeriodRow {
                state: self.state.into(),
                mode: "shadow".into(),
                total_satang: Some("1000000".into()),
                price_id: "price-2026-10".into(),
                meter_snapshot_id: format!("snap-{month}"),
                lines_json: r#"[{"kind":"ai","fundingSource":"erpx","amountSatang":22000,"verifiedProviderCostSatang":20000}]"#.into(),
            }))
        }

        async fn usage_snapshot(
            &mut self,
            _holding: &HoldingId,
            month: &str,
        ) -> Result<Option<RolloutUsageSnapshotRow>, Self::Error> {
            Ok(Some(RolloutUsageSnapshotRow {
                snapshot_id: format!("snap-{month}"),
            }))
        }

        async fn available_operating_costs(
            &mut self,
            _holding: &HoldingId,
            _month: &str,
        ) -> Result<Vec<AvailableOperatingCostsRow>, Self::Error> {
            Ok(["infrastructure", "backup", "stripe", "support"]
                .into_iter()
                .map(|category| AvailableOperatingCostsRow {
                    category: category.into(),
                    amount_satang: "25000".into(),
                    source_state: "available".into(),
                })
                .collect())
        }

        async fn capacity_review(
            &mut self,
            _holding: &HoldingId,
            _effective_month: &str,
        ) -> Result<Option<CapacityReviewRow>, Self::Error> {
            Ok(Some(CapacityReviewRow {
                projected_original_bytes: "10000000000".into(),
                primary_available_bytes: "30000000000".into(),
                backup_available_bytes: "30000000000".into(),
                reserved_bytes: "1000000000".into(),
                company_limit_bytes: "25000000000".into(),
                source_state: "available".into(),
            }))
        }
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    async fn evaluate(state: &'static str) -> TargetRolloutReadiness {
        let holding = HoldingId::new("h001").unwrap();
        let (_, september_end) = month_bounds("2026-09").unwrap();
        read_target_rollout_readiness_for_months(
            &mut Fake { state },
            RolloutFacts {
                holding: &holding,
                effective_month: "2026-10",
                shadow_month_1: "2026-08",
                shadow_month_2: "2026-09",
                minimum_margin_bps: 5_000,
                now: TimestampMillis::new(september_end),
                storage_limit: 20_000_000_000,
            },
        )
        .await
        .unwrap()
    }

    #[test]
    fn pending_or_revoked_shadow_never_readies_rollout() {
        assert!(block_on(evaluate("ready")).ready);
        for state in ["pending", "revoked", "held"] {
            let value = block_on(evaluate(state));
            assert!(!value.ready, "{state}");
            assert!(
                value
                    .blockers
                    .iter()
                    .any(|blocker| blocker == "complete_shadow_cycle_missing:2026-08")
            );
            assert!(
                value
                    .blockers
                    .iter()
                    .any(|blocker| blocker == "complete_shadow_cycle_missing:2026-09")
            );
        }
        let holding = HoldingId::new("h001").unwrap();
        let (_, september_end) = month_bounds("2026-09").unwrap();
        let wrapped = block_on(read_target_rollout_readiness(
            &mut Fake { state: "revoked" },
            &holding,
            "2026-10",
            5_000,
            TimestampMillis::new(september_end),
            20_000_000_000,
        ))
        .unwrap();
        assert!(!wrapped.ready);
    }
}
