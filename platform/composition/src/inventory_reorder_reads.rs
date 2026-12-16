//! Composition backend for the native reorder-policy list GET.
//! Account proof and Holding scope resolve exactly as on the landed-cost
//! detail mount; the owner read enforces its retained gates.
use crate::http_scope::BusinessScopeSlugs;
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::parse_inbound_account_request,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_inventory_server::public::native_reorder_reads::{
    InventoryReorderReadHttpBackend, ReorderReadActor, ReorderReadHttpFuture,
    ReorderReadHttpRequest, read_reorder_policies_pg, unavailable,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, HoldingId};
use sqlx::PgConnection;
use std::sync::Arc;

#[derive(Clone, Copy)]
struct ReorderSources;

impl HoldingWorkSourcePreparation for ReorderSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn actor(current: &AuthorizedWorkContext) -> ReorderReadActor {
    let workspace = current.selection().workspace();
    ReorderReadActor {
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace.branch_id.as_ref().map(|v| v.as_str().to_owned()),
        department_id: workspace.department_id.as_ref().map(|v| v.as_str().to_owned()),
        has_inventory_read: current.has_permission("inventory.read"),
    }
}

pub struct InventoryReorderReadBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub company: CompanyId,
}

impl InventoryReorderReadHttpBackend for InventoryReorderReadBackend {
    fn list<'a>(&'a self, request: &'a ReorderReadHttpRequest<'a>) -> ReorderReadHttpFuture<'a> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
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
            let company = self.company.clone();
            self.authorizer
                .execute_with_sources(
                    request.host,
                    inbound.into_proof(),
                    selection,
                    WorkAuthorizationRequest {
                        permission: "inventory.read".into(),
                        module: Some("inventory".into()),
                        destination: "inventory.reorder-policies.list".into(),
                        api: true,
                    },
                    ReorderSources,
                    move |connection, current| {
                        let company = company.clone();
                        Box::pin(async move {
                            if current.selection().workspace().company_id != company {
                                return Err(BusinessError::new(
                                    FailureKind::Forbidden,
                                    "INVENTORY_SCOPE_REQUIRED",
                                    "Choose the current authorized Company workspace.",
                                )
                                .into());
                            }
                            let actor = actor(&current);
                            // Retained TS gate order: permission, then scope.
                            read_reorder_policies_pg(connection, &actor).await
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }
}
