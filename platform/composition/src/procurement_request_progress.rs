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
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, HoldingId};
use erpx_procurement_server::public::purchase_request_progress::{
    ProgressActor, PurchaseProgressActorPort, PurchaseProgressHttpFuture,
    PurchaseProgressHttpRequest,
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
        "RECORDS_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PURCHASE_REQUEST_PROGRESS_UNAVAILABLE",
        "The purchase request progress service is unavailable.",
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
    holding_slug: String,
    company_id: CompanyId,
    branch_id: Option<String>,
    department_id: Option<String>,
    person_user_ids: Vec<String>,
    role: String,
    role_revision: i64,
    assignment_id: String,
    permissions: Vec<String>,
    expires_at: i64,
) -> ProgressActor {
    ProgressActor {
        user_id,
        holding_slug,
        company_id,
        branch_id,
        department_id,
        person_user_ids,
        role,
        role_revision,
        assignment_id,
        permissions,
        expires_at,
    }
}

fn progress_actor(current: &AuthorizedWorkContext, holding_slug: String) -> ProgressActor {
    let workspace = current.selection().workspace();
    let assignment = current.selection().assignment();
    actor_facts(
        current.user_id().as_str().to_owned(),
        holding_slug,
        workspace.company_id.clone(),
        workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        current
            .command_iam_metadata()
            .person_user_ids
            .iter()
            .map(|value| value.as_str().to_owned())
            .collect(),
        assignment.role.clone(),
        current.command_iam_metadata().role_revision,
        assignment.id.as_str().to_owned(),
        current.permissions().iter().cloned().collect(),
        current.expires_at(),
    )
}

pub struct ProcurementRequestProgressActorPort {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding: HoldingId,
    holding_slug: String,
}

impl ProcurementRequestProgressActorPort {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding: HoldingId,
        holding_slug: String,
    ) -> Self {
        Self {
            policy,
            scopes,
            authorizer,
            holding,
            holding_slug,
        }
    }
}

impl PurchaseProgressActorPort for ProcurementRequestProgressActorPort {
    fn resolve<'a>(
        &'a self,
        request: PurchaseProgressHttpRequest<'a>,
    ) -> PurchaseProgressHttpFuture<'a, ProgressActor> {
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
            let holding_slug = self.holding_slug.clone();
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
                        permission: "records.read".into(),
                        module: None,
                        destination: "requests".into(),
                        api: true,
                    },
                    ActorSources,
                    move |_connection, current| {
                        let holding = holding.clone();
                        let holding_slug = holding_slug.clone();
                        let company = company.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            current.require_permission("records.read")?;
                            Ok(progress_actor(current, holding_slug))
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

    fn actor(permissions: &[&str], expires_at: i64) -> ProgressActor {
        actor_facts(
            "u1".to_owned(),
            "acme".to_owned(),
            CompanyId::new("c1").unwrap(),
            None,
            None,
            vec!["u1".to_owned()],
            "buyer".to_owned(),
            1,
            "a-1".to_owned(),
            permissions.iter().map(|value| (*value).to_owned()).collect(),
            expires_at,
        )
    }

    #[test]
    fn active_actor_keeps_purchase_and_finance_flags() {
        let actor = actor(&["records.read", "commerce.read", "finance.read"], 2_000);
        assert!(actor.require_active(TimestampMillis::new(1_000)).is_ok());
        assert!(actor.can_purchase());
        assert!(actor.can_finance());
    }

    #[test]
    fn scoped_actor_keeps_authorized_branch_and_department() {
        let actor = actor_facts(
            "u1".to_owned(),
            "acme".to_owned(),
            CompanyId::new("c1").unwrap(),
            Some("branch-1".to_owned()),
            Some("dept-1".to_owned()),
            vec!["u1".to_owned()],
            "buyer".to_owned(),
            1,
            "a-1".to_owned(),
            vec!["records.read".to_owned()],
            2_000,
        );
        assert_eq!(actor.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(actor.department_id.as_deref(), Some("dept-1"));
        assert_eq!(actor.person_user_ids, vec!["u1".to_owned()]);
        assert_eq!(actor.role, "buyer");
        assert_eq!(actor.assignment_id, "a-1");
        assert_eq!(actor_facts(
            "u1".to_owned(),
            "acme".to_owned(),
            CompanyId::new("c1").unwrap(),
            None,
            None,
            vec![],
            String::new(),
            0,
            String::new(),
            vec![],
            2_000,
        )
        .branch_id, None);
    }

    #[test]
    fn commerce_only_actor_has_no_finance_flag() {
        let actor = actor(&["records.read", "commerce.read"], 2_000);
        assert!(actor.can_purchase());
        assert!(!actor.can_finance());
    }

    #[test]
    fn finance_only_actor_has_no_purchase_flag() {
        let actor = actor(&["records.read", "finance.read"], 2_000);
        assert!(!actor.can_purchase());
        assert!(actor.can_finance());
    }

    #[test]
    fn actor_holding_must_match_routed_holding() {
        let actor = actor(&["records.read"], 2_000);
        assert!(actor.require_holding("acme").is_ok());
        let error = actor.require_holding("northstar").unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "PURCHASE_REQUEST_PROGRESS_FORBIDDEN");
    }

    #[test]
    fn expired_context_fails_work_context_changed() {
        let actor = actor(&["records.read"], 500);
        let error = actor.require_active(TimestampMillis::new(1_000)).unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    }
}
