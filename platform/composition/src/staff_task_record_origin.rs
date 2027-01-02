//! Staff Task Records origin for the separate Staff Task Files owner.
//!
//! A Staff Task is never a persisted Support Ticket source: Holding
//! constraint `support_ticket_source_kind` (migration 1048) admits only
//! typed `pos_sale`, `pms_record` and `asset` Ticket origins. This module
//! composes origin visibility only for the Staff Task Files owner
//! (`targetType=staff_task`), applying the existing native prerequisites
//! on the caller's serializable Holding transaction: the Operations
//! participant predicate, Project purchase and row visibility, Work
//! purchase and row visibility (including the `work.social` classifier),
//! and, for a linked origin post, `staff_task_social_post_authority`
//! (composed, not duplicated). Company isolation derives from the
//! selected work context, never from a caller-supplied company.

use crate::staff_task_record_project_policy::{
    project_task_purchase_access, project_task_read_scope,
};
use crate::staff_task_record_work_policy::{work_task_purchase_access, work_task_read_scope};
use crate::staff_task_social_post_authority::staff_task_social_post_authorized;
use erpx_commercial_server::public::purchases::{CommercialCatalogue, PackageEnforcementMode};
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_operations_server::public::staff_tasks::{
    StaffTaskRecordOrigin, read_staff_task_record_origin,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, RecordId, SourceRecordKind, TimestampMillis,
};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

/// Whether `kind` may be a persisted Ticket source (migration 1048).
/// `StaffTask` is deliberately excluded.
pub const fn ticket_kind_admissible(kind: SourceRecordKind) -> bool {
    matches!(
        kind,
        SourceRecordKind::PosSale | SourceRecordKind::PmsRecord | SourceRecordKind::Asset
    )
}

pub struct StaffTaskRecordOriginRequest<'a> {
    pub catalogue: &'a CommercialCatalogue,
    pub project_mode: PackageEnforcementMode,
    pub work_mode: PackageEnforcementMode,
    pub scheduled_release: bool,
    pub task: &'a RecordId,
    pub now: TimestampMillis,
}

/// Point admission for the Staff Task Files owner, in the documented
/// Project-then-Work order. Returns the participant origin, or `None`
/// when the caller is not a Records participant of the task in the
/// selected Company. Purchase and selected-actor failures propagate as
/// errors from the owner gates, never as `None`.
pub async fn staff_task_record_origin(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    request: StaffTaskRecordOriginRequest<'_>,
) -> Result<Option<StaffTaskRecordOrigin>, Error> {
    let StaffTaskRecordOriginRequest {
        catalogue,
        project_mode,
        work_mode,
        scheduled_release,
        task,
        now,
    } = request;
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
    .await?;
    let company = &current.selection().workspace().company_id;
    read_staff_task_record_origin(connection, company, task, current.user_id()).await
}

/// Row visibility for the same owner: participant origin, then linked
/// Social post authority when the task has an origin post, then the
/// Project and Work row scopes. No purchase decision is made here a
/// second time; history and selected-actor currency remain the owner
/// scope gates. A visible result never mints a Ticket origin.
pub async fn staff_task_record_origin_visible(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    request: StaffTaskRecordOriginRequest<'_>,
) -> Result<bool, Error> {
    let StaffTaskRecordOriginRequest {
        catalogue,
        project_mode,
        work_mode,
        scheduled_release,
        task,
        now,
    } = request;
    let company = &current.selection().workspace().company_id;
    let Some(origin) =
        read_staff_task_record_origin(connection, company, task, current.user_id()).await?
    else {
        return Ok(false);
    };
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
    work.allows_task(
        connection,
        task,
        origin.project_id.as_deref(),
        origin.template_id.as_deref(),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticket_kinds_match_migration_1048() {
        for kind in [
            SourceRecordKind::PosSale,
            SourceRecordKind::PmsRecord,
            SourceRecordKind::Asset,
        ] {
            assert!(ticket_kind_admissible(kind), "{kind:?}");
        }
        for kind in [
            SourceRecordKind::StaffTask,
            SourceRecordKind::SupportTicket,
            SourceRecordKind::CommerceOrder,
            SourceRecordKind::FieldServiceOrder,
            SourceRecordKind::MaintenancePlan,
            SourceRecordKind::MaintenanceWork,
        ] {
            assert!(!ticket_kind_admissible(kind), "{kind:?}");
        }
    }
}
