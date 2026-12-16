//! Native CRM marketing-analytics read use case.
//!
//! This owns the orchestration the retired TypeScript application
//! performed: which scoped row families are fetched for the actor's
//! access facts, in which order, and which are skipped entirely.
//! SQL stays in the owner Postgres adapter over the
//! `crm_rd_analytics_*` read plans; composition supplies the current
//! actor, scope and purchased-history facts on its serializable unit.
use crate::domain::crm_marketing_analytics::{
    MarketingAnalyticsAccess, MarketingAnalyticsFilters, MarketingCandidateRow, MarketingCostRow,
    MarketingLeadRow, MarketingSourceRows, MarketingTouchRow, marketing_report,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;

pub type MarketingAnalyticsFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

/// Owner read port. Each method returns one scoped row family for the
/// already validated filters; the application decides access gating.
pub trait MarketingAnalyticsRepository: Send {
    type Error: From<BusinessError> + Send;

    fn base_rows<'a>(
        &'a mut self,
        filters: &'a MarketingAnalyticsFilters,
    ) -> MarketingAnalyticsFuture<'a, Vec<MarketingLeadRow>, Self::Error>;

    fn candidates<'a>(
        &'a mut self,
        filters: &'a MarketingAnalyticsFilters,
    ) -> MarketingAnalyticsFuture<'a, Vec<MarketingCandidateRow>, Self::Error>;

    fn touches<'a>(
        &'a mut self,
        filters: &'a MarketingAnalyticsFilters,
    ) -> MarketingAnalyticsFuture<'a, Vec<MarketingTouchRow>, Self::Error>;

    fn qualification_lead_ids<'a>(
        &'a mut self,
        filters: &'a MarketingAnalyticsFilters,
    ) -> MarketingAnalyticsFuture<'a, Vec<String>, Self::Error>;

    fn costs<'a>(
        &'a mut self,
        filters: &'a MarketingAnalyticsFilters,
    ) -> MarketingAnalyticsFuture<'a, Vec<MarketingCostRow>, Self::Error>;

    fn revenue<'a>(
        &'a mut self,
        filters: &'a MarketingAnalyticsFilters,
    ) -> MarketingAnalyticsFuture<'a, HashMap<String, i64>, Self::Error>;
}

/// Execute one marketing-attribution report exactly as the retired
/// TypeScript application did: CRM-gated families are not fetched at
/// all when the actor lacks CRM read, and posted costs are not fetched
/// when a present actor lacks cost history.
pub async fn crm_marketing_analytics<R>(
    access: MarketingAnalyticsAccess,
    filters: &MarketingAnalyticsFilters,
    repository: &mut R,
) -> Result<Value, R::Error>
where
    R: MarketingAnalyticsRepository,
{
    let can_crm = access.crm_readable();
    let leads = if can_crm {
        repository.base_rows(filters).await?
    } else {
        Vec::new()
    };
    let candidates = repository.candidates(filters).await?;
    let touches = if can_crm {
        repository.touches(filters).await?
    } else {
        Vec::new()
    };
    let qualification_lead_ids = if can_crm {
        repository.qualification_lead_ids(filters).await?
    } else {
        Vec::new()
    };
    let costs = if access.costs_readable() {
        repository.costs(filters).await?
    } else {
        Vec::new()
    };
    let revenue_minor = if can_crm {
        repository.revenue(filters).await?
    } else {
        HashMap::new()
    };
    marketing_report(
        filters,
        access,
        MarketingSourceRows {
            leads,
            candidates,
            touches,
            qualification_lead_ids,
            costs,
            revenue_minor,
        },
    )
    .map_err(R::Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::crm_marketing_analytics::MarketingAnalyticsFilters;

    #[derive(Default)]
    struct Fake {
        calls: Vec<&'static str>,
    }

    impl MarketingAnalyticsRepository for Fake {
        type Error = BusinessError;

        fn base_rows<'a>(
            &'a mut self,
            _f: &'a MarketingAnalyticsFilters,
        ) -> MarketingAnalyticsFuture<'a, Vec<MarketingLeadRow>, Self::Error> {
            Box::pin(async move {
                self.calls.push("base_rows");
                Ok(vec![MarketingLeadRow {
                    id: "lead-1".to_owned(),
                    stage: Some("won".to_owned()),
                }])
            })
        }

        fn candidates<'a>(
            &'a mut self,
            _f: &'a MarketingAnalyticsFilters,
        ) -> MarketingAnalyticsFuture<'a, Vec<MarketingCandidateRow>, Self::Error> {
            Box::pin(async move {
                self.calls.push("candidates");
                Ok(vec![MarketingCandidateRow {
                    id: "cand-1".to_owned(),
                    crm_lead_id: Some("lead-1".to_owned()),
                    status: "handed_off".to_owned(),
                    attribution_json: None,
                }])
            })
        }

        fn touches<'a>(
            &'a mut self,
            _f: &'a MarketingAnalyticsFilters,
        ) -> MarketingAnalyticsFuture<'a, Vec<MarketingTouchRow>, Self::Error> {
            Box::pin(async move {
                self.calls.push("touches");
                Ok(vec![MarketingTouchRow {
                    lead_id: "lead-1".to_owned(),
                    campaign_id: Some("camp-1".to_owned()),
                    source_kind: Some("form".to_owned()),
                }])
            })
        }

        fn qualification_lead_ids<'a>(
            &'a mut self,
            _f: &'a MarketingAnalyticsFilters,
        ) -> MarketingAnalyticsFuture<'a, Vec<String>, Self::Error> {
            Box::pin(async move {
                self.calls.push("qualification_lead_ids");
                Ok(vec!["lead-1".to_owned()])
            })
        }

        fn costs<'a>(
            &'a mut self,
            _f: &'a MarketingAnalyticsFilters,
        ) -> MarketingAnalyticsFuture<'a, Vec<MarketingCostRow>, Self::Error> {
            Box::pin(async move {
                self.calls.push("costs");
                Ok(vec![MarketingCostRow {
                    campaign_id: "camp-1".to_owned(),
                    amount_minor: 100,
                }])
            })
        }

        fn revenue<'a>(
            &'a mut self,
            _f: &'a MarketingAnalyticsFilters,
        ) -> MarketingAnalyticsFuture<'a, HashMap<String, i64>, Self::Error> {
            Box::pin(async move {
                self.calls.push("revenue");
                Ok(HashMap::from([("lead-1".to_owned(), 300_i64)]))
            })
        }
    }

    fn filters() -> MarketingAnalyticsFilters {
        MarketingAnalyticsFilters {
            from: "2026-11-01".to_owned(),
            to: "2026-11-30".to_owned(),
            branch_id: None,
            property_id: None,
            campaign_id: None,
            owner_id: None,
        }
    }

    #[tokio::test]
    async fn denied_families_are_never_fetched() {
        let access = MarketingAnalyticsAccess {
            present: true,
            crm: false,
            costs: false,
        };
        let mut fake = Fake::default();
        let report = crm_marketing_analytics(access, &filters(), &mut fake)
            .await
            .unwrap();
        assert_eq!(fake.calls, vec!["candidates"]);
        assert_eq!(report["metrics"][3]["value"], Value::Null);
    }

    #[tokio::test]
    async fn granted_actor_fetches_every_family_once() {
        let access = MarketingAnalyticsAccess {
            present: true,
            crm: true,
            costs: true,
        };
        let mut fake = Fake::default();
        let report = crm_marketing_analytics(access, &filters(), &mut fake)
            .await
            .unwrap();
        assert_eq!(
            fake.calls,
            vec![
                "base_rows",
                "candidates",
                "touches",
                "qualification_lead_ids",
                "costs",
                "revenue"
            ]
        );
        assert_eq!(report["metrics"][3]["value"], serde_json::json!(1));
        assert_eq!(report["firstTouch"][0]["roi"], serde_json::json!(2.0));
    }
}
