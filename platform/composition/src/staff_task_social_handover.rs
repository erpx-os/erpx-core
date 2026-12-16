//! Read the linked Support Staff Task handover sources on the Holding unit.

use erpx_operations_server::public::record_source::read_social_task_source;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, RecordId, UserId};
use sqlx::PgConnection;

/// Requires the owner source leases and an already eligible post audience
/// assignment. Non-handover posts carry no task/project source condition.
pub async fn handover_sources_visible(
    connection: &mut PgConnection,
    company: &CompanyId,
    user: &UserId,
    post: &RecordId,
) -> Result<bool, PgTransactionError<BusinessError>> {
    let sources: Vec<(String, String)> = sqlx::query_as(
        "SELECT s.source_kind,s.source_id
         FROM social_posts p JOIN social_post_sources s ON s.post_id=p.id
         WHERE p.id=$1 AND p.company_id=$2 AND (p.purpose='handover' OR p.purpose IS NULL)
           AND s.source_kind IN ('staff_task','staff_project')
         ORDER BY s.ordinal",
    )
    .bind(post.as_str())
    .bind(company.as_str())
    .fetch_all(&mut *connection)
    .await?;

    let now: i64 =
        sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint")
            .fetch_one(&mut *connection)
            .await?;
    for (kind, id) in sources {
        let readable = if kind == "staff_task" {
            read_social_task_source(connection, company, &id, user.as_str(), now)
                .await?
                .is_some_and(|task| task.handover_participant)
        } else {
            sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM staff_projects p WHERE p.id=$1 AND p.company_id=$2
                  AND (iam_same_person(p.owner_user_id,$3,p.company_id)
                    OR EXISTS(SELECT 1 FROM staff_project_members m
                              WHERE m.project_id=p.id AND m.user_id=$3)))",
            )
            .bind(&id)
            .bind(company.as_str())
            .bind(user.as_str())
            .fetch_one(&mut *connection)
            .await?
        };
        if !readable {
            return Ok(false);
        }
    }
    Ok(true)
}
