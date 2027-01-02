//! Finance hospitality tax documents (register L14): GET-only launch mount.
//!
//! The owner router (`hospitality_tax_documents_router_r3`) registers GET
//! and POST on the one path
//! `/api/v1/holdings/{holding_slug}/hospitality-tax-documents`. The
//! retained TS handler serves GET only (no POST export at HEAD), so this
//! module mounts the router behind a GET-only shim backend: the view
//! delegates to the real owner backend, the command fails closed
//! unavailable until the lead settles decision D1 (see lane REPORT §6).
//! Land the shim removal + POST pin as the D1-A flip; do not pin POST
//! while the shim is in place.
//!
//! Session proof mirrors the PMS hospitality-setup resolver in
//! `holding_route_mounts` (Account inbound proof -> sealed work context)
//! adapted to the Finance `HospitalityTaxDocumentsSessionPort`:
//! `CapturedHoldingMutation::resolve_read` supplies the complete-CAS-or
//! none selection semantics, `SelectedAssignment` leaves the TS view
//! permission gate (`finance.read` or source read permission) to the
//! owner use case, which owns the exact error code and message.

use crate::private_development_api::DevelopmentApiConfiguration;
use axum::Router;
use erpx_finance_server::public::hospitality_tax_documents::{
    HospitalityTaxDocumentsBackend, HospitalityTaxDocumentsHttpBackend,
    HospitalityTaxDocumentsHttpCommandRequest, HospitalityTaxDocumentsHttpFuture,
    HospitalityTaxDocumentsHttpViewRequest, HospitalityTaxDocumentsSession,
    HospitalityTaxDocumentsSessionFuture, HospitalityTaxDocumentsSessionPort,
    PgTaxDocumentEnabledPort, TaxDocumentActor, TaxDocumentResult, TaxDocumentView,
};
use erpx_finance_server::public::native_r3_hospitality_tax_documents::{
    HospitalityTaxDocumentsR3Target, hospitality_tax_documents_router_r3,
};
use erpx_identity_access_server::public::effective_authority::{
    HoldingWorkAuthorizer, WorkAuthorizationRequest, WorkPermissionRequirement,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, HoldingId};
use std::sync::Arc;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_HOSPITALITY_TAX_DOCUMENTS_UNAVAILABLE",
        "The hospitality tax document store is unavailable.",
    )
}

fn scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FINANCE_HOSPITALITY_TAX_DOCUMENTS_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Milliseconds since the Unix epoch (0 before the epoch); only used for
/// the sealed-context expiry check below.
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

/// Read-only source preparation is a no-op (the view takes no authority
/// locks), mirroring `HospitalitySetupSources`.
#[derive(Clone, Copy)]
struct HospitalityTaxSources;

impl erpx_identity_access_server::public::effective_authority::HoldingWorkSourcePreparation
    for HospitalityTaxSources
{
    fn prepare<'c>(
        &'c self,
        _connection: &'c mut sqlx::PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { Ok(()) })
    }
}

/// Composition session port: Account proof -> sealed work context ->
/// owned `HospitalityTaxDocumentsSession`. The router has already
/// proved the exact `(host, holding_slug)` target; holding/company
/// equality is re-checked against the sealed selection inside the
/// authorizer closure, so no actor is ever minted from headers alone.
struct HospitalityTaxSessionPort {
    policy: Arc<erpx_identity_access_server::public::AccountPolicy>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding_id: HoldingId,
    company: CompanyId,
}

impl HospitalityTaxDocumentsSessionPort for HospitalityTaxSessionPort {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        _holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> HospitalityTaxDocumentsSessionFuture<'a> {
        use crate::http_scope::BusinessScopeSlugs;
        Box::pin(async move {
            let inbound = erpx_identity_access_server::public::account_inbound_http::parse_inbound_account_request(
                &self.policy,
                headers,
            )?;
            if !matches!(
                inbound.audience(),
                erpx_identity_access_server::public::RequestAudience::Holding { .. }
            ) {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "NOT_FOUND",
                    "Not found.",
                ));
            }
            let (branch, department) =
                crate::finance_journal_detail_http::FinanceJournalReadScopeHeaders
                    .slugs(headers)?;
            let input = erpx_identity_access_server::public::account_inbound_http::CapturedHoldingMutation::capture(
                headers,
                branch,
                department,
            )
            .resolve_read(self.company.clone())?;
            let holding = self.holding_id.clone();
            let company = self.company.clone();
            let session = self
                .authorizer
                .execute_with_sources(
                    host,
                    inbound.into_proof(),
                    input,
                    WorkAuthorizationRequest {
                        permission: WorkPermissionRequirement::SelectedAssignment,
                        module: Some("finance".into()),
                        destination: "finance/hospitality-tax-documents".into(),
                        api: true,
                    },
                    HospitalityTaxSources,
                    move |_connection, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        Box::pin(async move {
                            if current.expires_at() <= now_ms() {
                                return Err(BusinessError::new(
                                    FailureKind::Conflict,
                                    "WORK_CONTEXT_CHANGED",
                                    "Your selected work context changed. Review the current workspace and role.",
                                )
                                .into());
                            }
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope_required().into());
                            }
                            let workspace = current.selection().workspace();
                            let assignment = current.selection().assignment();
                            Ok(HospitalityTaxDocumentsSession::new(
                                TaxDocumentActor {
                                    user_id: current.user_id().as_str().to_owned(),
                                    company_id: workspace.company_id.as_str().to_owned(),
                                    branch_id: workspace
                                        .branch_id
                                        .as_ref()
                                        .map(|value| value.as_str().to_owned()),
                                    department_id: workspace
                                        .department_id
                                        .as_ref()
                                        .map(|value| value.as_str().to_owned()),
                                    beta: current.beta(),
                                    permissions: current
                                        .command_iam_metadata()
                                        .permissions
                                        .clone(),
                                },
                                assignment.id.as_str().to_owned(),
                                current.selection().revision(),
                                assignment.version,
                            ))
                        })
                    },
                )
                .await
                .map_err(business)?;
            Ok(session)
        })
    }
}

/// GET-only shim over the owner backend (decision D1 pending): the
/// view delegates unchanged; the command fails closed unavailable
/// before any session or owner call, so the mounted POST route stays
/// inert and unpinned. D1-A flip: delete this wrapper, bind
/// `HospitalityTaxDocumentsBackend` directly, add the POST pin row.
struct GetOnlyHospitalityTaxBackend {
    inner: HospitalityTaxDocumentsBackend,
}

impl HospitalityTaxDocumentsHttpBackend for GetOnlyHospitalityTaxBackend {
    fn tax_document_view<'a>(
        &'a self,
        request: HospitalityTaxDocumentsHttpViewRequest<'a>,
    ) -> HospitalityTaxDocumentsHttpFuture<'a, TaxDocumentView> {
        self.inner.tax_document_view(request)
    }

    fn tax_document_command<'a>(
        &'a self,
        _request: HospitalityTaxDocumentsHttpCommandRequest<'a>,
    ) -> HospitalityTaxDocumentsHttpFuture<'a, TaxDocumentResult> {
        Box::pin(async move { Err(unavailable()) })
    }
}

/// Merge the hospitality tax-document router into the private API
/// router. `pools[0]` is the Control pool; `pools[i + 1]` is the pool
/// for `config.holdings[i]` (the caller in `holding_route_mounts::mount`
/// has already enforced the pool-count precondition). Holdings with
/// no registered Company are skipped, mirroring the hospitality-setup
/// mount; with no targets the router is returned unchanged.
pub fn mount(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Router, &'static str> {
    let mut targets = Vec::new();
    for (i, holding) in config.holdings.iter().enumerate() {
        let Some(company) = config.holding_company(&holding.registration.holding_id) else {
            continue;
        };
        let company =
            CompanyId::new(&company).map_err(|_| "PRIVATE_API_FINANCE_HOSPITALITY_TAX_INVALID")?;
        let authorizer = Arc::new(
            HoldingWorkAuthorizer::new(
                pools[0].clone(),
                pools[i + 1].clone(),
                holding.registration.holding_id.clone(),
                (*config.account_policy()).clone(),
                Arc::new(erpx_identity_access_server::public::SystemAccountClock),
                config.configured_holdings(),
            )
            .map_err(|_| "PRIVATE_API_FINANCE_HOSPITALITY_TAX_INVALID")?,
        );
        let sessions = Arc::new(HospitalityTaxSessionPort {
            policy: config.account_policy().clone(),
            authorizer,
            holding_id: holding.registration.holding_id.clone(),
            company,
        });
        // The rollout port is never consulted on the GET path (the use
        // case asserts enablement on commands only); bind the
        // production Pg port now so the D1-A flip is shim removal
        // only. `production` mirrors the TS `NODE_ENV=production`
        // read inside `assertProductionModuleEnabled`.
        let enabled = Arc::new(PgTaxDocumentEnabledPort::new(
            pools[i + 1].clone(),
            config.environment() == "production",
        ));
        let backend = HospitalityTaxDocumentsBackend::new(pools[i + 1].clone(), sessions, enabled);
        targets.push(HospitalityTaxDocumentsR3Target::over_backend(
            holding.host.clone(),
            holding.registration.slug.clone(),
            format!("https://{}", holding.host),
            Arc::new(GetOnlyHospitalityTaxBackend { inner: backend }),
        ));
    }
    if targets.is_empty() {
        return Ok(router);
    }
    Ok(router.merge(
        hospitality_tax_documents_router_r3(targets)
            .map_err(|_| "PRIVATE_API_FINANCE_HOSPITALITY_TAX_INVALID")?,
    ))
}
