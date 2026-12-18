//! Native Finance owner-write composition.
//!
//! Company-keyed system callers have no browser WorkContext. Composition
//! resolves the Company from the validated path/header, opens one serializable
//! unit on the owning pool and runs the owner command with its
//! receipt/audit/outbox effects. The owner crate owns the typed kind allow-list
//! and SQL; this module only owns the pool and unit.
use erpx_finance_server::public::finance_actor_context::{
    FinanceActorContext, FinanceActorContextFuture, FinanceActorContextPort, scope_mismatch,
    session_required,
};
use erpx_finance_server::public::finance_owner_write_application::{
    OwnerWriteOutcome, OwnerWriteRepository, execute_command,
};
use erpx_finance_server::public::finance_owner_write_http::{
    FinanceOwnerWriteBackend, FinanceOwnerWriteFuture, FinanceOwnerWriteRequest,
    owner_write_company_router, owner_write_company_router_with_actor,
};
use erpx_finance_server::public::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use erpx_identity_access_server::public::account_inbound_http::parse_inbound_account_request;
use erpx_identity_access_server::public::effective_authority::{
    HoldingWorkAuthorizer, WorkAuthorizationRequest, WorkPermissionRequirement,
};
use erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest;
use erpx_identity_access_server::public::{AccountPolicy, RequestAudience};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, Router};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, HoldingId};
use std::{collections::BTreeMap, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "FINANCE_OWNER_WRITE_INVALID",
        "Review the finance owner write request.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_OWNER_WRITE_UNAVAILABLE",
        "The native Finance owner write is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn finance_actor_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_ACTOR_UNAVAILABLE",
        "The native Finance actor is unavailable.",
    )
}

fn claimed_company(headers: &HeaderMap) -> Result<String, BusinessError> {
    let mut values = headers.get_all(CONTEXT_COMPANY).iter();
    let company = values
        .next()
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty() && value.len() <= 200)
        .map(str::to_owned);
    if values.next().is_some() {
        return Err(session_required());
    }
    company.ok_or_else(session_required)
}

pub struct SessionFinanceActorContextPort {
    policy: Arc<AccountPolicy>,
    targets: BTreeMap<(String, String), (Arc<HoldingWorkAuthorizer>, HoldingId)>,
}

impl SessionFinanceActorContextPort {
    pub fn new(
        policy: Arc<AccountPolicy>,
        targets: BTreeMap<(String, String), (Arc<HoldingWorkAuthorizer>, HoldingId)>,
    ) -> Self {
        Self { policy, targets }
    }

    fn target(
        &self,
        host: &str,
        holding_slug: &str,
        inbound_host: &str,
    ) -> Option<((String, String), (Arc<HoldingWorkAuthorizer>, HoldingId))> {
        if !host.is_empty() && !holding_slug.is_empty() {
            return self
                .targets
                .get(&(host.to_owned(), holding_slug.to_owned()))
                .map(|target| ((host.to_owned(), holding_slug.to_owned()), target.clone()));
        }
        fn bare(value: &str) -> &str {
            value.rsplit_once(':').map_or(value, |(name, _)| name)
        }
        let slug_filter = if host.is_empty() {
            None
        } else if holding_slug.is_empty() {
            None
        } else {
            Some(holding_slug)
        };
        let mut candidates = self.targets.iter().filter(|((candidate_host, candidate_slug), _)| {
            (candidate_host == inbound_host || bare(candidate_host) == bare(inbound_host))
                && slug_filter.is_none_or(|slug| candidate_slug == slug)
        });
        let (key, target) = candidates.next()?;
        if candidates.next().is_some() {
            return None;
        }
        Some((key.clone(), target.clone()))
    }
}

impl FinanceActorContextPort for SessionFinanceActorContextPort {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> FinanceActorContextFuture<'a> {
        Box::pin(async move {
            let claimed = claimed_company(headers)?;
            if host.is_empty() && !holding_slug.is_empty() && holding_slug != claimed {
                return Err(scope_mismatch());
            }
            let inbound = parse_inbound_account_request(&self.policy, headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(session_required());
            }
            let inbound_host = inbound.host().to_owned();
            let ((target_host, _), (authorizer, holding_id)) = self
                .target(host, holding_slug, &inbound_host)
                .ok_or_else(finance_actor_unavailable)?;
            let holding = holding_id.clone();
            let claimed_company = claimed.clone();
            authorizer
                .execute(
                    &target_host,
                    inbound.into_proof(),
                    HoldingWorkspaceRequest {
                        company_id: CompanyId::new(claimed)?,
                        branch_slug: None,
                        department_slug: None,
                        expected: None,
                        mutation: false,
                    },
                    WorkAuthorizationRequest {
                        permission: WorkPermissionRequirement::SelectedAssignment,
                        module: None,
                        destination: "finance".into(),
                        api: true,
                    },
                    move |_connection, current| {
                        let holding = holding.clone();
                        let claimed_company = claimed_company.clone();
                        Box::pin(async move {
                            let workspace = current.selection().workspace();
                            if current.holding_id() != &holding
                                || workspace.company_id.as_str() != claimed_company.as_str()
                            {
                                return Err(PgTransactionError::Business(scope_mismatch()));
                            }
                            let assignment = current.selection().assignment();
                            let branch = workspace
                                .branch_id
                                .as_ref()
                                .map(|id| id.as_str().to_owned());
                            let department = workspace
                                .department_id
                                .as_ref()
                                .map(|id| id.as_str().to_owned());
                            Ok(FinanceActorContext::new(
                                current.user_id().as_str(),
                                assignment.id.as_str(),
                                workspace.company_id.as_str(),
                                branch.as_deref(),
                                department.as_deref(),
                                current.command_iam_metadata().permissions.clone(),
                            ))
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }
}

pub struct FinanceOwnerWriteBackendImpl {
    holding: DatabasePool,
    companies: BTreeMap<String, DatabasePool>,
}

impl FinanceOwnerWriteBackendImpl {
    pub fn new(holding: DatabasePool) -> Self {
        Self {
            holding,
            companies: BTreeMap::new(),
        }
    }

    pub fn with_companies(mut self, companies: BTreeMap<String, DatabasePool>) -> Self {
        self.companies = companies;
        self
    }

    fn pool(&self, company: &str) -> DatabasePool {
        self.companies
            .get(company)
            .cloned()
            .unwrap_or_else(|| self.holding.clone())
    }
}

impl FinanceOwnerWriteBackend for FinanceOwnerWriteBackendImpl {
    fn execute<'a>(&'a self, request: FinanceOwnerWriteRequest<'a>) -> FinanceOwnerWriteFuture<'a> {
        Box::pin(async move {
            let company = request.actor.company_id.clone();
            let actor_user = request.actor.user_id.clone();
            let actor_assignment = request.actor.assignment_id.clone();
            let kind = request.command.kind.clone();
            let values = request.command.values.clone();
            let now = request.command.now;
            let key = request.key.to_owned();
            let envelope = request.command.envelope();
            let pool = self.pool(&company);
            let company = CompanyId::new(&company).map_err(|_| invalid())?;
            let outcome = PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let kind = kind.clone();
                    let values = values.clone();
                    let key = key.clone();
                    let envelope = envelope.clone();
                    let company = company.clone();
                    let actor_user = actor_user.clone();
                    let actor_assignment = actor_assignment.clone();
                    Box::pin(async move {
                        let mut repository = PgFinanceOwnerWriteRepository::new(connection, company);
                        repository
                            .set_actor(&actor_user, &actor_assignment)
                            .map_err(PgTransactionError::Business)?;
                        {
                            // Composition only transports the caller's bounded
                            // receipt facts into the owner unit; the owner crate
                            // owns validation, SQL and the ledger rows.
                            let target = repository.envelope_mut();
                            target.operation = envelope.operation;
                            target.record_id = envelope.record_id;
                            target.request_hash = envelope.request_hash;
                            target.result = envelope.result;
                            target.authority = envelope.authority;
                        }
                        execute_command(&kind, values, &key, now, &mut repository)
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(business)?;
            Ok(OwnerWriteOutcome {
                kind: outcome.kind,
                rows: outcome.rows,
                result: outcome.result,
            })
        })
    }
}

/// Mount the Company-keyed system owner-write route. The private boundary
/// keeps it loopback-only; the Company in the path and header must agree.
pub fn finance_owner_write_companies(
    holding: DatabasePool,
    companies: BTreeMap<String, DatabasePool>,
) -> Result<Router, BusinessError> {
    let backend: Arc<dyn FinanceOwnerWriteBackend> = Arc::new(
        FinanceOwnerWriteBackendImpl::new(holding).with_companies(companies.clone()),
    );
    owner_write_company_router(
        companies
            .keys()
            .cloned()
            .map(|company| (company, backend.clone()))
            .collect(),
    )
}

pub fn finance_owner_write_companies_with_actor(
    holding: DatabasePool,
    companies: BTreeMap<String, DatabasePool>,
    actor: Arc<dyn FinanceActorContextPort>,
) -> Result<Router, BusinessError> {
    let backend: Arc<dyn FinanceOwnerWriteBackend> = Arc::new(
        FinanceOwnerWriteBackendImpl::new(holding).with_companies(companies.clone()),
    );
    owner_write_company_router_with_actor(
        companies
            .keys()
            .cloned()
            .map(|company| (company, backend.clone()))
            .collect(),
        actor,
    )
}
