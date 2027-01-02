use super::{MarketingLeadRepository, begin, finish};
use crate::lead_candidates::domain::lead_candidate::{
    MarketingCampaignCreateInput, MarketingCommandReceipt, MarketingLeadActor, campaign_code_taken,
    readback_invalid,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use sqlx::PgConnection;

pub async fn create_campaign<R: MarketingLeadRepository + ?Sized>(
    actor: &MarketingLeadActor,
    input: &MarketingCampaignCreateInput,
    key: &str,
    repository: &mut R,
    c: &mut PgConnection,
    now: TimestampMillis,
) -> Result<MarketingCommandReceipt, PgTransactionError<BusinessError>> {
    actor.require_write(now)?;
    input.validate()?;
    let id = format!("campaign-{key}");
    let identity = serde_json::json!({
        "operation": "marketing.campaign.create",
        "actor": actor.user_id,
        "company": actor.company_id,
        "code": input.code(),
        "name": input.name(),
    })
    .to_string();
    let start = begin(
        repository,
        c,
        actor,
        key,
        &identity,
        "marketing.campaign.create",
        &id,
        now,
    )
    .await?;
    if let Some(prior) = start.prior {
        return Ok(prior);
    }
    if !repository
        .campaign_create(c, &id, actor, input, now.get())
        .await?
    {
        return Err(campaign_code_taken().into());
    }
    let readback = repository
        .campaign_readback(c, &actor.company_id, &id)
        .await?
        .ok_or_else(readback_invalid)?;
    if readback.code != input.code() || readback.name != input.name() || readback.version != 1 {
        return Err(readback_invalid().into());
    }
    let receipt = MarketingCommandReceipt {
        id: id.clone(),
        status: String::new(),
        version: 1,
        crm_lead_id: None,
        code: Some(readback.code),
        name: Some(readback.name),
    };
    finish(
        repository,
        c,
        actor,
        key,
        "marketing.campaign.create",
        "marketing_campaign",
        &id,
        "created",
        1,
        &start.request_hash,
        &receipt,
        now,
    )
    .await?;
    Ok(receipt)
}
