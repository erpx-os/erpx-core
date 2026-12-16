use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, RecordId};
use sqlx::{Connection, PgConnection};

/// Classifies the persisted Social origin on the caller's Holding transaction.
/// Conversation visibility, selected work authority and package history are
/// separate decisions made by the caller.
///
/// Pre-snapshot fencing for this classifier covers `social_task_origins`,
/// `social_posts`, `social_post_sources`, `command_receipts`, `staff_tasks`,
/// `staff_projects`, `pms_records`, `pms_properties`, `pms_transfer_requests`,
/// and `pms_charge_corrections`. The surrounding transaction owns lease order.
pub async fn work_task_requires_paid_social(
    connection: &mut PgConnection,
    company: &CompanyId,
    task: &RecordId,
) -> Result<bool, PgTransactionError<BusinessError>> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("WORK_TASK_SOCIAL_TRANSACTION_REQUIRED").into());
    }
    Ok(sqlx::query_scalar(PAID_SOCIAL_SQL)
        .bind(task.as_str())
        .bind(company.as_str())
        .fetch_one(connection)
        .await?)
}

const PAID_SOCIAL_SQL: &str = r#"
WITH posts AS (
    SELECT post.*
    FROM social_task_origins origin
    JOIN social_posts post ON post.id=origin.post_id
    WHERE origin.task_id=$1 AND post.company_id=$2
)
SELECT COALESCE(bool_or(
    post.kind<>'system'
    AND NOT (
        post.purpose='handover'
        AND post.audience_kind='participants'
        AND EXISTS (
            SELECT 1 FROM command_receipts receipt
            WHERE receipt.operation='work.handover.publish'
              AND receipt.record_id=post.id
              AND receipt.actor_id=post.author_id
              AND receipt.authority_json::jsonb->>'companyId'=post.company_id
              AND receipt.result_json::jsonb->>'id'=post.id
              AND receipt.result_json::jsonb->'sourceBindings'=(
                  SELECT COALESCE(jsonb_agg(
                      jsonb_build_object('kind', source.source_kind, 'id', source.source_id)
                      ORDER BY source.ordinal
                  ), '[]'::jsonb)
                  FROM social_post_sources source WHERE source.post_id=post.id
              )
        )
    )
    AND (
        NOT EXISTS (SELECT 1 FROM social_post_sources source WHERE source.post_id=post.id)
        OR EXISTS (
            SELECT 1 FROM social_post_sources source
            WHERE source.post_id=post.id
            AND NOT (
                (source.source_kind='staff_project' AND EXISTS (
                    SELECT 1 FROM staff_projects project
                    WHERE project.id=source.source_id AND project.company_id=post.company_id
                ))
                OR (source.source_kind='staff_task' AND EXISTS (
                    SELECT 1 FROM staff_tasks task
                    JOIN staff_projects project ON project.id=task.project_id AND project.company_id=task.company_id
                    WHERE task.id=source.source_id AND task.company_id=post.company_id
                ))
                OR (source.source_kind='pms_record' AND EXISTS (
                    SELECT 1 FROM pms_records record
                    JOIN pms_properties property ON property.id=record.property_id
                    WHERE record.id=source.source_id AND property.company_id=post.company_id
                    UNION ALL
                    SELECT 1 FROM pms_transfer_requests transfer
                    JOIN pms_properties property ON property.id=transfer.property_id AND property.company_id=transfer.company_id
                    WHERE transfer.id=source.source_id AND property.company_id=post.company_id
                    UNION ALL
                    SELECT 1 FROM pms_charge_corrections correction
                    JOIN pms_properties property ON property.id=correction.property_id AND property.company_id=correction.company_id
                    WHERE correction.id=source.source_id AND property.company_id=post.company_id
                ))
            )
        )
    )
), false)
FROM posts post
"#;
