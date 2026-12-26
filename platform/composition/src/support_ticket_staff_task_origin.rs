//! Exact Staff Task origin authority on the Support Ticket attachment
//! transaction.
//!
//! TS parity chain: Ticket `sourceVisible` delegates a `staff_task`
//! `source_record_json` to Records `visibleSourceRecord`
//! (`modules/support/server/src/adapters/support-ticket-read.ts:21`), whose
//! `staff_task` branch requires `records.read`, the assignment grant, and
//! Operations `getTask` (`modules/records/server/src/application/source-record-policy.ts:30`),
//! which runs Project purchase, Work purchase, the Project and Work row
//! scopes, the participant row predicate, and linked-post readability
//! (`modules/operations/server/src/adapters/staff-task-read.ts:78`,
//! `modules/operations/server/src/application/staff-tasks.ts:203`).
//!
//! This module composes only committed Rust helpers on the caller's
//! Holding transaction: Project point purchase, Work point purchase
//! (including the scheduled Operations release and the `work.social`
//! classifier), the Records assignment-grant re-proof (the registered
//! `records_rd_source_policy_assignment_grant` plan, binds
//! `[assignment, company, user, role, now, now]`), the Operations
//! participant origin, the selected assignment Social post authority,
//! and the Project/Work row scopes. The grant re-proof is unconditional:
//! unlike the purchase and scope gates it is not skipped when both
//! package modes are `Disabled`, matching TS `taskGrant`. Both entries
//! run it first, in TS order: the purchase entry surfaces a stale grant
//! as `SOURCE_RECORD_NOT_FOUND` (the TS `taskGrant` 404) before any
//! purchase decision, while the visibility entry maps the same failure
//! to absence (`Ok(false)`), matching `visibleSourceRecord`.
//! Company derives from the selected work context, never from the
//! caller. A visible result never mints a persisted Ticket origin:
//! migration 1048 admits only typed POS, PMS and Asset Ticket sources
//! (`support_ticket_attachment_sources` maps `staff_task` to `None`), so
//! Ticket-kind admission stays with the Ticket policy. The caller owns
//! the transaction and its leases; `lock_staff_task_social_post_sources`
//! from `staff_task_social_post_authority` prepares the Social leases.

use crate::staff_task_record_project_policy::{
    project_task_purchase_access, project_task_read_scope,
};
use crate::staff_task_record_work_policy::{work_task_purchase_access, work_task_read_scope};
use crate::staff_task_social_post_authority::staff_task_social_post_authorized;
use erpx_commercial_server::public::purchases::{CommercialCatalogue, PackageEnforcementMode};
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_operations_server::public::staff_tasks::read_staff_task_record_origin;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, TimestampMillis,
};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

pub struct SupportTicketStaffTaskInput<'a> {
    pub catalogue: &'a CommercialCatalogue,
    pub project_mode: PackageEnforcementMode,
    pub work_mode: PackageEnforcementMode,
    pub scheduled_release: bool,
    pub task: &'a RecordId,
    pub now: TimestampMillis,
}

/// TS `taskGrant` (`records_rd_source_policy_assignment_grant`):
/// assignment active, principal active, role allows `records.read`.
/// Binds `[assignment, company, user, role, now, now]`, matching the
/// registered plan. Unconditional: not skipped in `Disabled` modes.
async fn assignment_granted(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    company: &CompanyId,
    now: TimestampMillis,
) -> Result<bool, Error> {
    let assignment = current.selection().assignment();
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM assignments g \
         WHERE g.id=$1 AND g.company_id=$2 AND g.user_id=$3 AND g.role=$4 \
           AND iam_assignment_active(g.id,$5) \
           AND iam_principal_active(g.user_id,g.company_id,$6) \
           AND iam_role_allows(g.role,g.company_id,'records.read'))",
    )
    .bind(assignment.id.as_str())
    .bind(company.as_str())
    .bind(current.user_id().as_str())
    .bind(&assignment.role)
    .bind(now.get())
    .bind(now.get())
    .fetch_one(&mut *connection)
    .await?)
}

/// Point admission for a Staff Task source on the Ticket transaction, in
/// the TS order: `records.read`, the assignment grant, then the
/// Project-then-Work purchases. A stale grant propagates as
/// `SOURCE_RECORD_NOT_FOUND` (the TS `taskGrant` 404) before any
/// purchase decision; purchase and selected-actor failures likewise
/// propagate as errors, never as a pass.
pub async fn support_ticket_staff_task_purchase_access(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    input: SupportTicketStaffTaskInput<'_>,
) -> Result<(), Error> {
    let SupportTicketStaffTaskInput {
        catalogue,
        project_mode,
        work_mode,
        scheduled_release,
        task,
        now,
    } = input;
    current.require_permission("records.read")?;
    let company = &current.selection().workspace().company_id;
    if !assignment_granted(connection, current, company, now).await? {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "SOURCE_RECORD_NOT_FOUND",
            "Source record is unavailable in this work scope.",
        )
        .into());
    }
    project_task_purchase_access(
        connection,
        current,
        catalogue,
        project_mode,
        task.as_str(),
        now,
    )
    .await?;
    work_task_purchase_access(
        connection,
        current,
        catalogue,
        work_mode,
        scheduled_release,
        task,
        now,
    )
    .await
}

/// Row visibility for the same source: the Records assignment grant,
/// then the Operations participant origin, then the Project and Work
/// row scopes (the Work scope applies the `work.social` history
/// classifier), then selected-assignment Social post authority when
/// the task has an origin post — the TS `getTask` order, where
/// `readablePost` runs last. A stale selected assignment is absence
/// (`Ok(false)`), matching TS `taskGrant` → 404 → hidden. No purchase
/// decision is made here a second time; call
/// [`support_ticket_staff_task_purchase_access`] first.
pub async fn support_ticket_staff_task_origin_visible(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    input: SupportTicketStaffTaskInput<'_>,
) -> Result<bool, Error> {
    let SupportTicketStaffTaskInput {
        catalogue,
        project_mode,
        work_mode,
        scheduled_release,
        task,
        now,
    } = input;
    current.require_permission("records.read")?;
    let company = &current.selection().workspace().company_id;
    if !assignment_granted(connection, current, company, now).await? {
        return Ok(false);
    }
    let Some(origin) =
        read_staff_task_record_origin(connection, company, task, current.user_id()).await?
    else {
        return Ok(false);
    };
    let project =
        project_task_read_scope(connection, current, catalogue, project_mode, now).await?;
    let work = work_task_read_scope(
        connection,
        current,
        catalogue,
        work_mode,
        scheduled_release,
        now,
    )
    .await?;
    if !project
        .allows_task_project(connection, origin.project_id.as_deref())
        .await?
    {
        return Ok(false);
    }
    if !work
        .allows_task(
            connection,
            task,
            origin.project_id.as_deref(),
            origin.template_id.as_deref(),
        )
        .await?
    {
        return Ok(false);
    }
    if let Some(post) = &origin.post_id {
        let post = RecordId::new(post.clone())?;
        let selected = &current.selection().assignment().id;
        if !staff_task_social_post_authorized(
            connection,
            company,
            current.user_id(),
            selected,
            &post,
            now,
        )
        .await?
        {
            return Ok(false);
        }
    }
    Ok(true)
}
