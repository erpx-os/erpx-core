use crate::http_scope::BusinessScopeSlugs;
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, HoldingId, RecordId,
};
use erpx_procurement_server::public::supplier_payment_read::{
    SupplierPaymentActor, SupplierPaymentActorPort, SupplierPaymentHttpFuture,
    SupplierPaymentHttpRequest,
};
use sqlx::PgConnection;
use std::sync::Arc;

#[derive(Clone, Copy)]
struct ActorSources;

impl HoldingWorkSourcePreparation for ActorSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_FINANCE_REQUIRED",
        "Use a current Company Finance assignment for supplier payment batches.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SUPPLIER_PAYMENT_UNAVAILABLE",
        "The supplier payment workspace is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn actor_facts(
    user_id: String,
    company_id: CompanyId,
    branch_id: Option<RecordId>,
    department_id: Option<RecordId>,
    permissions: Vec<String>,
    same_person_ids: Vec<String>,
    expires_at: i64,
) -> SupplierPaymentActor {
    SupplierPaymentActor {
        user_id,
        company_id,
        branch_id,
        department_id,
        permissions,
        same_person_ids,
        expires_at,
    }
}

fn supplier_payment_actor(current: &AuthorizedWorkContext) -> SupplierPaymentActor {
    let workspace = current.selection().workspace();
    let metadata = current.command_iam_metadata();
    actor_facts(
        current.user_id().as_str().to_owned(),
        workspace.company_id.clone(),
        workspace.branch_id.clone(),
        workspace.department_id.clone(),
        metadata.permissions.clone(),
        metadata
            .person_user_ids
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect(),
        current.expires_at(),
    )
}

pub struct FinanceSupplierBatchReadActorPort {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding: HoldingId,
}

impl FinanceSupplierBatchReadActorPort {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding: HoldingId,
    ) -> Self {
        Self {
            policy,
            scopes,
            authorizer,
            holding,
        }
    }
}

impl SupplierPaymentActorPort for FinanceSupplierBatchReadActorPort {
    fn resolve<'a>(
        &'a self,
        request: SupplierPaymentHttpRequest<'a>,
    ) -> SupplierPaymentHttpFuture<'a, SupplierPaymentActor> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch_slug, department_slug) = self.scopes.slugs(request.headers)?;
            let company = unique_request_header(request.headers, "x-erpx-context-company")?
                .filter(|value| !value.is_empty() && value.len() <= 200)
                .ok_or_else(scope)?;
            let company = CompanyId::new(company)?;
            let headers = request.headers.clone();
            let input_company = company.clone();
            let input_branch = branch_slug.clone();
            let input_department = department_slug.clone();
            let holding = self.holding.clone();
            self.authorizer
                .execute_with_sources_deferred(
                    request.host,
                    inbound.into_proof(),
                    move || {
                        if unique_request_header(&headers, "x-erpx-context-company")?
                            .is_some_and(|value| value != input_company.as_str())
                        {
                            return Err(scope());
                        }
                        Ok(HoldingWorkspaceRequest {
                            company_id: input_company.clone(),
                            branch_slug: input_branch.clone(),
                            department_slug: input_department.clone(),
                            expected: None,
                            mutation: false,
                        })
                    },
                    WorkAuthorizationRequest {
                        permission: "finance.read".into(),
                        module: Some("finance".into()),
                        destination: "finance/supplier-batches".into(),
                        api: true,
                    },
                    ActorSources,
                    move |_connection, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            current.require_permission("finance.read")?;
                            current.require_permission("module.finance.read")?;
                            Ok(supplier_payment_actor(current))
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::TimestampMillis;

    fn derived_actor(
        permissions: &[&str],
        branch_id: Option<RecordId>,
        department_id: Option<RecordId>,
        expires_at: i64,
    ) -> SupplierPaymentActor {
        actor_facts(
            "u1".to_owned(),
            CompanyId::new("c1").unwrap(),
            branch_id,
            department_id,
            permissions.iter().map(|value| (*value).to_owned()).collect(),
            vec!["u1".to_owned()],
            expires_at,
        )
    }

    #[test]
    fn entitled_finance_read_company_actor_passes_guards() {
        let actor = derived_actor(
            &[
                "finance.read",
                "finance.write",
                "finance.approve",
                "finance.pay",
                "module.finance.read",
            ],
            None,
            None,
            2_000,
        );
        assert!(actor.require_read(TimestampMillis::new(1_000)).is_ok());
        assert!(actor.require_company_treasury().is_ok());
        assert!(actor.can_read());
        assert!(actor.can_write());
        assert!(actor.can_approve());
        assert!(actor.can_pay());
        assert!(actor.same_person(Some("u1")));
        assert!(!actor.same_person(Some("u2")));
    }

    #[test]
    fn missing_finance_read_fails_permission_required() {
        let actor = derived_actor(&["module.finance.read"], None, None, 2_000);
        let error = actor
            .require_read(TimestampMillis::new(1_000))
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "PERMISSION_REQUIRED");
    }

    #[test]
    fn branch_assignment_fails_company_treasury_required() {
        let actor = derived_actor(
            &["finance.read"],
            Some(RecordId::new("b1").unwrap()),
            None,
            2_000,
        );
        let error = actor.require_company_treasury().unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "COMPANY_TREASURY_REQUIRED");
        let actor = derived_actor(
            &["finance.read"],
            None,
            Some(RecordId::new("d1").unwrap()),
            2_000,
        );
        assert_eq!(
            actor.require_company_treasury().unwrap_err().code,
            "COMPANY_TREASURY_REQUIRED"
        );
    }

    #[test]
    fn expired_context_fails_work_context_changed() {
        let actor = derived_actor(&["finance.read"], None, None, 500);
        let error = actor
            .require_read(TimestampMillis::new(1_000))
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    }
}
