//! DRAFT — R7T8W31 consumer-mount sketch for lead sign-off. NOT APPLIED.
//! NOT compile-verified. Do not apply until lead decisions D1/D2 in
//! `../REPORT.md` §Draft package are settled.
//!
//! Intended mount: the Staff Task Files owner port
//! (`StaffTaskOwnerPort`), currently bound to fail-closed
//! `UnavailableFacts` in `attachment_dispatcher_ports.rs`. The port
//! implementation delegates to Operations `read_staff_task_owner`
//! (exact `StaffTaskOwnerFacts` projection) and backs its project
//! purchase witness with
//! `support_ticket_staff_task_purchase_access` from
//! `support_ticket_staff_task_origin` (project-then-work order, run
//! once from the first witness; the second witness is satisfied by
//! that combined call). `support_ticket_staff_task_origin_visible`
//! is deliberately not called here: the Files owner read already
//! 404s invisible rows via `TASK_NOT_FOUND`, and the visible helper's
//! Records-grant semantics belong to the separate Records source
//! consumer (no Rust consumer exists today; see REPORT.md B5/D3).
//!
//! SEAM: `resolve_ticket_context` always refuses with
//! `STAFF_TASK_FILES_OWNER_CONTEXT_UNRESOLVED`. The Files actor
//! carries only `{user_id, company_id}`; the ticket helpers and the
//! Operations actor additionally need the selected assignment,
//! role/permissions/modules, a `CommercialCatalogue`, project/work
//! `PackageEnforcementMode`s, the scheduled-release flag and `now`.
//! Until the lead picks how composition resolves that bundle
//! (identity read on the caller's connection vs actor widening),
//! this bind fails closed exactly like today's stub — never a grant.

#[cfg(feature = "existing-business")]
use crate::support_ticket_staff_task_origin::{
    SupportTicketStaffTaskInput, support_ticket_staff_task_purchase_access,
};
#[cfg(feature = "existing-business")]
use erpx_commercial_server::public::purchases::{
    CommercialCatalogue, PackageEnforcementMode,
};
#[cfg(feature = "existing-business")]
use erpx_files_server::public::staff_task_policy::{
    StaffTaskActor as FilesStaffTaskActor,
    StaffTaskOwnerFacts as FilesStaffTaskOwnerFacts, StaffTaskOwnerPort,
};
#[cfg(feature = "existing-business")]
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
#[cfg(feature = "existing-business")]
use erpx_operations_server::public::staff_task_owner::{
    StaffTaskOwnerDelegates, read_staff_task_owner,
};
#[cfg(feature = "existing-business")]
use erpx_operations_server::public::staff_tasks::{
    StaffTaskActor as OpsStaffTaskActor, StaffTaskFuture, TaskAccessFacts, TaskRow,
};
#[cfg(feature = "existing-business")]
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
#[cfg(feature = "existing-business")]
use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId, TimestampMillis};
#[cfg(feature = "existing-business")]
use sqlx::PgConnection;

/// Context bundle the ticket helpers need, resolved once per call.
#[cfg(feature = "existing-business")]
struct ResolvedTicketContext {
    current: AuthorizedWorkContext,
    catalogue: CommercialCatalogue,
    project_mode: PackageEnforcementMode,
    work_mode: PackageEnforcementMode,
    scheduled_release: bool,
    now: TimestampMillis,
}

#[cfg(feature = "existing-business")]
fn context_unresolved() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "STAFF_TASK_FILES_OWNER_CONTEXT_UNRESOLVED",
        "Staff Task Files owner requires the resolved Ticket context, which composition has not mounted.",
    )
}

#[cfg(feature = "existing-business")]
async fn resolve_ticket_context(
    _connection: &mut PgConnection,
    _actor: &FilesStaffTaskActor,
) -> Result<ResolvedTicketContext, BusinessError> {
    // TODO(lead D1): resolve AuthorizedWorkContext (selected
    // assignment/role/permissions), CommercialCatalogue source,
    // project/work package modes (cf. TicketAttachmentPackageModes
    // env precedent), scheduled_release source and now, on the
    // caller's connection. Refuse until then; never fabricate.
    Err(context_unresolved())
}

#[cfg(feature = "existing-business")]
struct TicketOwnerDelegates<'a> {
    resolved: &'a ResolvedTicketContext,
}

#[cfg(feature = "existing-business")]
fn scope_required(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

#[cfg(feature = "existing-business")]
impl StaffTaskOwnerDelegates for TicketOwnerDelegates<'_> {
    fn project_purchase_access<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        _actor: &'a OpsStaffTaskActor,
        task_id: &'a str,
    ) -> StaffTaskFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let connection = unit.ok_or_else(context_unresolved)?;
            let task = RecordId::new(task_id).map_err(|_| context_unresolved())?;
            // Combined Project-then-Work purchase, TS order.
            support_ticket_staff_task_purchase_access(
                connection,
                &self.resolved.current,
                SupportTicketStaffTaskInput {
                    catalogue: &self.resolved.catalogue,
                    project_mode: self.resolved.project_mode,
                    work_mode: self.resolved.work_mode,
                    scheduled_release: self.resolved.scheduled_release,
                    task: &task,
                    now: self.resolved.now,
                },
            )
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(business) => business,
                // DRAFT: persistence failures must not widen; the
                // commissioned impl maps them to the exact retained
                // unavailable error of the owning transaction.
                _ => context_unresolved(),
            })
        })
    }

    fn work_purchase_access<'a>(
        &'a mut self,
        _unit: Option<&'a mut PgConnection>,
        _actor: &'a OpsStaffTaskActor,
        _task_id: &'a str,
    ) -> StaffTaskFuture<'a, (), BusinessError> {
        // Already proven by the combined call above (lead to confirm
        // against read_staff_task_owner witness order at apply time).
        Box::pin(async move { Ok(()) })
    }

    // project_read_scope / work_read_scope / readable_post /
    // task_access_facts: keep the trait's named fail-closed defaults
    // (TASK_*_SOURCE_REQUIRED) until lead D2 settles fragment
    // extraction from the Rust scope structs and the Identity
    // same-person read. Do not override with fabricated fragments.

    fn task_access_facts<'a>(
        &'a mut self,
        _unit: Option<&'a mut PgConnection>,
        _actor: &'a OpsStaffTaskActor,
        _task: &'a TaskRow,
        _project_owner_id: Option<&'a str>,
    ) -> StaffTaskFuture<'a, TaskAccessFacts, BusinessError> {
        Box::pin(async move {
            Err(scope_required(
                "TASK_ACCESS_FACTS_SOURCE_REQUIRED",
                "Staff Work requires the current Identity same-person port, which composition has not mounted.",
            ))
        })
    }
}

/// Files Staff-task owner port bound over Operations' owner read.
#[cfg(feature = "existing-business")]
pub struct StaffTaskFilesOwnerBind;

#[cfg(feature = "existing-business")]
impl StaffTaskOwnerPort for StaffTaskFilesOwnerBind {
    fn staff_task_owner<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FilesStaffTaskActor,
        target_id: &'a str,
    ) -> PgWorkFuture<'a, FilesStaffTaskOwnerFacts, BusinessError> {
        Box::pin(async move {
            let resolved = resolve_ticket_context(connection, actor).await?;
            let ops_actor = OpsStaffTaskActor {
                user_id: actor.user_id.clone(),
                assignment_id: resolved.current.selection().assignment().id.as_str().to_string(),
                company_id: actor.company_id.clone(),
                branch_id: resolved.current.selection().workspace().branch_id.as_ref().map(|id| id.as_str().to_string()),
                department_id: resolved.current.selection().workspace().department_id.as_ref().map(|id| id.as_str().to_string()),
                permissions: resolved.current.command_iam_metadata().permissions.clone(),
                modules: resolved.current.modules().to_vec(),
                expires_at: resolved.current.expires_at(),
            };
            let mut delegates = TicketOwnerDelegates {
                resolved: &resolved,
            };
            let facts = read_staff_task_owner(connection, &mut delegates, &ops_actor, target_id)
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(business) => business,
                    _ => context_unresolved(),
                })?;
            Ok(FilesStaffTaskOwnerFacts {
                company_id: facts.company_id,
                branch_id: facts.branch_id,
                department_id: facts.department_id,
                version: facts.version,
                can_attach: facts.can_attach,
            })
        })
    }
}
