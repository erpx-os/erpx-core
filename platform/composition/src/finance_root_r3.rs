//! Secure composition for the native Finance root aggregate.
//!
//! The owner read executes on the caller's connection. This slice binds the
//! current Account session, selected IAM assignment/scopes, `finance.read` and
//! both `finance.banking` + `finance.accounting` purchased-history witnesses in
//! the same SERIALIZABLE Holding unit. The gateway stays on the retained
//! TypeScript route until authenticated parity is proven.

use crate::http_scope::BusinessScopeSlugs;
use axum::{
    Json, Router,
    extract::{Path, RawQuery, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_finance_server::public::finance_root_aggregate::{
    RootAggregate,
    domain::{canonical_envelope, invalid_request, missing},
    read_root_aggregate,
};
#[cfg(test)]
use erpx_finance_server::public::finance_root_aggregate::domain::unavailable;
use erpx_finance_server::public::journal_list::lock_journal_list_sources;
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_holding_bindings::ConfiguredHoldingRegistry,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    effective_authority::{
        HoldingWorkAuthorizer, HoldingWorkSourcePreparation, WorkAuthorizationRequest,
    },
    work_context::{ExpectedWorkSelection, HoldingWorkspaceRequest},
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::{collections::BTreeMap, sync::Arc};

type Error = PgTransactionError<BusinessError>;

/// Mirrors the owner transport bounds; the owner read is connection-addressable
/// while its private `handle` bounds are not.
const MAX_CHARTS: usize = 20_001;
const MAX_JOURNALS: usize = 51;
const MAX_INVOICES: usize = 101;
const MAX_PAYMENTS: usize = 101;

fn internal() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INTERNAL_ERROR",
        "The request could not be completed.",
    )
}

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_FINANCE_REQUIRED",
        "Use a current Company Finance assignment.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    let status = if error.code == "INTERNAL_ERROR" {
        StatusCode::INTERNAL_SERVER_ERROR
    } else {
        status(error.kind)
    };
    (
        status,
        Json(json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn response(error: Error) -> Response {
    match error {
        PgTransactionError::Business(error) => error_response(error),
        PgTransactionError::Persistence(_) => error_response(internal()),
    }
}

fn bounded_rows(rows: &[Value], max: usize) -> Result<(), BusinessError> {
    if rows.len() > max || rows.iter().any(|row| !matches!(row, Value::Object(_))) {
        Err(invalid_request())
    } else {
        Ok(())
    }
}

fn payload(aggregate: RootAggregate) -> Result<Value, BusinessError> {
    bounded_rows(&aggregate.charts, MAX_CHARTS)?;
    bounded_rows(&aggregate.journals, MAX_JOURNALS)?;
    bounded_rows(&aggregate.invoices, MAX_INVOICES)?;
    bounded_rows(&aggregate.payments, MAX_PAYMENTS)?;
    Ok(canonical_envelope(
        serde_json::to_value(aggregate).map_err(|_| internal())?,
    ))
}

/// The retained root wraps the native journal transport's non-200 results,
/// including an accounting-purchase denial, as a generic INTERNAL_ERROR. Keep
/// that wrapper only for the accounting step; banking and IAM denials stay
/// explicit.
fn accounting<T>(result: Result<T, Error>) -> Result<T, Error> {
    result.map_err(|error| match error {
        PgTransactionError::Business(_) => PgTransactionError::Business(internal()),
        PgTransactionError::Persistence(error) => PgTransactionError::Persistence(error),
    })
}

/// The root reads native journals first, so `finance.accounting` is always
/// enforced exactly as `FinanceJournalDetailService::list` does. Only the
/// `finance.banking` payment read follows the configured rollout mode.
fn purchase_requests(mode: PackageEnforcementMode) -> (PurchaseRequest, Option<PurchaseRequest>) {
    let accounting = PurchaseRequest {
        capabilities: vec!["finance.accounting".into()],
        purpose: CapabilityPurpose::History,
        mode: PackageEnforcementMode::Enforced,
    };
    let banking = (mode != PackageEnforcementMode::Disabled).then(|| PurchaseRequest {
        capabilities: vec!["finance.banking".into()],
        purpose: CapabilityPurpose::History,
        mode,
    });
    (accounting, banking)
}

fn bounded(value: Value) -> Response {
    let mut reply = (StatusCode::OK, Json(value)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        reply
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    reply
}

fn chart_id(raw: Option<&str>) -> Option<String> {
    // Legacy URLSearchParams.get returns the first occurrence and percent-decodes.
    url::form_urlencoded::parse(raw.unwrap_or("").as_bytes())
        .find(|(key, _)| key == "chartId")
        .map(|(_, value)| value.into_owned())
}

#[derive(Clone)]
pub struct FinanceRootConfiguration {
    holding: HoldingId,
    company: CompanyId,
    catalogue: Arc<CommercialCatalogue>,
    mode: PackageEnforcementMode,
}

impl FinanceRootConfiguration {
    pub fn new(
        holding: HoldingId,
        company: CompanyId,
        catalogue: Arc<CommercialCatalogue>,
        mode: PackageEnforcementMode,
    ) -> Result<Self, BusinessError> {
        Ok(Self {
            holding,
            company,
            catalogue,
            mode,
        })
    }

    pub fn company_id(&self) -> &CompanyId {
        &self.company
    }
}

impl HoldingWorkSourcePreparation for FinanceRootConfiguration {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            // The legacy root always reads the native journal list first, which
            // enforces finance.accounting History regardless of the rollout mode.
            lock_commercial_authority_sources(c).await?;
            lock_journal_list_sources(c).await
        })
    }
}

pub struct FinanceRootService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: FinanceRootConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> FinanceRootService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: FinanceRootConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    pub fn company_id(&self) -> &CompanyId {
        &self.configuration.company
    }

    pub async fn read<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        chart_id: Option<String>,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let company = self.configuration.company.clone();
        let input = move || {
            let mut request = input()?;
            if request.company_id != company {
                return Err(scope());
            }
            request.mutation = false;
            Ok(request)
        };
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        let mode = configuration.mode;
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                WorkAuthorizationRequest {
                    permission: "finance.read".into(),
                    module: Some("finance".into()),
                    destination: "finance".into(),
                    api: true,
                },
                configuration.clone(),
                move |c, current| {
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    let chart_id = chart_id.clone();
                    Box::pin(async move {
                        let holding = configuration.holding.clone();
                        let company = configuration.company.clone();
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("finance.read")?;
                        current.require_permission("module.finance.read")?;
                        let now = clock.now();
                        let (accounting_request, banking_request) = purchase_requests(mode);
                        let accounting_witness = accounting({
                            let mut reader = PgCompanyPurchaseReader::new(
                                holding.clone(),
                                company.clone(),
                                c,
                                &configuration.catalogue,
                            );
                            match reader.inspect(&accounting_request, now).await {
                                Ok(inspection) => inspection
                                    .require_allowed()
                                    .cloned()
                                    .map_err(Into::into),
                                Err(error) => Err(error),
                            }
                        })?;
                        let banking_witness = if let Some(request) = &banking_request {
                            Some({
                                let mut reader = PgCompanyPurchaseReader::new(
                                    holding.clone(),
                                    company.clone(),
                                    c,
                                    &configuration.catalogue,
                                );
                                reader
                                    .inspect(request, now)
                                    .await?
                                    .require_allowed()?
                                    .clone()
                            })
                        } else {
                            None
                        };
                        let aggregate = read_root_aggregate(
                            c,
                            company.as_str(),
                            chart_id.as_deref(),
                        )
                        .await?;
                        let data = payload(aggregate)?;
                        accounting({
                            let mut reader = PgCompanyPurchaseReader::new(
                                holding.clone(),
                                company.clone(),
                                c,
                                &configuration.catalogue,
                            );
                            match reader
                                .revalidate(&accounting_witness, clock.now())
                                .await
                            {
                                Ok(inspection) => {
                                    inspection.require_allowed().map(|_| ()).map_err(Into::into)
                                }
                                Err(error) => Err(error),
                            }
                        })?;
                        if let Some(witness) = &banking_witness {
                            let mut reader = PgCompanyPurchaseReader::new(
                                holding.clone(),
                                company.clone(),
                                c,
                                &configuration.catalogue,
                            );
                            reader
                                .revalidate(witness, clock.now())
                                .await?
                                .require_allowed()?;
                        }
                        erpx_identity_access_server::public::selected_command_authority::require_selected_actor_current(
                            c,
                            current,
                            clock.now().get(),
                        )
                        .await?;
                        if clock.now().get() >= current.expires_at() {
                            return Err(scope().into());
                        }
                        Ok(data)
                    })
                },
            )
            .await
    }
}

pub struct FinanceRootTarget<C> {
    pub host: String,
    pub holding_slug: String,
    pub service: Arc<FinanceRootService<C>>,
}

struct RootState<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: BTreeMap<(String, String, String), FinanceRootTarget<C>>,
}

pub fn finance_root_router<C: Clock + Send + Sync + 'static>(
    policy: Arc<AccountPolicy>,
    registry: Arc<ConfiguredHoldingRegistry>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: Vec<FinanceRootTarget<C>>,
) -> Result<Router, BusinessError> {
    policy.validate()?;
    let mut configured = BTreeMap::new();
    for target in targets {
        let valid = policy
            .audience(&target.host)
            .and_then(|audience| registry.expected_for_audience(&audience).ok())
            .is_some_and(|holding| {
                holding.slug == target.holding_slug
                    && holding.holding_id == target.service.configuration.holding
            });
        if !valid
            || configured
                .insert(
                    (
                        target.host.clone(),
                        target.holding_slug.clone(),
                        target.service.company_id().as_str().to_owned(),
                    ),
                    target,
                )
                .is_some()
        {
            return Err(BusinessError::invalid(
                "FINANCE_ROOT_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    if configured.is_empty() {
        return Err(BusinessError::invalid(
            "FINANCE_ROOT_CONFIGURATION_INVALID",
            "Use exact distinct registered Holding targets.",
        ));
    }
    Ok(Router::new()
        .route("/api/v1/holdings/{holding_slug}/finance", get(read::<C>))
        .with_state(Arc::new(RootState {
            policy,
            scopes,
            targets: configured,
        })))
}

fn expected(headers: &HeaderMap) -> Result<ExpectedWorkSelection, BusinessError> {
    let revision = unique_request_header(headers, "x-erpx-context-revision")?
        .ok_or_else(missing)?
        .parse()
        .map_err(|_| {
            BusinessError::invalid("VALIDATION_FAILED", "Use the current work revision.")
        })?;
    let assignment_version = unique_request_header(headers, "x-erpx-context-assignment-version")?
        .ok_or_else(missing)?
        .parse()
        .map_err(|_| {
            BusinessError::invalid("VALIDATION_FAILED", "Use the current assignment version.")
        })?;
    let assignment_id = AssignmentId::new(
        unique_request_header(headers, "x-erpx-context-assignment")?.ok_or_else(missing)?,
    )?;
    Ok(ExpectedWorkSelection {
        revision,
        assignment_id,
        assignment_version,
    })
}

async fn read<C: Clock + Send + Sync + 'static>(
    State(state): State<Arc<RootState<C>>>,
    Path(slug): Path<String>,
    RawQuery(raw): RawQuery,
    headers: HeaderMap,
) -> Response {
    let result = async move {
        let host = unique_request_header(&headers, "host")?
            .ok_or_else(missing)?
            .to_owned();
        let (target, target_selection) =
            crate::http_scope::deferred_company_target(&state.targets, &host, &slug, &headers)?;
        let inbound = parse_inbound_account_request(&state.policy, &headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing().into());
        }
        if unique_request_header(&headers, "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(origin_forbidden().into());
        }
        let scope_result = state.scopes.slugs(&headers);
        let (branch, department) = scope_result.as_ref().cloned().unwrap_or_default();
        let company = target.service.company_id().clone();
        let chart_id = chart_id(raw.as_deref());
        let input = move || {
            scope_result?;
            target_selection?;
            if let Some(selected) = unique_request_header(&headers, "x-erpx-context-company")?
                && selected != company.as_str()
            {
                return Err(scope());
            }
            let expected = expected(&headers)?;
            Ok(HoldingWorkspaceRequest {
                company_id: company,
                branch_slug: branch,
                department_slug: department,
                expected: Some(expected),
                mutation: false,
            })
        };
        target
            .service
            .read(&host, inbound.into_proof(), input, chart_id)
            .await
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_internal_error_is_http_500() {
        assert_eq!(
            error_response(BusinessError::new(
                FailureKind::Unavailable,
                "INTERNAL_ERROR",
                "The request could not be completed.",
            ))
            .status(),
            StatusCode::INTERNAL_SERVER_ERROR
        );
        assert_eq!(
            error_response(BusinessError::new(
                FailureKind::InvalidInput,
                "CHART_REQUIRED",
                "Select a ledger explicitly when the Company has multiple ledgers.",
            ))
            .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            error_response(unavailable()).status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(
            error_response(invalid_request()).status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }

    #[test]
    fn chart_id_uses_first_occurrence_and_percent_decoding() {
        assert_eq!(
            chart_id(Some("chartId=first&chartId=second")).as_deref(),
            Some("first")
        );
        assert_eq!(
            chart_id(Some("chartId=first%20ledger")).as_deref(),
            Some("first ledger")
        );
        assert_eq!(chart_id(Some("chartId=")).as_deref(), Some(""));
        assert_eq!(chart_id(Some("other=1")), None);
        assert_eq!(chart_id(None), None);
    }

    #[test]
    fn disabled_and_shadow_modes_still_enforce_accounting_history() {
        for mode in [
            PackageEnforcementMode::Disabled,
            PackageEnforcementMode::Shadow,
            PackageEnforcementMode::Enforced,
        ] {
            let (accounting, banking) = purchase_requests(mode);
            assert_eq!(
                accounting.capabilities,
                vec!["finance.accounting".to_owned()]
            );
            assert_eq!(accounting.purpose, CapabilityPurpose::History);
            assert_eq!(accounting.mode, PackageEnforcementMode::Enforced);
            match mode {
                PackageEnforcementMode::Disabled => assert!(banking.is_none()),
                other => {
                    let banking = banking.expect("banking purchase is inspected");
                    assert_eq!(
                        banking.capabilities,
                        vec!["finance.banking".to_owned()]
                    );
                    assert_eq!(banking.purpose, CapabilityPurpose::History);
                    assert_eq!(banking.mode, other);
                }
            }
        }
    }

    #[test]
    fn accounting_masks_business_denial_but_preserves_persistence() {
        let denial = accounting::<()>(Err(PgTransactionError::Business(BusinessError::new(
            FailureKind::Forbidden,
            "PACKAGE_REQUIRED",
            "The Company purchase does not permit this capability purpose.",
        ))))
        .unwrap_err();
        match denial {
            PgTransactionError::Business(error) => {
                assert_eq!(error.kind, FailureKind::Unavailable);
                assert_eq!(error.code, "INTERNAL_ERROR");
            }
            PgTransactionError::Persistence(_) => panic!("business denial was not masked"),
        }

        let retry = accounting::<()>(Err(PgTransactionError::Persistence(
            erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                "SERIALIZATION_FAILURE",
            ),
        )))
        .unwrap_err();
        match retry {
            PgTransactionError::Persistence(error) => {
                assert_eq!(error.code, "SERIALIZATION_FAILURE");
            }
            PgTransactionError::Business(_) => panic!("persistence error was masked"),
        }
    }
}
