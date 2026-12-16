//! Composition session and purchase binds for the native country-pack
//! writes router. The authorizer proves the Holding selection; the
//! owner adapter re-validates inputs and source fences on the same
//! serializable unit.
use crate::business_http::BusinessScopeSlugs;
use erpx_commercial_server::public::purchase_after::write_purchase_shadow_checked_observation;
use erpx_commercial_server::public::purchase_command_boundary::{
    PurchaseCommandBoundary, PurchaseCommandScope,
};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PackageEnforcementMode, current_package_catalogue,
    lock_purchase_read_sources,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::parse_inbound_account_request,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest, WorkPermissionRequirement,
    },
    work_context::{HoldingWorkContextInspector, HoldingWorkspaceRequest},
};
use erpx_people_payroll_server::public::native_r3_people_country_packs::{
    CREATE_OPERATION, CountryPackActor, CountryPackWriteFuture, CountryPackWriteKind,
    CountryPackWriteRequest, CountryPackWriteResponse, CountryPackWritesBackend,
    country_pack_receipt_prior, create_country_pack, transition_country_pack, transition_operation,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId,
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
        "PEOPLE_PAYROLL_COUNTRY_PACKS_UNAVAILABLE",
        "The country-pack writes are unavailable.",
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

const PURCHASE_CAPABILITY: &str = "people.payroll";

/// Begin the purchase-command boundary. The caller already probed the
/// receipt prior by key, so a replay runs under `history`, a create
/// under `new-work`, and a transition under `settle-existing`, exactly
/// like the retained TS purpose switch.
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

fn country_pack_actor(current: &AuthorizedWorkContext) -> CountryPackActor {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    CountryPackActor {
        user_id: current.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        company_id: workspace.company_id.as_str().to_owned(),
        holding_id: current.holding_id().as_str().to_owned(),
        person_user_ids: current
            .command_iam_metadata()
            .person_user_ids
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect(),
    }
}

/// Source fences taken before the closure body: purchase read locks
/// only. TS create/transition take no pp source locks beyond the
/// owner commit guards; see final-pay REPORT.md decision L2.
#[derive(Clone, Copy)]
struct CountryPacksSources;

impl HoldingWorkSourcePreparation for CountryPacksSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_purchase_read_sources(&mut *connection).await?;
            Ok(())
        })
    }
}

pub struct PeopleCountryPacksBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding: HoldingId,
    company: CompanyId,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> PeopleCountryPacksBackend<C> {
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

    fn access(kind: &CountryPackWriteKind) -> WorkAuthorizationRequest {
        let permission = match kind {
            CountryPackWriteKind::Create => "payroll.prepare",
            CountryPackWriteKind::Transition { .. } => "people.compensation.approve",
        };
        WorkAuthorizationRequest {
            permission: WorkPermissionRequirement::AnyOf(vec![permission.into()]),
            module: Some("people_payroll".into()),
            destination: kind.destination().into(),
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
        kind: CountryPackWriteKind,
        body: Value,
        key: CommandKey,
    ) -> Result<CountryPackWriteResponse, Error> {
        let holding = self.holding.clone();
        let company = self.company.clone();
        let clock = self.clock.clone();
        let expected = company.clone();
        let access = Self::access(&kind);
        let input = move || {
            let mut request = selection;
            if request.company_id != expected {
                return Err(scope());
            }
            request.mutation = true;
            Ok(request)
        };
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                access,
                CountryPacksSources,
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
                        let permission = match &kind {
                            CountryPackWriteKind::Create => "payroll.prepare",
                            CountryPackWriteKind::Transition { .. } => {
                                "people.compensation.approve"
                            }
                        };
                        current.require_permission(permission)?;
                        let actor = country_pack_actor(current);
                        let now = clock.now();
                        let prior = country_pack_receipt_prior(connection, &key).await?;
                        let (operation, purpose) = match &kind {
                            CountryPackWriteKind::Create => {
                                (CREATE_OPERATION.to_owned(), CapabilityPurpose::NewWork)
                            }
                            CountryPackWriteKind::Transition { .. } => {
                                let status = body
                                    .get("status")
                                    .and_then(Value::as_str)
                                    .unwrap_or_default()
                                    .to_owned();
                                (
                                    transition_operation(&status),
                                    CapabilityPurpose::SettleExisting,
                                )
                            }
                        };
                        let _ = operation;
                        let purpose = if prior {
                            CapabilityPurpose::History
                        } else {
                            purpose
                        };
                        let boundary = begin_purchase(
                            connection,
                            &holding,
                            &company,
                            &key,
                            purpose,
                        )
                        .await?;
                        let data = match &kind {
                            CountryPackWriteKind::Create => {
                                create_country_pack(connection, &actor, &body, &key, now.get())
                                    .await?
                            }
                            CountryPackWriteKind::Transition { pack_id } => {
                                transition_country_pack(
                                    connection,
                                    &actor,
                                    pack_id,
                                    &body,
                                    &key,
                                    now.get(),
                                )
                                .await?
                            }
                        };
                        complete_purchase(boundary, connection, &holding).await?;
                        Ok(CountryPackWriteResponse { data })
                    })
                },
            )
            .await
    }
}

impl<C: Clock + Send + Sync + 'static> CountryPackWritesBackend for PeopleCountryPacksBackend<C> {
    fn command<'a>(
        &'a self,
        request: CountryPackWriteRequest<'a>,
    ) -> CountryPackWriteFuture<'a, CountryPackWriteResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.execute(
                request.host,
                proof,
                selection,
                request.kind.clone(),
                request.body.clone(),
                request.key.clone(),
            )
            .await
            .map_err(business)
        })
    }
}
