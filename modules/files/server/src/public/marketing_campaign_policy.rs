//! Files-owned Marketing-campaign attachment policy and composition
//! port.
//!
//! Pure decisions live in `domain::marketing_campaign_policy`; the
//! owner fact read is the application port below, supplied by
//! composition on the caller's connection. Nothing here grants
//! authority by itself: the port implementation must execute the
//! registered Marketing attachment-fact read
//! (`RD_ATTACHMENT_FACT_CAMPAIGN`) with its exact binds
//! `(target_id, company_id)`, and the caller must still validate
//! the registered Files policy entry. The Marketing attachment
//! purchase witness remains composition's responsibility.
//! `authorize_marketing_campaign_attachment_target` returns
//! `Ok(None)` outside `marketing_campaign` so composition can fall
//! through to the next branch, exactly as in TypeScript.
use crate::application::marketing_campaign_policy::{MarketingCampaignFactsReadPort, MarketingCampaignFactsReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::marketing_campaign_policy::{
    authorize_marketing_campaign_attachment_target,
};
pub use crate::domain::marketing_campaign_policy::Operation as MarketingCampaignOperation;
pub use crate::domain::marketing_campaign_policy::{
    MARKETING_MODULE, MarketingCampaignActor, MarketingCampaignFacts, MarketingCampaignScope,
    MarketingCampaignTargetKind, marketing_campaign_precheck,
    marketing_campaign_required_permission, marketing_campaign_scope, target_kind,
};

pub trait MarketingCampaignFactsPort: Sync {
    fn read_marketing_campaign<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<MarketingCampaignFacts>, BusinessError>;
    fn bind_marketing_campaign_facts<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundMarketingCampaignFacts<'c, Self>
    where
        Self: Sized,
    {
        BoundMarketingCampaignFacts { port: self, c }
    }

}

pub struct BoundMarketingCampaignFacts<'c, T: MarketingCampaignFactsPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: MarketingCampaignFactsPort> MarketingCampaignFactsReadPort<PgTransactionError<BusinessError>> for BoundMarketingCampaignFacts<'_, T> {
    fn read_marketing_campaign<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> MarketingCampaignFactsReadFuture<'a, Option<MarketingCampaignFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.read_marketing_campaign(connection, target_id, company_id)
                .await
        })
    }
}
