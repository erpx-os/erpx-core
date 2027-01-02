//! Composition backend for `finance_payment_export_http`:
//! released-payment export (`POST .../finance/payments/export`).
//!
//! Account session + Holding audience from the inbound
//! request headers (the trait request carries no token
//! field; `headers` is the token carrier, parsed by
//! `parse_inbound_account_request` into a proof), Company
//! from the `x-erpx-context-company` gateway header,
//! permission + fresh-actor recheck + purchase witness
//! (`finance.banking`, purpose `history`, the retained
//! `withFinancePurchasedCommand` purpose for this operation)
//! inside the serializable Holding unit, owner lock sources
//! prepared before the unit and re-acquired inside it, then
//! the owner command on that unit. The witness is
//! revalidated after the owner command commits, so a
//! revocation landing mid-unit fails closed.
//!
//! Idempotency-Key: the owner router already validated the
//! unique `idempotency-key` header into `request.key:
//! &CommandKey` before calling this trait; the backend
//! clones the validated key and never re-reads the header.
//! Replay/fingerprint handling stays in the owner command.
use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, PurchaseWitness, lock_commercial_authority_sources,
};
use erpx_finance_server::public::finance_payment_export::{
    PaymentExportActor, PaymentExportFacts, export_payment_file,
    lock_finance_payment_export_sources,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    selected_command_authority::require_selected_actor_current,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_FINANCE_REQUIRED",
        "Use a current Company Finance assignment.",
    )
}

fn business_export(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_PAYMENT_EXPORT_UNAVAILABLE",
            "The payment export is unavailable.",
        ),
    }
}

#[derive(Clone, Copy)]
struct PaymentExportSources;

impl HoldingWorkSourcePreparation for PaymentExportSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_finance_payment_export_sources(c).await?;
            lock_commercial_authority_sources(c).await
        })
    }
}

/// Organization-id actor for the owner fingerprint. The TS
/// authority/iam facts stay unset: no synchronous composition
/// accessor exposes the TS WorkContext projections, so Rust-
/// written receipts are self-consistent while a TS-minted
/// key replayed here fails closed as an idempotency conflict
/// (payment-command precedent).
pub(crate) fn payment_export_actor(current: &AuthorizedWorkContext) -> PaymentExportActor {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    PaymentExportActor {
        user_id: current.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        authority: None,
        iam: None,
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
    }
}

struct Inspect<'a> {
    holding: &'a HoldingId,
    company: &'a CompanyId,
    catalogue: &'a CommercialCatalogue,
    mode: PackageEnforcementMode,
    capability: &'a str,
    purpose: CapabilityPurpose,
    now: TimestampMillis,
}

async fn inspect_allowed(
    c: &mut PgConnection,
    a: Inspect<'_>,
) -> Result<(bool, Option<PurchaseWitness>), Error> {
    if a.mode == PackageEnforcementMode::Disabled {
        return Ok((false, None));
    }
    let inspection =
        PgCompanyPurchaseReader::new(a.holding.clone(), a.company.clone(), &mut *c, a.catalogue)
            .inspect(
                &PurchaseRequest {
                    capabilities: vec![a.capability.to_owned()],
                    purpose: a.purpose,
                    mode: a.mode,
                },
                a.now,
            )
            .await?;
    let witness = inspection.require_allowed()?.clone();
    let purchased = inspection.access.iter().all(|a| a.allowed_by_mode);
    Ok((purchased, Some(witness)))
}

async fn revalidate_allowed(
    c: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    catalogue: &CommercialCatalogue,
    witness: &PurchaseWitness,
    now: TimestampMillis,
) -> Result<(), Error> {
    PgCompanyPurchaseReader::new(holding.clone(), company.clone(), &mut *c, catalogue)
        .revalidate(witness, now)
        .await?
        .require_allowed()?;
    Ok(())
}

pub struct FinancePaymentExportBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
}

impl FinancePaymentExportBackend {
    fn session(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, CapturedHoldingMutation, CompanyId), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        let company = unique_request_header(headers, "x-erpx-context-company")?
            .filter(|value| !value.is_empty() && value.len() <= 200)
            .ok_or_else(scope)?;
        let captured = CapturedHoldingMutation::capture(headers, branch, department);
        Ok((
            inbound.into_proof(),
            captured,
            CompanyId::new(company)?,
        ))
    }
}

impl erpx_finance_server::public::finance_payment_export_http::FinancePaymentExportHttpBackend
    for FinancePaymentExportBackend
{
    fn export<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_payment_export_http::FinancePaymentExportRequest<'a>,
    ) -> erpx_finance_server::public::finance_payment_export_http::FinancePaymentExportHttpFuture<'a, erpx_finance_server::public::finance_payment_export::PaymentExportResult> {
        Box::pin(async move {
            let (proof, captured, company) = self.session(request.headers)?;
            let input_company = company.clone();
            let holding = self.holding.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let mode = self.purchase_mode;
            let command_key = request.key.clone();
            let input = request.input.clone();
            self.authorizer
                .execute_with_sources_deferred(
                    request.host,
                    proof,
                    move || {
                        let request = captured.resolve()?;
                        if request.company_id != input_company {
                            return Err(scope());
                        }
                        Ok(request)
                    },
                    WorkAuthorizationRequest {
                        permission: "finance.write".into(),
                        module: Some("finance".into()),
                        destination: "finance/payments".into(),
                        api: true,
                    },
                    PaymentExportSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission("finance.write")?;
                            let (purchased, witness) = inspect_allowed(
                                c,
                                Inspect {
                                    holding: &holding,
                                    company: &company,
                                    catalogue: &catalogue,
                                    mode,
                                    capability: "finance.banking",
                                    purpose: CapabilityPurpose::History,
                                    now: clock.now(),
                                },
                            )
                            .await?;
                            lock_finance_payment_export_sources(c).await?;
                            let actor = payment_export_actor(current);
                            let facts = PaymentExportFacts {
                                has_write_permission: current.has_permission("finance.write"),
                                purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let result = export_payment_file(
                                c,
                                &actor,
                                &facts,
                                &command_key,
                                &input,
                                clock.now().get(),
                            )
                            .await?;
                            if let Some(witness) = &witness {
                                revalidate_allowed(
                                    c,
                                    &holding,
                                    &company,
                                    &catalogue,
                                    witness,
                                    clock.now(),
                                )
                                .await?;
                            }
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_export)
        })
    }
}
