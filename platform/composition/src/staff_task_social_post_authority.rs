//! Exact Staff Task linked Social post authority for the Staff Task Files
//! read unit.
//!
//! Composes the three owner gates on the caller's Holding transaction:
//! published-post audience assignments (Collaboration
//! `staff_task_post_audience_assignments`, including its fence that a
//! `pms_record`-linked post is admissible only under the selected
//! assignment), every linked `pms_record` source readable under a
//! candidate assignment (PMS `read_pms_social_linked_sources`), and
//! handover `staff_task`/`staff_project` sources
//! (`handover_sources_visible`). Purchased history and selected-actor
//! currency remain caller gates: the classifier port documents them as
//! "separate decisions made by the caller", and the Staff Task record
//! Work policy already applies the `work.social` history check.
//!
//! The caller owns the transaction and its source leases;
//! [`lock_staff_task_social_post_sources`] prepares the social, project
//! and PMS leases before the first data snapshot, in the TS order used
//! by the task-attachment read/purchase units.

use crate::staff_task_social_handover::handover_sources_visible;
use erpx_collaboration_server::public::staff_facts::staff_task_post_audience_assignments;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, RecordId, TimestampMillis, UserId,
};
use erpx_pms_server::public::record_source::read_pms_social_linked_sources;
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

/// TS `workTaskSocialSourceLocks` native statement
/// (`collaboration_lock_work_task_social_sources`).
pub const SOCIAL_SOURCE_LOCK: &str = "LOCK TABLE social_posts,social_comments,social_post_sources,social_post_revisions,social_task_origins IN SHARE ROW EXCLUSIVE MODE";
/// TS `workTaskSocialAudienceSourceLocks` native statement
/// (`collaboration_lock_work_task_social_audience`).
pub const AUDIENCE_LOCK: &str = "LOCK TABLE messaging_teams,messaging_team_members IN SHARE MODE";
/// TS `projectSocialSourceReadLocks` native statement
/// (`projects_lock_project_members_share`).
pub const PROJECT_LOCK: &str = "LOCK TABLE staff_projects,staff_project_members IN SHARE MODE";
/// TS `socialPmsSourceReadLocks` native statement (`pms_lock_social_sources`).
pub const PMS_LOCK: &str = "LOCK TABLE pms_records,pms_properties,pms_transfer_requests,pms_charge_corrections IN SHARE MODE";

const LOCKS: &[&str] = &[SOCIAL_SOURCE_LOCK, AUDIENCE_LOCK, PROJECT_LOCK, PMS_LOCK];

/// Lease the social/project/PMS sources before the first Holding snapshot.
/// The TS-exact statements are executed with a NOWAIT suffix (the
/// `supplier_bill_attachment_leases` pattern) so contention surfaces as
/// 55P03, which `pre_snapshot_lock_conflict` maps to the retryable
/// `PRE_SNAPSHOT_LOCK_CONTENDED` code instead of blocking.
pub async fn lock_staff_task_social_post_sources(
    connection: &mut PgConnection,
) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("STAFF_TASK_SOCIAL_POST_TRANSACTION_REQUIRED").into());
    }
    for statement in LOCKS {
        let nonblocking = format!("{statement} NOWAIT");
        sqlx::query(sqlx::AssertSqlSafe(nonblocking.as_str()))
            .execute(&mut *connection)
            .await
            .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    }
    Ok(())
}

/// The assignments under which the caller may treat this linked post as
/// visible: published and audience-admissible for `user` in `company`,
/// every linked PMS source readable under that assignment, and every
/// handover source readable by the user. An empty result is a denial,
/// never an error; Company/branch/department isolation is enforced by
/// the owner predicates, which bind `company` on every source query.
pub async fn staff_task_social_post_assignments(
    connection: &mut PgConnection,
    company: &CompanyId,
    user: &UserId,
    selected: &AssignmentId,
    post: &RecordId,
    now: TimestampMillis,
) -> Result<Vec<AssignmentId>, Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("STAFF_TASK_SOCIAL_POST_TRANSACTION_REQUIRED").into());
    }
    let candidates =
        staff_task_post_audience_assignments(connection, company, user, selected, post, now)
            .await?;
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    if !handover_sources_visible(connection, company, user, post).await? {
        return Ok(Vec::new());
    }
    let pms_sources: Vec<String> = sqlx::query_scalar(
        "SELECT s.source_id FROM social_post_sources s \
         JOIN social_posts p ON p.id=s.post_id \
         WHERE s.post_id=$1 AND p.company_id=$2 AND s.source_kind='pms_record' \
         ORDER BY s.ordinal",
    )
    .bind(post.as_str())
    .bind(company.as_str())
    .fetch_all(&mut *connection)
    .await?;
    let mut eligible = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        let assignment = AssignmentId::new(candidate)?;
        let mut readable = true;
        for source in &pms_sources {
            let source_id = RecordId::new(source.clone())?;
            let rows =
                read_pms_social_linked_sources(connection, company, &source_id, user, &assignment)
                    .await?;
            if !rows.iter().any(|row| row.readable) {
                readable = false;
                break;
            }
        }
        if readable {
            eligible.push(assignment);
        }
    }
    Ok(eligible)
}

/// Whether any assignment admits the user to this linked post. Purchased
/// history and selected-actor currency remain caller gates.
pub async fn staff_task_social_post_authorized(
    connection: &mut PgConnection,
    company: &CompanyId,
    user: &UserId,
    selected: &AssignmentId,
    post: &RecordId,
    now: TimestampMillis,
) -> Result<bool, Error> {
    Ok(
        !staff_task_social_post_assignments(connection, company, user, selected, post, now)
            .await?
            .is_empty(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_are_the_ts_native_statements_in_ts_order() {
        assert_eq!(
            LOCKS,
            &[
                "LOCK TABLE social_posts,social_comments,social_post_sources,social_post_revisions,social_task_origins IN SHARE ROW EXCLUSIVE MODE",
                "LOCK TABLE messaging_teams,messaging_team_members IN SHARE MODE",
                "LOCK TABLE staff_projects,staff_project_members IN SHARE MODE",
                "LOCK TABLE pms_records,pms_properties,pms_transfer_requests,pms_charge_corrections IN SHARE MODE",
            ]
        );
    }
}
