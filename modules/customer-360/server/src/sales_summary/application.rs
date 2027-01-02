use crate::timeline::application::{CustomerTimelineFuture, CustomerTimelineSupportEntitlement};
use crate::sales_summary::domain::{
    CustomerSalesSummary, CustomerSalesSummaryFacts, CustomerSalesSummaryView,
};
use crate::timeline::domain::{CustomerAccount, CustomerTimelineActor};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId, TimestampMillis};

pub trait CustomerSalesSummaryRepository: Send {
    type Error: From<BusinessError> + Send;

    fn summary_facts<'a>(
        &'a mut self,
        actor: &'a CustomerTimelineActor,
        customer_id: &'a str,
        view: CustomerSalesSummaryView,
    ) -> CustomerTimelineFuture<
        'a,
        Option<(CustomerAccount, CustomerSalesSummaryFacts)>,
        Self::Error,
    >;
}

pub async fn customer_sales_summary<R, E>(
    actor: &CustomerTimelineActor,
    customer_id: &str,
    repository: &mut R,
    entitlement: &mut E,
    now: TimestampMillis,
) -> Result<CustomerSalesSummary, R::Error>
where
    R: CustomerSalesSummaryRepository,
    E: CustomerTimelineSupportEntitlement,
    R::Error: From<E::Error>,
{
    customer_sales_summary_with_purchase_tier(actor, customer_id, repository, entitlement, true, now)
        .await
}

pub async fn customer_sales_summary_with_purchase_tier<R, E>(
    actor: &CustomerTimelineActor,
    customer_id: &str,
    repository: &mut R,
    entitlement: &mut E,
    purchase_enforced: bool,
    now: TimestampMillis,
) -> Result<CustomerSalesSummary, R::Error>
where
    R: CustomerSalesSummaryRepository,
    E: CustomerTimelineSupportEntitlement,
    R::Error: From<E::Error>,
{
    actor.require_read(now)?;
    if RecordId::new(customer_id.to_owned()).is_err() {
        return Err(BusinessError::invalid(
            "CUSTOMER_SALES_SUMMARY_CUSTOMER_INVALID",
            "Choose a customer available in this workspace.",
        )
        .into());
    }
    let support_purchased = if actor.has("support.read") {
        entitlement
            .support_history(actor.company_id.as_str())
            .await
            .map_err(R::Error::from)?
    } else {
        false
    };
    let view = CustomerSalesSummaryView::from_actor(actor, support_purchased, purchase_enforced);
    let (customer, facts) = repository
        .summary_facts(actor, customer_id, view)
        .await?
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::NotFound,
                "CUSTOMER_SALES_SUMMARY_NOT_FOUND",
                "Customer not found in this scope.",
            )
        })?;
    customer.validate(customer_id)?;
    facts.validate_source(view)?;
    Ok(CustomerSalesSummary {
        customer,
        next_followup: facts.next_followup,
        open_orders: facts.open_orders,
        open_opportunities: facts.open_opportunities,
        open_support: facts.open_support,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sales_summary::domain::NextFollowup;
    use erpx_platform_shared_server::public::CompanyId;
    use std::future::Future;
    use std::pin::Pin;

    struct Stub {
        facts: Option<(CustomerAccount, CustomerSalesSummaryFacts)>,
    }

    impl CustomerSalesSummaryRepository for Stub {
        type Error = BusinessError;

        fn summary_facts<'a>(
            &'a mut self,
            _actor: &'a CustomerTimelineActor,
            _customer_id: &'a str,
            _view: CustomerSalesSummaryView,
        ) -> CustomerTimelineFuture<'a, Option<(CustomerAccount, CustomerSalesSummaryFacts)>, BusinessError> {
            Box::pin(async move { Ok(self.facts.clone()) })
        }
    }

    struct Purchased(bool);

    impl CustomerTimelineSupportEntitlement for Purchased {
        type Error = BusinessError;

        fn support_history<'a>(
            &'a mut self,
            _company_id: &'a str,
        ) -> Pin<Box<dyn Future<Output = Result<bool, BusinessError>> + Send + 'a>> {
            Box::pin(async move { Ok(self.0) })
        }
    }

    fn actor(permissions: &[&str], modules: &[&str]) -> CustomerTimelineActor {
        CustomerTimelineActor {
            user_id: "user-1".into(),
            company_id: CompanyId::new("company-1").expect("company"),
            branch_id: None,
            department_id: None,
            role: "sales_operator".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
            modules: modules.iter().map(|value| value.to_string()).collect(),
            assignment_id: "assignment-1".into(),
            expires_at: 10_000,
        }
    }

    fn blocking(now: i64) -> TimestampMillis {
        TimestampMillis::new(now)
    }

    fn account() -> CustomerAccount {
        CustomerAccount { id: "customer-1".into(), name: "Acme".into(), code: "C-1".into() }
    }

    #[tokio::test]
    async fn summary_reports_visible_counts_and_hides_revoked_ones() {
        let facts = CustomerSalesSummaryFacts {
            open_orders: 2,
            next_followup: Some(NextFollowup {
                id: "followup-1".into(),
                due_date: "2026-01-05".into(),
                action: "Call".into(),
                order_id: "order-1".into(),
            }),
            open_opportunities: Some(3),
            open_support: Some(1),
        };
        let current = actor(&["commerce.read", "support.read"], &["crm", "support"]);
        let summary = customer_sales_summary(
            &current,
            "customer-1",
            &mut Stub { facts: Some((account(), facts.clone())) },
            &mut Purchased(true),
            blocking(1),
        )
        .await
        .expect("summary");
        assert_eq!(summary.open_orders, 2);
        assert_eq!(summary.open_opportunities, Some(3));
        assert_eq!(summary.open_support, Some(1));

        let mut hidden = facts;
        hidden.open_opportunities = None;
        hidden.open_support = None;
        let revoked = actor(&["commerce.read"], &[]);
        let summary = customer_sales_summary(
            &revoked,
            "customer-1",
            &mut Stub { facts: Some((account(), hidden)) },
            &mut Purchased(true),
            blocking(1),
        )
        .await
        .expect("summary");
        assert_eq!(summary.open_opportunities, None);
        assert_eq!(summary.open_support, None);
    }

    #[tokio::test]
    async fn leaked_restricted_count_fails_closed() {
        let facts = CustomerSalesSummaryFacts {
            open_orders: 0,
            next_followup: None,
            open_opportunities: Some(3),
            open_support: None,
        };
        let revoked = actor(&["commerce.read"], &[]);
        let result = customer_sales_summary(
            &revoked,
            "customer-1",
            &mut Stub { facts: Some((account(), facts)) },
            &mut Purchased(true),
            blocking(1),
        )
        .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn missing_customer_and_expired_context_fail_closed() {
        let current = actor(&["commerce.read"], &["crm"]);
        let missing = customer_sales_summary(
            &current,
            "customer-1",
            &mut Stub { facts: None },
            &mut Purchased(false),
            blocking(1),
        )
        .await;
        assert!(missing.is_err());
        let expired = customer_sales_summary(
            &current,
            "customer-1",
            &mut Stub { facts: None },
            &mut Purchased(false),
            blocking(10_000),
        )
        .await;
        assert!(expired.is_err());
        let unauthenticated = actor(&[], &["crm"]);
        let denied = customer_sales_summary(
            &unauthenticated,
            "customer-1",
            &mut Stub { facts: None },
            &mut Purchased(false),
            blocking(1),
        )
        .await;
        assert!(denied.is_err());
    }

    struct TierStub {
        seen: bool,
    }

    impl CustomerSalesSummaryRepository for TierStub {
        type Error = BusinessError;

        fn summary_facts<'a>(
            &'a mut self,
            _actor: &'a CustomerTimelineActor,
            _customer_id: &'a str,
            view: CustomerSalesSummaryView,
        ) -> CustomerTimelineFuture<'a, Option<(CustomerAccount, CustomerSalesSummaryFacts)>, BusinessError> {
            self.seen = view.purchase_enforced;
            Box::pin(async move {
                Ok(Some((
                    account(),
                    CustomerSalesSummaryFacts {
                        open_orders: 0,
                        next_followup: None,
                        open_opportunities: None,
                        open_support: None,
                    },
                )))
            })
        }
    }

    #[tokio::test]
    async fn purchase_tier_reaches_the_repository_view() {
        let current = actor(&["commerce.read"], &["crm"]);
        let mut stub = TierStub { seen: false };
        let summary = customer_sales_summary_with_purchase_tier(
            &current,
            "customer-1",
            &mut stub,
            &mut Purchased(false),
            true,
            blocking(1),
        )
        .await
        .expect("summary");
        assert!(stub.seen);
        assert_eq!(summary.open_orders, 0);
    }

    #[tokio::test]
    async fn plain_summary_defaults_to_purchase_enforcement() {
        let current = actor(&["commerce.read"], &["crm"]);
        let mut stub = TierStub { seen: false };
        customer_sales_summary(
            &current,
            "customer-1",
            &mut stub,
            &mut Purchased(false),
            blocking(1),
        )
        .await
        .expect("summary");
        assert!(stub.seen);
    }
}
