//! Native Finance owner-write composition.
//!
//! Company-keyed system callers have no browser WorkContext. Composition
//! resolves the Company from the validated path/header, opens one serializable
//! unit on the owning pool and runs the owner command with its
//! receipt/audit/outbox effects. The owner crate owns the typed kind allow-list
//! and SQL; this module only owns the pool and unit.
use erpx_finance_server::public::finance_actor_context::{
    DenyFinanceActorContext, FinanceActorContext, FinanceActorContextFuture,
    FinanceActorContextPort, scope_mismatch, session_required,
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
use erpx_finance_server::public::finance_owner_write::SERIALIZATION_RETRYABLE_CODE;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PersistenceError, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, HoldingId};
use std::{collections::BTreeMap, sync::Arc, time::Duration};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-context-branch");
const CONTEXT_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-context-department");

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

const OWNER_WRITE_MAX_ATTEMPTS: usize = 8;

fn owner_write_outer_retryable(
    error: &PgTransactionError<BusinessError>,
    attempt: usize,
) -> bool {
    attempt + 1 < OWNER_WRITE_MAX_ATTEMPTS
        && matches!(error, PgTransactionError::Persistence(e) if e.retryable())
}

pub(crate) fn owner_write_transaction_error(
    error: BusinessError,
) -> PgTransactionError<BusinessError> {
    if error.code == SERIALIZATION_RETRYABLE_CODE {
        PgTransactionError::Persistence(PersistenceError::serialization_failure(
            "FINANCE_OWNER_WRITE_SERIALIZATION",
        ))
    } else {
        PgTransactionError::Business(error)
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

fn required_header(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let value = values
        .next()
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty() && value.len() <= 200)
        .map(str::to_owned);
    if values.next().is_some() {
        return Err(session_required());
    }
    value.ok_or_else(session_required)
}

fn optional_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<String>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let value = values.next();
    if values.next().is_some() {
        return Err(session_required());
    }
    match value {
        None => Ok(None),
        Some(value) => value
            .to_str()
            .map(|value| Some(value.to_owned()))
            .map_err(|_| session_required()),
    }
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

pub struct DevelopmentFinanceActorContextPort;

impl FinanceActorContextPort for DevelopmentFinanceActorContextPort {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> FinanceActorContextFuture<'a> {
        Box::pin(async move {
            let company = claimed_company(headers)?;
            if host.is_empty() && !holding_slug.is_empty() && holding_slug != company {
                return Err(scope_mismatch());
            }
            let user = required_header(headers, CONTEXT_USER)?;
            let assignment = required_header(headers, CONTEXT_ASSIGNMENT)?;
            let branch = optional_header(headers, CONTEXT_BRANCH)?;
            let department = optional_header(headers, CONTEXT_DEPARTMENT)?;
            Ok(FinanceActorContext::new(
                &user,
                &assignment,
                &company,
                branch.as_deref(),
                department.as_deref(),
                vec!["finance.read".to_owned(), "finance.write".to_owned()],
            ))
        })
    }
}

pub fn finance_actor(test_or_development: bool) -> Arc<dyn FinanceActorContextPort> {
    if test_or_development {
        Arc::new(DevelopmentFinanceActorContextPort)
    } else {
        Arc::new(DenyFinanceActorContext)
    }
}

pub struct CompanySystemFinanceActorContextPort;

impl FinanceActorContextPort for CompanySystemFinanceActorContextPort {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> FinanceActorContextFuture<'a> {
        Box::pin(async move {
            let company = claimed_company(headers)?;
            if host.is_empty() && !holding_slug.is_empty() && holding_slug != company {
                return Err(scope_mismatch());
            }
            let branch = optional_header(headers, CONTEXT_BRANCH)?;
            let department = optional_header(headers, CONTEXT_DEPARTMENT)?;
            Ok(FinanceActorContext::new(
                "system",
                "system",
                &company,
                branch.as_deref(),
                department.as_deref(),
                vec!["finance.read".to_owned(), "finance.write".to_owned()],
            ))
        })
    }
}

pub fn finance_company_actor(test_or_development: bool) -> Arc<dyn FinanceActorContextPort> {
    if test_or_development {
        Arc::new(CompanySystemFinanceActorContextPort)
    } else {
        Arc::new(DenyFinanceActorContext)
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
            let mut attempt = 0usize;
            let outcome = loop {
                let outcome_kind = kind.clone();
                let outcome_values = values.clone();
                let outcome_key = key.clone();
                let outcome_envelope = envelope.clone();
                let outcome_company = company.clone();
                let outcome_actor_user = actor_user.clone();
                let outcome_actor_assignment = actor_assignment.clone();
                let result = PgUnitOfWork::new(pool.clone())
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let kind = outcome_kind.clone();
                    let values = outcome_values.clone();
                    let key = outcome_key.clone();
                    let envelope = outcome_envelope.clone();
                    let company = outcome_company.clone();
                    let actor_user = outcome_actor_user.clone();
                    let actor_assignment = outcome_actor_assignment.clone();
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
                            .map_err(owner_write_transaction_error)
                    })
                })
                .await;
                match result {
                    Ok(outcome) => break outcome,
                    Err(error) if owner_write_outer_retryable(&error, attempt) => {
                        attempt += 1;
                        tokio::time::sleep(Duration::from_millis(25u64 << attempt.min(4))).await;
                    }
                    Err(error) => return Err(business(error)),
                }
            };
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

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_finance_server::public::finance_actor_context::resolve_actor;
    use erpx_platform_runtime_server::public::http_support::HeaderValue;

    fn seeded_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(CONTEXT_COMPANY, HeaderValue::from_static("acme-co"));
        headers.insert(CONTEXT_USER, HeaderValue::from_static("user-1"));
        headers.insert(
            CONTEXT_ASSIGNMENT,
            HeaderValue::from_static("assignment-1"),
        );
        headers.insert(CONTEXT_BRANCH, HeaderValue::from_static("branch-1"));
        headers.insert(CONTEXT_DEPARTMENT, HeaderValue::from_static("dept-1"));
        headers
    }

    #[tokio::test]
    async fn finance_development_actor_resolves_seeded_context() {
        let headers = seeded_headers();
        let actor = resolve_actor(
            &DevelopmentFinanceActorContextPort,
            "simulation.erpxbrowser.test",
            "simulation",
            &headers,
            "finance.write",
        )
        .await
        .unwrap();
        assert_eq!(actor.user_id, "user-1");
        assert_eq!(actor.assignment_id, "assignment-1");
        assert_eq!(actor.company_id, "acme-co");
        assert_eq!(actor.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(actor.department_id.as_deref(), Some("dept-1"));
        assert!(actor.has_permission("finance.read"));
        assert!(actor.has_permission("finance.write"));
    }

    #[tokio::test]
    async fn finance_development_actor_denies_missing_context() {
        let port = DevelopmentFinanceActorContextPort;
        let mut no_user = seeded_headers();
        no_user.remove(CONTEXT_USER);
        assert_eq!(
            resolve_actor(&port, "", "acme-co", &no_user, "finance.write")
                .await
                .unwrap_err()
                .code,
            "FINANCE_ACTOR_SESSION_REQUIRED"
        );
        let mut no_assignment = seeded_headers();
        no_assignment.remove(CONTEXT_ASSIGNMENT);
        assert_eq!(
            resolve_actor(&port, "", "acme-co", &no_assignment, "finance.write")
                .await
                .unwrap_err()
                .code,
            "FINANCE_ACTOR_SESSION_REQUIRED"
        );
        assert_eq!(
            resolve_actor(&port, "", "acme-co", &HeaderMap::new(), "finance.write")
                .await
                .unwrap_err()
                .code,
            "FINANCE_ACTOR_SESSION_REQUIRED"
        );
    }

    #[tokio::test]
    async fn finance_development_actor_company_system_resolves_without_user_headers() {
        let mut headers = HeaderMap::new();
        headers.insert(CONTEXT_COMPANY, HeaderValue::from_static("acme-co"));
        let actor = resolve_actor(
            &CompanySystemFinanceActorContextPort,
            "",
            "acme-co",
            &headers,
            "finance.write",
        )
        .await
        .unwrap();
        assert_eq!(actor.user_id, "system");
        assert_eq!(actor.assignment_id, "system");
        assert_eq!(actor.company_id, "acme-co");
        assert_eq!(actor.branch_id, None);
        assert_eq!(actor.department_id, None);
        assert!(actor.has_permission("finance.read"));
        assert!(actor.has_permission("finance.write"));
        let selected = resolve_actor(
            finance_company_actor(true).as_ref(),
            "",
            "acme-co",
            &headers,
            "finance.write",
        )
        .await
        .unwrap();
        assert_eq!(selected.user_id, "system");
        assert_eq!(selected.assignment_id, "system");
        assert!(selected.validate().is_ok());
        assert_eq!(
            resolve_actor(
                &DevelopmentFinanceActorContextPort,
                "",
                "acme-co",
                &headers,
                "finance.write",
            )
            .await
            .unwrap_err()
            .code,
            "FINANCE_ACTOR_SESSION_REQUIRED"
        );
        assert_eq!(
            resolve_actor(
                &CompanySystemFinanceActorContextPort,
                "",
                "acme-co",
                &HeaderMap::new(),
                "finance.write",
            )
            .await
            .unwrap_err()
            .code,
            "FINANCE_ACTOR_SESSION_REQUIRED"
        );
        assert_eq!(
            resolve_actor(
                &CompanySystemFinanceActorContextPort,
                "",
                "other-co",
                &headers,
                "finance.write",
            )
            .await
            .unwrap_err()
            .code,
            "FINANCE_ACTOR_SCOPE_MISMATCH"
        );
    }

    #[tokio::test]
    async fn finance_development_actor_company_system_denies_outside_test_and_development() {
        let mut headers = HeaderMap::new();
        headers.insert(CONTEXT_COMPANY, HeaderValue::from_static("acme-co"));
        assert_eq!(
            resolve_actor(
                finance_company_actor(false).as_ref(),
                "",
                "acme-co",
                &headers,
                "finance.write",
            )
            .await
            .unwrap_err()
            .code,
            "FINANCE_ACTOR_SESSION_REQUIRED"
        );
        assert_eq!(
            resolve_actor(
                finance_company_actor(false).as_ref(),
                "",
                "acme-co",
                &seeded_headers(),
                "finance.write",
            )
            .await
            .unwrap_err()
            .code,
            "FINANCE_ACTOR_SESSION_REQUIRED"
        );
    }

    #[tokio::test]
    async fn finance_development_actor_rejects_duplicate_and_mismatch() {
        let port = DevelopmentFinanceActorContextPort;
        let mut duplicate = seeded_headers();
        duplicate.append(CONTEXT_USER, HeaderValue::from_static("user-2"));
        assert_eq!(
            resolve_actor(&port, "", "acme-co", &duplicate, "finance.write")
                .await
                .unwrap_err()
                .code,
            "FINANCE_ACTOR_SESSION_REQUIRED"
        );
        let headers = seeded_headers();
        assert_eq!(
            resolve_actor(&port, "", "other-co", &headers, "finance.write")
                .await
                .unwrap_err()
                .code,
            "FINANCE_ACTOR_SCOPE_MISMATCH"
        );
    }

    #[tokio::test]
    async fn finance_actor_selector_denies_outside_test_and_development() {
        let headers = seeded_headers();
        assert_eq!(
            resolve_actor(
                finance_actor(false).as_ref(),
                "",
                "acme-co",
                &headers,
                "finance.write",
            )
            .await
            .unwrap_err()
            .code,
            "FINANCE_ACTOR_SESSION_REQUIRED"
        );
        assert!(
            resolve_actor(
                finance_actor(true).as_ref(),
                "",
                "acme-co",
                &headers,
                "finance.write",
            )
            .await
            .is_ok()
        );
    }

    #[tokio::test]
    async fn finance_lane4_actor_selector_resolves_read_and_denies_outside_development() {
        let headers = seeded_headers();
        let actor = resolve_actor(
            finance_actor(true).as_ref(),
            "simulation.erpxbrowser.test",
            "simulation",
            &headers,
            "finance.read",
        )
        .await
        .unwrap();
        assert_eq!(actor.company_id, "acme-co");
        assert_eq!(actor.user_id, "user-1");
        assert_eq!(actor.assignment_id, "assignment-1");
        assert!(actor.has_permission("finance.read"));
        assert_eq!(
            resolve_actor(
                finance_actor(false).as_ref(),
                "simulation.erpxbrowser.test",
                "simulation",
                &headers,
                "finance.read",
            )
            .await
            .unwrap_err()
            .code,
            "FINANCE_ACTOR_SESSION_REQUIRED"
        );
        let mut no_assignment = seeded_headers();
        no_assignment.remove(CONTEXT_ASSIGNMENT);
        assert_eq!(
            resolve_actor(
                finance_actor(true).as_ref(),
                "simulation.erpxbrowser.test",
                "simulation",
                &no_assignment,
                "finance.read",
            )
            .await
            .unwrap_err()
            .code,
            "FINANCE_ACTOR_SESSION_REQUIRED"
        );
    }

    #[test]
    fn serialization_retryable_code_maps_to_retryable_persistence() {
        let retryable = BusinessError::new(
            FailureKind::Unavailable,
            SERIALIZATION_RETRYABLE_CODE,
            "The native Finance owner write is unavailable.",
        );
        match owner_write_transaction_error(retryable) {
            PgTransactionError::Persistence(error) => {
                assert_eq!(error.code, "FINANCE_OWNER_WRITE_SERIALIZATION");
                assert_eq!(error.sql_state(), Some("40001"));
                assert!(error.retryable());
            }
            PgTransactionError::Business(error) => panic!("expected persistence, got {error:?}"),
        }
        match owner_write_transaction_error(unavailable()) {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "FINANCE_OWNER_WRITE_UNAVAILABLE");
            }
            PgTransactionError::Persistence(error) => panic!("expected business, got {error:?}"),
        }
    }

    #[test]
    fn outer_retry_covers_only_exhausted_serialization_persistence() {
        let serialization = PgTransactionError::Persistence(
            PersistenceError::serialization_failure("FINANCE_OWNER_WRITE_SERIALIZATION"),
        );
        assert!(owner_write_outer_retryable(&serialization, 0));
        assert!(owner_write_outer_retryable(
            &serialization,
            OWNER_WRITE_MAX_ATTEMPTS - 2
        ));
        assert!(!owner_write_outer_retryable(
            &serialization,
            OWNER_WRITE_MAX_ATTEMPTS - 1
        ));
        let business = PgTransactionError::Business(unavailable());
        assert!(!owner_write_outer_retryable(&business, 0));
        let plain = PgTransactionError::Persistence(PersistenceError::new(
            "POSTGRES_OPERATION_FAILED",
        ));
        assert!(!owner_write_outer_retryable(&plain, 0));
    }
}
