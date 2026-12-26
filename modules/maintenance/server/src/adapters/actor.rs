use erpx_identity_access_server::public::account_inbound_http::{
    parse_inbound_account_request, unique_request_header,
};
use erpx_identity_access_server::public::effective_authority::{
    AuthorizedWorkContext, HoldingWorkAuthorizer, WorkAuthorizationRequest,
    WorkPermissionRequirement,
};
use erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest;
use erpx_identity_access_server::public::{AccountPolicy, RequestAudience};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use sqlx::PgConnection;
use std::{future::Future, pin::Pin, sync::Arc};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedActor {
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
}

impl ValidatedActor {
    pub fn from_context(current: &AuthorizedWorkContext) -> Self {
        let selection = current.selection();
        let workspace = selection.workspace();
        let assignment = selection.assignment();
        Self {
            holding_id: current.holding_id().as_str().to_owned(),
            company_id: workspace.company_id.as_str().to_owned(),
            branch_id: workspace
                .branch_id
                .as_ref()
                .map(|value| value.as_str().to_owned()),
            department_id: workspace
                .department_id
                .as_ref()
                .map(|value| value.as_str().to_owned()),
            user_id: current.user_id().as_str().to_owned(),
            assignment_id: assignment.id.as_str().to_owned(),
            role: assignment.role.clone(),
        }
    }
}

pub type ActorFuture<'a> = Pin<Box<dyn Future<Output = Result<ValidatedActor, BusinessError>> + Send + 'a>>;

pub trait ActorResolver: Send + Sync {
    fn actor<'a>(&'a self, headers: &'a HeaderMap) -> ActorFuture<'a>;
}

fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SIGN_IN_REQUIRED",
        "Sign in to continue.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MAINTENANCE_ACTOR_UNAVAILABLE",
        "The native Maintenance read is unavailable.",
    )
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DenyActorResolver;

impl ActorResolver for DenyActorResolver {
    fn actor<'a>(&'a self, _headers: &'a HeaderMap) -> ActorFuture<'a> {
        Box::pin(async { Err(unauthenticated()) })
    }
}

pub struct HoldingActorResolver {
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: AccountPolicy,
    destination: String,
}

impl HoldingActorResolver {
    pub fn new(authorizer: Arc<HoldingWorkAuthorizer>, policy: AccountPolicy, destination: String) -> Self {
        Self {
            authorizer,
            policy,
            destination,
        }
    }
}

impl ActorResolver for HoldingActorResolver {
    fn actor<'a>(&'a self, headers: &'a HeaderMap) -> ActorFuture<'a> {
        Box::pin(async move {
            let host = unique_request_header(headers, "host")?
                .filter(|value| !value.is_empty())
                .ok_or_else(unauthenticated)?;
            let parsed = parse_inbound_account_request(&self.policy, headers)?;
            if !matches!(parsed.audience(), RequestAudience::Holding { .. }) {
                return Err(unauthenticated());
            }
            let company = unique_request_header(headers, "x-erpx-context-company")?
                .filter(|value| !value.is_empty())
                .ok_or_else(unauthenticated)?;
            let workspace = HoldingWorkspaceRequest {
                company_id: CompanyId::new(company.to_owned()).map_err(|_| unauthenticated())?,
                branch_slug: unique_request_header(headers, "x-erpx-workspace-branch")?
                    .map(str::to_owned),
                department_slug: unique_request_header(headers, "x-erpx-workspace-department")?
                    .map(str::to_owned),
                expected: None,
                mutation: false,
            };
            let access = WorkAuthorizationRequest {
                permission: WorkPermissionRequirement::Exact("records.read".to_owned()),
                module: Some("maintenance".to_owned()),
                destination: self.destination.clone(),
                api: true,
            };
            self.authorizer
                .execute(host, parsed.into_proof(), workspace, access, |_connection: &mut PgConnection, current: &AuthorizedWorkContext| {
                    let actor = ValidatedActor::from_context(current);
                    Box::pin(async move { Ok(actor) })
                })
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => unavailable(),
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn deny_resolver_fails_closed_without_actor() {
        let headers = HeaderMap::new();
        let error = DenyActorResolver.actor(&headers).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, "SIGN_IN_REQUIRED");
    }
}
