//! POS startup session port: adapts PDA inbound account requests +
//! Holding work authorization to the owner startup session port.

use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::parse_inbound_account_request,
    effective_authority::{HoldingWorkAuthorizer, WorkAuthorizationRequest},
    work_context::HoldingWorkspaceRequest,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, HoldingId};
use erpx_pos_server::public::startup_http::{
    StartupPortFuture, StartupSessionPort, StartupSessionRequest,
};
use erpx_pos_server::public::startup_workspace::StartupWorkspaceActor;
use std::sync::Arc;

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_STARTUP_UNAVAILABLE",
        "The native POS startup service is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub struct StartupSessionAdapter {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn crate::http_scope::BusinessScopeSlugs>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding: HoldingId,
    company: CompanyId,
}

impl StartupSessionAdapter {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn crate::http_scope::BusinessScopeSlugs>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding: HoldingId,
        company: CompanyId,
    ) -> Self {
        Self { policy, scopes, authorizer, holding, company }
    }
}

impl StartupSessionPort for StartupSessionAdapter {
    fn actor<'a>(
        &'a self,
        request: StartupSessionRequest<'a>,
    ) -> StartupPortFuture<'a, StartupWorkspaceActor> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)
                .map_err(|e| e)?; // LEAD-CHECK error spontaneity (BusinessError)
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let selection = HoldingWorkspaceRequest {
                company_id: self.company.clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            };
            let holding = self.holding.clone();
            let company = self.company.clone();
            self.authorizer
                .execute(
                    request.host,
                    inbound.into_proof(),
                    selection,
                    WorkAuthorizationRequest {
                        permission: "pos.read".into(),
                        module: Some("pos".into()),
                        destination: "pos".into(),
                        api: true,
                    },
                    move |_connection, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        Box::pin(async move {
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let assignment = selected.assignment();
                        if current.holding_id() != &holding
                            || workspace.company_id != company
                        {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "POS_STARTUP_SCOPE_MISMATCH",
                                "The authorized Company does not match this POS startup target.",
                            )
                            .into());
                        }
                        let iam = current.command_iam_metadata();
                        Ok(StartupWorkspaceActor {
                            company_id: workspace.company_id.as_str().to_owned(),
                            branch_id: workspace.branch_id.as_ref().map(|v| v.as_str().to_owned()),
                            department_id: workspace.department_id.as_ref().map(|v| v.as_str().to_owned()),
                            user_id: current.user_id().as_str().to_owned(),
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: assignment.role.clone(),
                            authority: Some(serde_json::json!({
                                "sessionId": current.session_id().as_str(),
                                "revision": selected.revision(),
                                "assignmentVersion": assignment.version,
                            })),
                            iam: Some(serde_json::json!({
                                "personUserIds": iam.person_user_ids.iter().map(|u| u.as_str()).collect::<Vec<_>>(),
                                "emergencyUntil": iam.emergency_until,
                                "roleRevision": iam.role_revision,
                                "identityVersion": iam.identity_version,
                                "permissions": iam.permissions,
                                "hrAppointmentVersion": iam.hr_appointment_version,
                                "grantablePermissions": iam.grantable_permissions,
                                "principalId": iam.principal_id,
                                "personId": iam.person_id.as_ref().map(|v| v.as_str()),
                                "freshUntil": iam.fresh_until,
                            })),
                            permissions: iam.permissions.clone(),
                        })
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }
}
