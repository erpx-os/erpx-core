use crate::lead_candidates::adapters::lead_candidate_use_cases::{
    MarketingLeadRepository, record_engagement as record_candidate_engagement,
};
use crate::engagement::domain::feature_engagement::{
    CampaignCostFact, EngagementRoi, EngagementTimelinePage, EngagementTimelineQuery,
    RecordEngagementCommand, candidate_campaign_id, engagement_roi,
    engagement_timeline_page_with_roi,
};
use crate::lead_candidates::domain::lead_candidate::{
    HISTORY_LIMIT, MarketingCommandReceipt, MarketingLeadActor, candidate_not_found,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use sqlx::{PgConnection, Row};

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
    let roi = engagement_roi_readback(&candidate, connection).await?;
    let page = engagement_timeline_page_with_roi(&candidate, history, query, roi)?;
    Ok(page)
}

async fn engagement_roi_readback(
    candidate: &crate::lead_candidates::domain::lead_candidate::MarketingLeadCandidateRow,
    connection: &mut PgConnection,
) -> Result<Option<EngagementRoi>, PgTransactionError<BusinessError>> {
    let Some(campaign_id) = candidate_campaign_id(candidate)? else {
        return Ok(None);
    };
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM marketing_campaigns WHERE id=$1 AND company_id=$2)",
    )
    .bind(&campaign_id)
    .bind(&candidate.company_id)
    .fetch_one(&mut *connection)
    .await?;
    if !exists {
        return Err(crate::lead_candidates::domain::lead_candidate::source_invalid().into());
    }
    let rows = sqlx::query(
        "SELECT COALESCE(l.debit_minor-l.credit_minor,0) AS amount_minor,COALESCE(j.currency,'') AS currency,\
         COALESCE(l.id IS NOT NULL AND j.id IS NOT NULL AND j.company_id=cost.company_id AND acc.id IS NOT NULL AND acc.company_id=j.company_id AND acc.chart_id=j.chart_id AND acc.category='expense' AND l.debit_minor>l.credit_minor,false) AS valid \
         FROM marketing_campaign_costs cost \
         LEFT JOIN finance_journal_lines l ON l.id=cost.journal_line_id \
         LEFT JOIN (SELECT journal.id,journal.company_id,journal.chart_id,journal.currency FROM finance_journals journal JOIN finance_charts chart ON chart.id=journal.chart_id AND chart.company_id=journal.company_id WHERE journal.status='posted' AND journal.source_type<>'book_projection' \
         AND NOT EXISTS(SELECT 1 FROM finance_book_postings secondary WHERE secondary.secondary_journal_id=journal.id) \
         AND (SELECT count(*) FROM finance_journal_lines line WHERE line.journal_id=journal.id)>=2 \
         AND (SELECT sum(line.debit_minor-line.credit_minor) FROM finance_journal_lines line WHERE line.journal_id=journal.id)=0 \
         AND NOT EXISTS(SELECT 1 FROM finance_journal_lines line LEFT JOIN finance_accounts account ON account.id=line.account_id AND account.company_id=journal.company_id AND account.chart_id=journal.chart_id WHERE line.journal_id=journal.id AND account.id IS NULL) \
         AND NOT EXISTS(SELECT 1 FROM finance_book_postings book LEFT JOIN finance_journals secondary ON secondary.id=book.secondary_journal_id LEFT JOIN finance_book_rules rule ON rule.id=book.rule_id WHERE book.primary_journal_id=journal.id AND (book.company_id<>journal.company_id OR secondary.company_id IS DISTINCT FROM journal.company_id OR secondary.status IS DISTINCT FROM 'posted' OR rule.company_id IS DISTINCT FROM journal.company_id OR rule.status IS DISTINCT FROM 'approved' OR rule.reviewed_by IS NULL OR rule.reviewed_by=rule.prepared_by OR rule.primary_chart_id<>journal.chart_id OR rule.secondary_chart_id<>secondary.chart_id OR secondary.currency<>journal.currency OR secondary.source_type<>'book_projection' OR secondary.source_id<>journal.id OR (SELECT count(*) FROM finance_journal_lines line WHERE line.journal_id=secondary.id)<>(SELECT count(*) FROM finance_journal_lines line WHERE line.journal_id=journal.id) OR EXISTS(SELECT 1 FROM finance_journal_lines original LEFT JOIN finance_book_account_mappings mapping ON mapping.rule_id=rule.id AND mapping.primary_account_id=original.account_id LEFT JOIN finance_journal_lines projected ON projected.journal_id=secondary.id AND projected.ordinal=original.ordinal LEFT JOIN finance_accounts account ON account.id=projected.account_id AND account.company_id=journal.company_id AND account.chart_id=secondary.chart_id WHERE original.journal_id=journal.id AND (mapping.secondary_account_id IS NULL OR projected.id IS NULL OR projected.account_id<>mapping.secondary_account_id OR account.id IS NULL OR (projected.debit_minor,projected.credit_minor,projected.base_debit_minor,projected.base_credit_minor) IS DISTINCT FROM (original.debit_minor,original.credit_minor,original.base_debit_minor,original.base_credit_minor)))))) j \
         ON j.id=l.journal_id AND j.company_id=cost.company_id \
         LEFT JOIN finance_accounts acc ON acc.id=l.account_id \
         WHERE cost.company_id=$1 AND cost.campaign_id=$2 ORDER BY cost.id",
    )
    .bind(&candidate.company_id)
    .bind(&campaign_id)
    .fetch_all(&mut *connection)
    .await?;
    let costs = rows
        .iter()
        .map(|row| -> Result<CampaignCostFact, sqlx::Error> {
            Ok(CampaignCostFact {
                amount_minor: row.try_get("amount_minor")?,
                currency: row.try_get("currency")?,
                valid: row.try_get("valid")?,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(engagement_roi(&costs)?)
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
