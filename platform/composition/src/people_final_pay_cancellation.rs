//! Composition session and purchase binds for the native final-pay
//! cancellation router. The authorizer proves the Holding selection; the
//! owner adapter re-checks the cancellation grant and source fences on the
//! same serializable unit.
use crate::business_http::BusinessScopeSlugs;
use erpx_commercial_server::public::purchase_after::write_purchase_shadow_checked_observation;
use erpx_commercial_server::public::purchase_command_boundary::{
    PurchaseCommandBoundary, PurchaseCommandScope,
};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PackageEnforcementMode, PgCompanyPurchaseReader, PurchaseRequest,
    current_package_catalogue, lock_purchase_read_sources,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::parse_inbound_account_request,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest, WorkPermissionRequirement,
    },
    work_context::{HoldingWorkContextInspector, HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_people_payroll_server::public::final_pay_cancellation::{
    FinalPayCancellationActor, cancel_final_pay_preparation, cancellation_grant,
    cancellation_receipt_prior, grant_forbidden, lock_final_pay_cancellation_sources,
    read_final_pay_cancellation,
};
use erpx_people_payroll_server::public::final_pay_cancellation_http::{
    FinalPayCancellationHttpBackend, FinalPayCancellationHttpFuture, FinalPayCancellationHttpKind,
    FinalPayCancellationHttpRequest, FinalPayCancellationHttpResponse,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, "COMPANY_SCOPE_REQUIRED", "Use the selected Company workspace.")
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_FINAL_PAY_CANCELLATION_UNAVAILABLE",
        "The final-pay cancellation is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn payroll_purchase_mode() -> Result<PackageEnforcementMode, BusinessError> {
    let raw =
        std::env::var("ERPX_PEOPLE_PACKAGE_ENFORCEMENT").unwrap_or_else(|_| "disabled".to_owned());
    let mode = match raw.as_str() {
        "disabled" => PackageEnforcementMode::Disabled,
        "shadow" => PackageEnforcementMode::Shadow,
        "enforced" => PackageEnforcementMode::Enforced,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != PackageEnforcementMode::Disabled
        && std::env::var("ERPX_ENVIRONMENT").as_deref() != Ok("local")
    {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

fn payroll_purchase_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PACKAGE_CAPABILITY_CHANGED",
        "Payroll package access changed. Reload and review before retrying.",
    )
}

const PURCHASE_CAPABILITY: &str = "people.payroll";

/// Begin the purchase-command boundary. The caller already probed the
/// receipt prior by key, so a replay runs under `history` and a new cancel
/// under `settle-existing`, exactly like the retained TS purpose switch.
async fn begin_purchase(
    connection: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    key: &CommandKey,
    purpose: CapabilityPurpose,
) -> Result<Option<PurchaseCommandBoundary>, Error> {
    let mode = payroll_purchase_mode()?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(None);
    }
    let catalogue = current_package_catalogue()?;
    let mut boundary = PurchaseCommandBoundary::new(
        mode,
        key.as_str(),
        PurchaseCommandScope {
            company_id: company.clone(),
            capability: PURCHASE_CAPABILITY.to_owned(),
            purpose,
        },
    )?;
    if let Some(active) = boundary.as_mut() {
        active.begin(connection, holding, &catalogue).await?;
    }
    Ok(boundary)
}

async fn complete_purchase(
    boundary: Option<PurchaseCommandBoundary>,
    connection: &mut PgConnection,
    holding: &HoldingId,
) -> Result<(), Error> {
    let Some(mut boundary) = boundary else {
        return Ok(());
    };
    let catalogue = current_package_catalogue()?;
    let receipt = boundary.complete(connection, holding, &catalogue).await?;
    if let Some(observation) = receipt.observation {
        write_purchase_shadow_checked_observation(&mut std::io::stderr(), &observation);
    }
    Ok(())
}

/// One bounded purchase inspection. Disabled mode allows, matching the
/// retained read contract.
async fn purchase_allowed(
    connection: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    purpose: CapabilityPurpose,
    now: TimestampMillis,
) -> Result<bool, Error> {
    let mode = payroll_purchase_mode()?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(true);
    }
    let catalogue = current_package_catalogue()?;
    let mut reader =
        PgCompanyPurchaseReader::new(holding.clone(), company.clone(), connection, &catalogue);
    let inspection = reader
        .inspect(
            &PurchaseRequest {
                capabilities: vec![PURCHASE_CAPABILITY.to_owned()],
                purpose,
                mode,
            },
            now,
        )
        .await
        .map_err(business)?;
    Ok(inspection.access.iter().any(|access| {
        access.capability == PURCHASE_CAPABILITY && access.allowed_by_mode
    }))
}

fn context(current: &AuthorizedWorkContext) -> Value {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    serde_json::json!({
        "userId": current.user_id().as_str(),
        "holdingId": current.holding_id().as_str(),
        "companyId": workspace.company_id.as_str(),
        "branchId": workspace.branch_id.as_ref().map(|value| value.as_str()),
        "departmentId": workspace.department_id.as_ref().map(|value| value.as_str()),
        "branchSlug": workspace.branch_slug,
        "departmentSlug": workspace.department_slug,
        "assignmentId": assignment.id.as_str(),
        "assignmentVersion": assignment.version,
        "revision": selected.revision(),
        "role": assignment.role,
        "assignmentScopeKind": match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        },
        "modules": current.modules(),
        "permissions": current.command_iam_metadata().permissions,
        "expiresAt": current.expires_at(),
    })
}

fn final_pay_actor(
    current: &AuthorizedWorkContext,
) -> Result<FinalPayCancellationActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    Ok(FinalPayCancellationActor {
        user_id: current.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        company_id: workspace.company_id.as_str().to_owned(),
        holding_id: current.holding_id().as_str().to_owned(),
        scope_kind: match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        }
        .to_owned(),
        person_user_ids: current
            .command_iam_metadata()
            .person_user_ids
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect(),
    })
}

fn command_key(key: Option<CommandKey>) -> Result<CommandKey, BusinessError> {
    key.ok_or_else(|| BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required."))
}

/// Source fences taken before the closure body: purchase read locks, then
/// the owner writer fences. TS additionally locks package-settlement
/// sources and the queued-authority table; see REPORT.md decision L2.
#[derive(Clone, Copy)]
struct FinalPaySources;

impl HoldingWorkSourcePreparation for FinalPaySources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            {
                let _preparation = lock_purchase_read_sources(&mut *connection).await?;
            }
            lock_final_pay_cancellation_sources(connection).await
        })
    }
}

pub struct PeopleFinalPayBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding: HoldingId,
    company: CompanyId,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> PeopleFinalPayBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding: HoldingId,
        company: CompanyId,
        clock: Arc<C>,
    ) -> Self {
        Self {
            policy,
            scopes,
            authorizer,
            holding,
            company,
            clock,
        }
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: WorkPermissionRequirement::AnyOf(vec!["payroll.prepare".into()]),
            module: Some("people_payroll".into()),
            destination: "people/payroll".into(),
            api: true,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.company.clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            },
        ))
    }

    async fn execute(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        kind: FinalPayCancellationHttpKind,
        body: Value,
        key: Option<CommandKey>,
    ) -> Result<FinalPayCancellationHttpResponse, Error> {
        let holding = self.holding.clone();
        let company = self.company.clone();
        let clock = self.clock.clone();
        let expected = company.clone();
        let mutation = kind.is_mutation();
        let input = move || {
            let mut request = selection;
            if request.company_id != expected {
                return Err(scope());
            }
            request.mutation = mutation;
            Ok(request)
        };
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                Self::access(),
                FinalPaySources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let kind = kind.clone();
                    let body = body.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("payroll.prepare")?;
                        let actor = final_pay_actor(current)?;
                        let stamp = format!(
                            "{}|{}|{}|{}|{}|{}",
                            actor.user_id,
                            actor.assignment_id,
                            actor.role,
                            actor.company_id,
                            actor.holding_id,
                            actor.scope_kind
                        );
                        if !cancellation_grant(connection, &actor).await? {
                            return Err(grant_forbidden().into());
                        }
                        let now = clock.now();
                        let data = match kind {
                            FinalPayCancellationHttpKind::Read { run_id } => {
                                if !purchase_allowed(
                                    connection,
                                    &holding,
                                    &company,
                                    CapabilityPurpose::History,
                                    now,
                                )
                                .await?
                                {
                                    return Err(payroll_purchase_forbidden().into());
                                }
                                let mut view =
                                    read_final_pay_cancellation(connection, &actor, &run_id).await?;
                                let settle_existing = purchase_allowed(
                                    connection,
                                    &holding,
                                    &company,
                                    CapabilityPurpose::SettleExisting,
                                    now,
                                )
                                .await?;
                                if !settle_existing {
                                    view.can_cancel = false;
                                }
                                serde_json::to_value(view).map_err(|_| unavailable())?
                            }
                            FinalPayCancellationHttpKind::Cancel { run_id } => {
                                let key = command_key(key)?;
                                let prior = cancellation_receipt_prior(connection, &key).await?;
                                let boundary = begin_purchase(
                                    connection,
                                    &holding,
                                    &company,
                                    &key,
                                    if prior {
                                        CapabilityPurpose::History
                                    } else {
                                        CapabilityPurpose::SettleExisting
                                    },
                                )
                                .await?;
                                let data = cancel_final_pay_preparation(
                                    connection,
                                    &actor,
                                    &run_id,
                                    &body,
                                    &key,
                                    now.get(),
                                )
                                .await?;
                                if !cancellation_grant(connection, &actor).await?
                                    || stamp
                                        != format!(
                                            "{}|{}|{}|{}|{}|{}",
                                            actor.user_id,
                                            actor.assignment_id,
                                            actor.role,
                                            actor.company_id,
                                            actor.holding_id,
                                            actor.scope_kind
                                        )
                                {
                                    return Err(grant_forbidden().into());
                                }
                                complete_purchase(boundary, connection, &holding).await?;
                                data
                            }
                        };
                        Ok(FinalPayCancellationHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
}

impl<C: Clock + Send + Sync + 'static> FinalPayCancellationHttpBackend
    for PeopleFinalPayBackend<C>
{
    fn command<'a>(
        &'a self,
        request: FinalPayCancellationHttpRequest<'a>,
    ) -> FinalPayCancellationHttpFuture<'a, FinalPayCancellationHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.execute(
                request.host,
                proof,
                selection,
                request.kind.clone(),
                request.body.clone(),
                request.key.cloned(),
            )
            .await
            .map_err(business)
        })
    }
}
