//! Composition `ProjectTasksPort` for the Projects catch-all detail
//! assembly: Operations staff-tasks read behind the work authorizer.

use crate::business_http::BusinessScopeSlugs;
use crate::operations::{
    OperationsPurchaseHistoryAdapter, StaffWorkFactDelegates, current_staff_actor,
    project_list_include,
};
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::parse_inbound_account_request,
    effective_authority::{HoldingWorkAuthorizer, WorkAuthorizationRequest},
    work_context::HoldingWorkspaceRequest,
};
use erpx_operations_server::public::staff_tasks::{
    PgStaffTaskSources, PgStaffTasks, StaffTaskRepository, list_tasks,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind};
use erpx_projects_server::public::project_catchall_backend::ProjectTasksPort;
use erpx_projects_server::public::project_catchall_http::ProjectsCatchallFuture;
use serde_json::Value;
use std::sync::Arc;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROJECTS_CATCHALL_UNAVAILABLE",
        "The Projects catch-all service is unavailable.",
    )
}

fn access() -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        permission: "module.operations.read".into(),
        module: Some("operations".into()),
        destination: "operations".into(),
        api: true,
    }
}

pub struct ProjectCatchallTasks {
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    company: CompanyId,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl ProjectCatchallTasks {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        company: CompanyId,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            authorizer,
            policy,
            scopes,
            company,
            clock,
        }
    }
}

impl ProjectTasksPort for ProjectCatchallTasks {
    fn list_tasks<'a>(
        &'a self,
        host: &'a str,
        _holding_slug: &'a str,
        headers: &'a HeaderMap,
        project_id: &'a str,
    ) -> ProjectsCatchallFuture<'a, Value> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(unavailable());
            }
            let (branch, department) = self.scopes.slugs(headers)?;
            let input = HoldingWorkspaceRequest {
                company_id: self.company.clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            };
            let clock = self.clock.clone();
            let project_id = project_id.to_owned();
            let rows = self
                .authorizer
                .execute(
                    host,
                    inbound.into_proof(),
                    input,
                    access(),
                    move |connection, current| {
                        let clock = clock.clone();
                        let project_id = project_id.clone();
                        Box::pin(async move {
                            current.require_permission("module.operations.read")?;
                            let actor = current_staff_actor(current);
                            let now = clock.now().get();
                            let mut repository = PgStaffTasks::new(connection);
                            let mut sources = PgStaffTaskSources::new(StaffWorkFactDelegates {
                                now,
                                actor_user_id: actor.user_id.clone(),
                                actor_company_id: actor.company_id.clone(),
                                actor_assignment_id: actor.assignment_id.clone(),
                                actor_role: current.selection().assignment().role.clone(),
                            });
                            let axes = {
                                let connection =
                                    repository.connection().ok_or_else(unavailable)?;
                                OperationsPurchaseHistoryAdapter::project_task_axes(
                                    connection,
                                    current.holding_id(),
                                    &actor.company_id,
                                    now,
                                )
                                .await?
                            };
                            repository.set_project_history(project_list_include(axes));
                            let rows = list_tasks(
                                &actor,
                                &mut repository,
                                &mut sources,
                                Some(&project_id),
                                now,
                            )
                            .await?;
                            Ok(rows)
                        })
                    },
                )
                .await
                .map_err(|failure| match failure {
                    PgTransactionError::Business(error) => error,
                    _ => unavailable(),
                })?;
            serde_json::to_value(rows).map_err(|_| unavailable())
        })
    }
}
