//! Staff Task Files owner port mount, reachable through
//! `StaffAttachmentDispatcherPorts::staff_task`
//! (`attachment_dispatcher_ports.rs`). The port implementation
//! delegates to Operations `read_staff_task_owner` (exact
//! `StaffTaskOwnerFacts` projection) on the caller's connection
//! and transaction. Purchase witnesses are the direct composition
//! ports `project_task_purchase_access` and
//! `work_task_purchase_access` (the TS `getTask` witnesses; the
//! Records-only `support_ticket_staff_task_purchase_access` gate
//! is not reused here), the readable-post witness is
//! `staff_task_social_post_authorized`, and same-person access
//! facts use Identity `same_person` plus Projects `staff_project`
//! exactly as the Operations application facts builder does. The
//! owner read 404s invisible rows via `TASK_NOT_FOUND`; no Files
//! `staff_tasks` statement is executed here.
//!
//! SEAM D1: `resolve_ticket_context` always refuses with
//! `STAFF_TASK_FILES_OWNER_CONTEXT_UNRESOLVED`. The Files actor
//! carries only `{user_id, company_id}` and `AuthorizedWorkContext`
//! is sealed (only the owning PG coordinator constructs it), so
//! composition cannot recover the selected assignment, role,
//! permissions/modules or expiry from the port actor alone. Exact
//! missing contract: an Identity-owner resolution of
//! `AuthorizedWorkContext` for `{user_id, company_id}` on the
//! caller's connection (or a widened Files actor carrying the
//! selected assignment), plus `current_package_catalogue()`,
//! project/work package modes, the scheduled-release flag and
//! `now` — precedents in `support_ticket_files_bind.rs`. Until
//! then this bind fails closed — never a grant.
//!
//! SEAM D2: `project_read_scope` / `work_read_scope` keep the
//! trait's named fail-closed defaults. Exact missing contract: a
//! Projects-owner Rust port returning the project read fragment
//! (mode-gated `projects_rd_fragment_task_purchase_head` plus the
//! `projects.tasks` history capability predicate, no binds) and
//! an Operations-owner Rust port returning the work read fragment
//! (actor-scope `EXISTS(...)` plus the Collaboration social read
//! scope, with its scalar binds), each as
//! `StaffTaskScopeFragment`. The composition boolean helpers
//! (`project_task_read_scope` / `work_task_read_scope`) return
//! per-row verdicts, not spliceable fragments, so they are not
//! substituted here.
//!
//! Known divergence (accepted, fail-closed): the TS Work purchase
//! witness probes the Collaboration social read policy per task
//! (`requireSocialSource`, 403 `WORK_TASK_SOURCE_UNAVAILABLE`)
//! before the purchase decision, including apps-disabled and
//! project tasks. The composed helper has no such probe; post-D2
//! the same scope in the owner row read surfaces the refusal as
//! `TASK_NOT_FOUND` instead. No grant differs.

#[cfg(feature = "existing-business")]
use crate::staff_task_record_project_policy::project_task_purchase_access;
#[cfg(feature = "existing-business")]
use crate::staff_task_record_work_policy::work_task_purchase_access;
#[cfg(feature = "existing-business")]
use crate::staff_task_social_post_authority::staff_task_social_post_authorized;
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
use erpx_identity_access_server::public::{
    effective_authority::AuthorizedWorkContext, staff_facts::same_person,
};
#[cfg(feature = "existing-business")]
use erpx_projects_server::public::staff_facts::staff_project;
#[cfg(feature = "existing-business")]
use erpx_operations_server::public::staff_task_owner::{
    StaffTaskOwnerDelegates, read_staff_task_owner,
};
#[cfg(feature = "existing-business")]
use erpx_operations_server::public::staff_tasks::{
    StaffTaskActor as OpsStaffTaskActor, StaffTaskFuture, TaskAccessFacts, TaskRow,
};
#[cfg(feature = "existing-business")]
use erpx_platform_runtime_server::public::postgres::{
    PersistenceError, PgTransactionError, PgWorkFuture,
};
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
fn persistence_unavailable(error: PersistenceError) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        error.code,
        "Staff Task Files owner persistence is unavailable.",
    )
}

#[cfg(feature = "existing-business")]
fn map_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(business) => business,
        PgTransactionError::Persistence(persistence) => persistence_unavailable(persistence),
    }
}

#[cfg(feature = "existing-business")]
fn same_actor(actor: &FilesStaffTaskActor, user_id: &str, company_id: &str) -> bool {
    actor.user_id == user_id && actor.company_id == company_id
}

#[cfg(feature = "existing-business")]
fn actor_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "STAFF_TASK_FILES_OWNER_ACTOR_MISMATCH",
        "Staff Task Files owner resolved a different actor than the port actor.",
    )
}

#[cfg(feature = "existing-business")]
fn work_task_id(task_id: &str) -> Option<RecordId> {
    RecordId::new(task_id).ok()
}

async fn resolve_ticket_context(
    _connection: &mut PgConnection,
    _actor: &FilesStaffTaskActor,
) -> Result<ResolvedTicketContext, BusinessError> {
    // D1: `AuthorizedWorkContext` is sealed and the Files actor
    // carries no selected assignment, so no supported resolution
    // exists from this port alone. Refuse until then; never
    // fabricate. See the module docs for the exact contract.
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
            let connection = unit.ok_or_else(|| {
                scope_required(
                    "TASK_PROJECT_PURCHASE_SOURCE_REQUIRED",
                    "Staff Work requires the current Projects purchase port, which composition has not mounted.",
                )
            })?;
            project_task_purchase_access(
                connection,
                &self.resolved.current,
                &self.resolved.catalogue,
                self.resolved.project_mode,
                task_id,
                self.resolved.now,
            )
            .await
            .map_err(map_business)
        })
    }

    fn work_purchase_access<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        _actor: &'a OpsStaffTaskActor,
        task_id: &'a str,
    ) -> StaffTaskFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let connection = unit.ok_or_else(|| {
                scope_required(
                    "TASK_WORK_PURCHASE_SOURCE_REQUIRED",
                    "Staff Work requires the current Work purchase port, which composition has not mounted.",
                )
            })?;
            let Some(task) = work_task_id(task_id) else {
                return Ok(());
            };
            work_task_purchase_access(
                connection,
                &self.resolved.current,
                &self.resolved.catalogue,
                self.resolved.work_mode,
                self.resolved.scheduled_release,
                &task,
                self.resolved.now,
            )
            .await
            .map_err(map_business)
        })
    }

    fn readable_post<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        _actor: &'a OpsStaffTaskActor,
        post_id: &'a str,
    ) -> StaffTaskFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let connection = unit.ok_or_else(|| {
                scope_required(
                    "TASK_READABLE_POST_SOURCE_REQUIRED",
                    "Staff Work requires the current Collaboration readable-post port, which composition has not mounted.",
                )
            })?;
            let post = RecordId::new(post_id).map_err(|_| {
                BusinessError::new(
                    FailureKind::NotFound,
                    "POST_NOT_FOUND",
                    "This post is unavailable.",
                )
            })?;
            let current = &self.resolved.current;
            let authorized = staff_task_social_post_authorized(
                connection,
                &current.selection().workspace().company_id,
                current.user_id(),
                &current.selection().assignment().id,
                &post,
                self.resolved.now,
            )
            .await
            .map_err(map_business)?;
            if authorized {
                Ok(())
            } else {
                Err(BusinessError::new(
                    FailureKind::NotFound,
                    "POST_NOT_FOUND",
                    "This post is unavailable.",
                ))
            }
        })
    }

    fn task_access_facts<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a OpsStaffTaskActor,
        task: &'a TaskRow,
        _project_owner_id: Option<&'a str>,
    ) -> StaffTaskFuture<'a, TaskAccessFacts, BusinessError> {
        Box::pin(async move {
            let connection = unit.ok_or_else(|| {
                scope_required(
                    "TASK_ACCESS_FACTS_SOURCE_REQUIRED",
                    "Staff Work requires the current Identity same-person port, which composition has not mounted.",
                )
            })?;
            let same_creator =
                same_person(connection, &actor.company_id, &actor.user_id, &task.creator_user_id)
                    .await?;
            let same_assignee =
                same_person(connection, &actor.company_id, &actor.user_id, &task.assignee_user_id)
                    .await?;
            let same_delegate = match task.active_delegate_user_id.as_deref() {
                Some(user) => {
                    same_person(connection, &actor.company_id, &actor.user_id, user).await?
                }
                None => false,
            };
            let same_project_owner = match task.project_id.as_deref() {
                Some(project_id) => {
                    match staff_project(connection, &actor.company_id, project_id).await? {
                        Some(project) => {
                            same_person(
                                connection,
                                &actor.company_id,
                                &actor.user_id,
                                &project.owner_user_id,
                            )
                            .await?
                        }
                        None => false,
                    }
                }
                None => false,
            };
            let mut approver = false;
            for user in task.approvers()? {
                if same_person(connection, &actor.company_id, &actor.user_id, &user).await? {
                    approver = true;
                    break;
                }
            }
            Ok(TaskAccessFacts {
                same_creator,
                same_assignee,
                same_delegate,
                same_project_owner,
                approver,
                project_member: false,
            })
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
            if !same_actor(
                actor,
                resolved.current.user_id().as_str(),
                resolved.current.selection().workspace().company_id.as_str(),
            ) {
                return Err(PgTransactionError::Business(actor_mismatch()));
            }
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
                .await?;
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

#[cfg(all(test, feature = "existing-business"))]
mod tests {
    use super::{
        FilesStaffTaskActor, PersistenceError, PgTransactionError, actor_mismatch, map_business,
        same_actor, work_task_id,
    };
    use erpx_platform_shared_server::public::{BusinessError, FailureKind};

    #[test]
    fn persistence_failures_keep_their_code() {
        let error = map_business(PgTransactionError::Persistence(
            PersistenceError::serialization_failure("PRE_SNAPSHOT_LOCK_CONTENDED"),
        ));
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "PRE_SNAPSHOT_LOCK_CONTENDED");
        let error = map_business(PgTransactionError::Persistence(
            PersistenceError::new("POSTGRES_OPERATION_FAILED"),
        ));
        assert_eq!(error.code, "POSTGRES_OPERATION_FAILED");
        assert_ne!(error.code, "STAFF_TASK_FILES_OWNER_CONTEXT_UNRESOLVED");
    }

    #[test]
    fn business_failures_pass_through_unchanged() {
        let business = BusinessError::new(
            FailureKind::Forbidden,
            "PACKAGE_REQUIRED",
            "This ordinary Work task requires its purchased capability or retained history.",
        );
        assert_eq!(
            map_business(PgTransactionError::Business(business.clone())),
            business
        );
    }

    #[test]
    fn outer_failures_keep_business_and_persistence_apart() {
        match PgTransactionError::Business(actor_mismatch()) {
            PgTransactionError::Business(business) => {
                assert_eq!(business.code, "STAFF_TASK_FILES_OWNER_ACTOR_MISMATCH");
                assert_eq!(business.kind, FailureKind::Unavailable);
            }
            PgTransactionError::Persistence(_) => {
                panic!("actor mismatch must stay a business failure")
            }
        }
        let error = PgTransactionError::<BusinessError>::Persistence(
            PersistenceError::serialization_failure("STAFF_TASK_OWNER_SER"),
        );
        assert!(matches!(error, PgTransactionError::Persistence(_)));
    }

    #[test]
    fn actor_must_match_the_resolved_context() {
        let actor = FilesStaffTaskActor {
            user_id: "user-1".to_owned(),
            company_id: "company-1".to_owned(),
        };
        assert!(same_actor(&actor, "user-1", "company-1"));
        assert!(!same_actor(&actor, "user-2", "company-1"));
        assert!(!same_actor(&actor, "user-1", "company-2"));
        assert_eq!(
            actor_mismatch().code,
            "STAFF_TASK_FILES_OWNER_ACTOR_MISMATCH"
        );
        assert_eq!(actor_mismatch().kind, FailureKind::Unavailable);
    }

    #[test]
    fn malformed_task_ids_are_deferred_to_the_row_read() {
        assert_eq!(work_task_id(""), None);
        assert_eq!(work_task_id("task\n1"), None);
        assert_eq!(work_task_id(&"x".repeat(201)), None);
        assert_eq!(
            work_task_id("task-1").map(|id| id.as_str().to_owned()),
            Some("task-1".to_owned())
        );
    }
}
