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
//! Known divergence (accepted, fail-closed): the TS Work purchase
//! witness probes the Collaboration social read policy per task
//! (`requireSocialSource`, 403 `WORK_TASK_SOURCE_UNAVAILABLE`)
//! before the purchase decision, including apps-disabled and
//! project tasks. The composed helper has no such probe; post-D2
//! the same scope in the owner row read surfaces the refusal as
//! `TASK_NOT_FOUND` instead. No grant differs.

#[cfg(feature = "existing-business")]
use crate::staff_task_record_project_policy::{
    project_task_purchase_access, project_task_read_scope,
};
#[cfg(feature = "existing-business")]
use crate::staff_task_record_work_policy::{work_task_purchase_access, work_task_read_scope};
#[cfg(feature = "existing-business")]
use crate::staff_task_social_post_authority::staff_task_social_post_authorized;
#[cfg(feature = "existing-business")]
use erpx_collaboration_server::public::work_task_social_scope::{
    WorkTaskSocialScopeViewer, work_task_social_scope,
};
#[cfg(feature = "existing-business")]
use erpx_commercial_server::public::owner_read::{
    PURCHASE_CAPABILITY_PREDICATE_EVAL, plan_dynamic,
};
#[cfg(feature = "existing-business")]
use erpx_commercial_server::public::purchases::{
    CommercialCatalogue, PackageEnforcementMode, current_package_catalogue,
};
#[cfg(feature = "existing-business")]
use erpx_files_server::public::staff_task_policy::{
    StaffTaskActor as FilesStaffTaskActor,
    StaffTaskOwnerFacts as FilesStaffTaskOwnerFacts, StaffTaskOwnerPort,
};
#[cfg(feature = "existing-business")]
use erpx_identity_access_server::public::{
    effective_authority::{
        AuthorizedWorkContext, WorkAuthorizationRequest, WorkPermissionRequirement,
        resolve_authorized_work_context,
    },
    staff_facts::same_person,
    work_context::WorkContextRequest,
};
#[cfg(feature = "existing-business")]
use erpx_projects_server::public::native_read_sql::{
    RD_FRAGMENT_TASK_PURCHASE_HEAD, read_statement,
};
#[cfg(feature = "existing-business")]
use erpx_projects_server::public::staff_facts::staff_project;
#[cfg(feature = "existing-business")]
use erpx_operations_server::public::staff_task_owner::{
    StaffTaskOwnerDelegates, StaffTaskScopeFragment, read_staff_task_owner,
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
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, HoldingId, RecordId, TimestampMillis, UserId,
};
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

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(feature = "existing-business")]
fn work_request(actor: &FilesStaffTaskActor) -> Result<WorkContextRequest, BusinessError> {
    Ok(WorkContextRequest {
        holding_id: HoldingId::new(actor.holding_id.clone()).map_err(|_| context_unresolved())?,
        company_id: CompanyId::new(actor.company_id.clone())
            .map_err(|_| context_unresolved())?,
        branch_slug: actor.branch_slug.clone(),
        department_slug: actor.department_slug.clone(),
        session_id: RecordId::new(actor.session_id.clone()).map_err(|_| context_unresolved())?,
        user_id: UserId::new(actor.user_id.clone()).map_err(|_| context_unresolved())?,
        session_expires_at: actor.expires_at,
        expected: None,
        mutation: false,
    })
}

async fn resolve_ticket_context(
    connection: &mut PgConnection,
    actor: &FilesStaffTaskActor,
) -> Result<ResolvedTicketContext, BusinessError> {
    let now = TimestampMillis::new(now_millis());
    let request = work_request(actor)?;
    let access = WorkAuthorizationRequest {
        permission: WorkPermissionRequirement::SelectedAssignment,
        module: None,
        destination: "staff-tasks".to_owned(),
        api: true,
    };
    let current =
        resolve_authorized_work_context(connection, &request, &access, now.get())
            .await
            .map_err(map_business)?;
    let catalogue = current_package_catalogue()?;
    let project_mode = crate::work_probe::package_mode("ERPX_PROJECTS_PACKAGE_ENFORCEMENT")?;
    let work_mode = crate::work_probe::package_mode("ERPX_APPS_PACKAGE_ENFORCEMENT")?;
    let scheduled_release = if work_mode == PackageEnforcementMode::Disabled {
        false
    } else {
        let company =
            CompanyId::new(actor.company_id.clone()).map_err(|_| context_unresolved())?;
        crate::messaging_attachment_history::scheduled_pilot_module_released(
            connection,
            &company,
            "operations",
            now,
        )
        .await
        .map_err(map_business)?
    };
    Ok(ResolvedTicketContext {
        current,
        catalogue,
        project_mode,
        work_mode,
        scheduled_release,
        now,
    })
}

#[cfg(feature = "existing-business")]
fn project_fragment(
    mode: PackageEnforcementMode,
) -> Result<StaffTaskScopeFragment, BusinessError> {
    if mode != PackageEnforcementMode::Enforced {
        return Ok(StaffTaskScopeFragment::new("TRUE"));
    }
    let head = read_statement(RD_FRAGMENT_TASK_PURCHASE_HEAD)
        .ok_or_else(|| {
            scope_required(
                "TASK_PROJECT_READ_SCOPE_SOURCE_REQUIRED",
                "Staff Work requires the current Projects read-scope port, which composition has not mounted.",
            )
        })?
        .sql;
    let values = [
        serde_json::json!("project_task.company_id"),
        serde_json::json!("projects.tasks"),
        serde_json::json!("history"),
        serde_json::json!("project_task_clock.now_ms"),
    ];
    let (predicate, binds) =
        plan_dynamic(PURCHASE_CAPABILITY_PREDICATE_EVAL, &values).ok_or_else(|| {
            scope_required(
                "TASK_PROJECT_READ_SCOPE_SOURCE_REQUIRED",
                "Staff Work requires the current Projects read-scope port, which composition has not mounted.",
            )
        })?;
    if !binds.is_empty() {
        return Err(scope_required(
            "TASK_PROJECT_READ_SCOPE_SOURCE_REQUIRED",
            "Staff Work requires the current Projects read-scope port, which composition has not mounted.",
        ));
    }
    Ok(StaffTaskScopeFragment::new(format!(
        "(t.project_id IS NULL OR EXISTS({head}project_task.id=t.project_id AND project_task.company_id=t.company_id AND {predicate}))"
    )))
}

#[cfg(feature = "existing-business")]
fn social_viewer(current: &AuthorizedWorkContext) -> WorkTaskSocialScopeViewer {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    WorkTaskSocialScopeViewer {
        user_id: current.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace.branch_id.as_ref().map(|id| id.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        scope_kind: assignment.scope_kind.as_str().to_owned(),
        scope_node_id: assignment
            .scope_node_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        revoked: assignment.revoked,
        assignment_version: Some(assignment.version),
        role_revision: Some(selection.role_revision()),
        identity_version: Some(current.identity_version()),
        emergency_until: current.emergency_until(),
        hr_appointment_version: current.hr_appointment_version(),
        session_id: Some(current.session_id().as_str().to_owned()),
        authority_revision: Some(selection.revision()),
        authority_assignment_version: Some(assignment.version),
    }
}

#[cfg(feature = "existing-business")]
fn work_fragment(
    viewer: &WorkTaskSocialScopeViewer,
    work: PackageEnforcementMode,
    project: PackageEnforcementMode,
    pms: PackageEnforcementMode,
) -> Result<StaffTaskScopeFragment, BusinessError> {
    let scope = work_task_social_scope(viewer, work, project, pms)?;
    Ok(StaffTaskScopeFragment::with_binds(scope.sql, scope.binds))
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

    fn project_read_scope<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        _actor: &'a OpsStaffTaskActor,
    ) -> StaffTaskFuture<'a, StaffTaskScopeFragment, BusinessError> {
        Box::pin(async move {
            let connection = unit.ok_or_else(|| {
                scope_required(
                    "TASK_PROJECT_READ_SCOPE_SOURCE_REQUIRED",
                    "Staff Work requires the current Projects read-scope port, which composition has not mounted.",
                )
            })?;
            if self.resolved.project_mode != PackageEnforcementMode::Disabled {
                project_task_read_scope(
                    connection,
                    &self.resolved.current,
                    &self.resolved.catalogue,
                    self.resolved.project_mode,
                    self.resolved.now,
                )
                .await
                .map_err(map_business)?;
            }
            project_fragment(self.resolved.project_mode)
        })
    }

    fn work_read_scope<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        _actor: &'a OpsStaffTaskActor,
    ) -> StaffTaskFuture<'a, StaffTaskScopeFragment, BusinessError> {
        Box::pin(async move {
            let connection = unit.ok_or_else(|| {
                scope_required(
                    "TASK_WORK_READ_SCOPE_SOURCE_REQUIRED",
                    "Staff Work requires the current Work read-scope port, which composition has not mounted.",
                )
            })?;
            let pms_mode = crate::work_probe::package_mode("ERPX_PMS_PACKAGE_ENFORCEMENT")?;
            if self.resolved.work_mode != PackageEnforcementMode::Disabled {
                work_task_read_scope(
                    connection,
                    &self.resolved.current,
                    &self.resolved.catalogue,
                    self.resolved.work_mode,
                    self.resolved.scheduled_release,
                    self.resolved.now,
                )
                .await
                .map_err(map_business)?;
            }
            let viewer = social_viewer(&self.resolved.current);
            work_fragment(
                &viewer,
                self.resolved.work_mode,
                self.resolved.project_mode,
                pms_mode,
            )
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
        FilesStaffTaskActor, PackageEnforcementMode, PersistenceError, PgTransactionError,
        WorkTaskSocialScopeViewer, actor_mismatch, map_business, project_fragment, same_actor,
        work_fragment, work_request, work_task_id,
    };

    fn full_actor() -> FilesStaffTaskActor {
        FilesStaffTaskActor {
            user_id: "user-1".to_owned(),
            company_id: "company-1".to_owned(),
            assignment_id: "assignment-1".to_owned(),
            role: "employee".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: None,
            permissions: vec!["records.read".to_owned()],
            modules: vec!["operations".to_owned()],
            holding_id: "holding-1".to_owned(),
            session_id: "session-1".to_owned(),
            branch_slug: Some("main".to_owned()),
            department_slug: None,
            expires_at: 9_999_999_999_999,
        }
    }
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
        let actor = full_actor();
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
    fn work_request_carries_the_exact_selected_identity() {
        let request = work_request(&full_actor()).unwrap();
        assert_eq!(request.holding_id.as_str(), "holding-1");
        assert_eq!(request.company_id.as_str(), "company-1");
        assert_eq!(request.user_id.as_str(), "user-1");
        assert_eq!(request.session_id.as_str(), "session-1");
        assert_eq!(request.branch_slug.as_deref(), Some("main"));
        assert_eq!(request.department_slug, None);
        assert_eq!(request.session_expires_at, 9_999_999_999_999);
        assert!(request.expected.is_none());
        assert!(!request.mutation);
        let mut revoked = full_actor();
        revoked.session_id = String::new();
        let error = work_request(&revoked).unwrap_err();
        assert_eq!(error.code, "STAFF_TASK_FILES_OWNER_CONTEXT_UNRESOLVED");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn project_fragment_is_true_unless_enforced_and_bindless() {
        for mode in [
            PackageEnforcementMode::Disabled,
            PackageEnforcementMode::Shadow,
        ] {
            let fragment = project_fragment(mode).unwrap();
            assert_eq!(fragment.sql, "TRUE");
            assert!(fragment.binds.is_empty());
        }
        let fragment = project_fragment(PackageEnforcementMode::Enforced).unwrap();
        assert!(fragment.sql.starts_with("(t.project_id IS NULL OR EXISTS("));
        assert!(fragment.sql.contains("project_task_clock"));
        assert!(fragment.sql.contains("project_task.id=t.project_id"));
        assert!(fragment.sql.contains("project_task.company_id=t.company_id"));
        assert!(!fragment.sql.contains('?'));
        assert!(fragment.binds.is_empty());
    }

    fn social_viewer() -> WorkTaskSocialScopeViewer {
        WorkTaskSocialScopeViewer {
            user_id: "user-1".into(),
            assignment_id: "assignment-1".into(),
            role: "employee".into(),
            company_id: "company-1".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            scope_kind: "holding".into(),
            scope_node_id: None,
            revoked: false,
            assignment_version: Some(3),
            role_revision: Some(7),
            identity_version: Some(11),
            emergency_until: None,
            hr_appointment_version: None,
            session_id: Some("session-1".into()),
            authority_revision: Some(5),
            authority_assignment_version: Some(3),
        }
    }

    #[test]
    fn work_fragment_keeps_open_modes_true() {
        use PackageEnforcementMode::{Disabled, Enforced, Shadow};
        for (work, project, pms) in [
            (Disabled, Disabled, Disabled),
            (Disabled, Shadow, Shadow),
            (Shadow, Disabled, Disabled),
            (Shadow, Shadow, Shadow),
        ] {
            let fragment = work_fragment(&social_viewer(), work, project, pms).unwrap();
            assert_eq!(fragment.sql, "TRUE");
            assert!(fragment.binds.is_empty());
        }
    }

    #[test]
    fn work_fragment_enforced_splices_the_collaboration_social_scope() {
        use PackageEnforcementMode::{Enforced, Shadow};
        let fragment = work_fragment(&social_viewer(), Enforced, Enforced, Enforced).unwrap();
        assert!(fragment.sql.starts_with("EXISTS(SELECT 1 FROM (SELECT ?::text company_id"));
        assert!(fragment.sql.contains("WITH social_purchase_actor AS MATERIALIZED(SELECT"));
        assert!(fragment.sql.contains("task_read_origin.task_id=t.id"));
        assert!(fragment.sql.contains("p.company_id=t.company_id"));
        assert_eq!(fragment.sql.matches('?').count(), fragment.binds.len());
        assert_eq!(fragment.binds.len(), 54);
        assert_eq!(fragment.binds[0], serde_json::json!("company-1"));
        let shadow = work_fragment(
            &social_viewer(),
            Shadow,
            Enforced,
            PackageEnforcementMode::Disabled,
        )
        .unwrap();
        assert!(shadow.sql.starts_with("NOT EXISTS(SELECT 1 FROM social_task_origins"));
        assert_eq!(shadow.binds.len(), 29);
        let pms_only = work_fragment(
            &social_viewer(),
            PackageEnforcementMode::Disabled,
            PackageEnforcementMode::Disabled,
            Enforced,
        )
        .unwrap();
        assert!(pms_only.sql.starts_with("NOT EXISTS(SELECT 1 FROM social_task_origins"));
        assert_eq!(pms_only.binds.len(), 29);
    }

    #[test]
    fn work_fragment_denies_other_tenant_and_revoked_viewers() {
        use PackageEnforcementMode::{Disabled, Enforced, Shadow};
        let mut other_tenant = social_viewer();
        other_tenant.company_id = String::new();
        let error = work_fragment(&other_tenant, Enforced, Enforced, Enforced).unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "TASK_WORK_READ_SCOPE_SOURCE_REQUIRED");
        let mut revoked = social_viewer();
        revoked.revoked = true;
        assert!(work_fragment(&revoked, Enforced, Disabled, Disabled).is_err());
        let mut wrong_scope = social_viewer();
        wrong_scope.scope_kind = "department".into();
        wrong_scope.scope_node_id = Some("dept-other".into());
        wrong_scope.department_id = Some("dept-1".into());
        assert!(work_fragment(&wrong_scope, Shadow, Enforced, Disabled).is_err());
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
