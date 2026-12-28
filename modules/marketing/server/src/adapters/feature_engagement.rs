use crate::adapters::lead_candidate_use_cases::{
    MarketingLeadRepository, record_engagement as record_candidate_engagement,
};
use crate::domain::feature_engagement::{
    EngagementTimelinePage, EngagementTimelineQuery, RecordEngagementCommand,
    engagement_timeline_page,
};
use crate::domain::lead_candidate::{
    HISTORY_LIMIT, MarketingCommandReceipt, MarketingLeadActor, candidate_not_found,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use sqlx::PgConnection;

pub async fn engagement_timeline<R: MarketingLeadRepository + ?Sized>(
    actor: &MarketingLeadActor,
    query: &EngagementTimelineQuery,
    repository: &mut R,
    connection: &mut PgConnection,
    now: TimestampMillis,
) -> Result<EngagementTimelinePage, PgTransactionError<BusinessError>> {
    query.validate()?;
    actor.require_read(now)?;
    repository.ready(connection).await?;
    let candidate = repository
        .candidate(connection, actor, &query.candidate_id, false)
        .await?
        .ok_or_else(candidate_not_found)?;
    candidate.validate(actor)?;
    let history = repository
        .history(connection, &query.candidate_id, HISTORY_LIMIT + 1)
        .await?;
    let page = engagement_timeline_page(&candidate, history, query)?;
    Ok(page)
}

pub async fn record_engagement<R: MarketingLeadRepository + ?Sized>(
    actor: &MarketingLeadActor,
    candidate_id: &str,
    command: &RecordEngagementCommand,
    key: &str,
    repository: &mut R,
    connection: &mut PgConnection,
    now: TimestampMillis,
) -> Result<MarketingCommandReceipt, PgTransactionError<BusinessError>> {
    command.validate()?;
    let input = command.action_input();
    let receipt = record_candidate_engagement(
        actor,
        candidate_id,
        &input,
        key,
        repository,
        connection,
        now,
    )
    .await?;
    Ok(receipt)
}
