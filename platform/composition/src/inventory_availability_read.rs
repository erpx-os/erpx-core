//! Private, current-authority Inventory availability readback. The caller must
//! still hold the current Account session, rendered-context CAS and the
//! Inventory purchase; the projection itself only reads owner facts.
use crate::field_service_reservation_read::{FieldServiceRenderedContext, context};
use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityAccess, CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode,
    PgCompanyPurchaseReader, PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{CapturedHoldingMutation, parse_inbound_account_request},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest, WorkPermissionRequirement,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_inventory_server::public::availability_read::{
    AvailabilityRow, lock_availability_sources, read_availability,
};
use erpx_inventory_server::public::flow_purchase_guard::InventoryFlowActor;
use erpx_inventory_server::public::movement_read::{
    MovementRow, lock_movement_sources, read_movements,
};
use erpx_inventory_server::public::native_inventory_detail_reads::{
    AvailabilityDetailHttpFuture, AvailabilityDetailHttpRequest, InventoryDetailReadHttpBackend,
    MovementDetailHttpFuture, MovementDetailHttpRequest, read_availability_detail_pg,
    read_movement_detail_pg, unavailable as detail_unavailable,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind, HoldingId};
use serde::Serialize;
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

const MOVEMENT_HISTORY_CAPABILITIES: [&str; 2] = ["inventory.stock-core", "supply.stock"];

fn movement_history_request() -> PurchaseRequest {
    PurchaseRequest {
        capabilities: MOVEMENT_HISTORY_CAPABILITIES
            .iter()
            .map(|capability| (*capability).to_owned())
            .collect(),
        purpose: CapabilityPurpose::History,
        mode: PackageEnforcementMode::Enforced,
    }
}

fn movement_history_allowed(access: &[CapabilityAccess]) -> bool {
    access.iter().any(|entry| {
        entry.purpose == CapabilityPurpose::History
            && MOVEMENT_HISTORY_CAPABILITIES.contains(&entry.capability.as_str())
            && entry.allowed_by_mode
    })
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryAvailabilityResponse {
    pub data: Vec<AvailabilityRow>,
    pub context: FieldServiceRenderedContext,
    pub currency: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryMovementResponse {
    pub data: Vec<MovementRow>,
    pub context: FieldServiceRenderedContext,
    pub next_cursor: Option<String>,
}

#[derive(Clone)]
pub struct InventoryAvailabilityReadService<C> {
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub company: CompanyId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> InventoryAvailabilityReadService<C> {
    pub fn company_id(&self) -> &CompanyId {
        &self.company
    }

    pub async fn read<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        workspace: Input,
    ) -> Result<InventoryAvailabilityResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let expected_company = self.company.clone();
        let holding = self.holding.clone();
        let company = self.company.clone();
        let catalogue = self.catalogue.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let mut selected = workspace()?;
                    selected.mutation = false;
                    if selected.company_id != expected_company {
                        return Err(BusinessError::new(
                            FailureKind::Forbidden,
                            "INVENTORY_AVAILABILITY_SCOPE_REQUIRED",
                            "Use the current Company.",
                        ));
                    }
                    Ok(selected)
                },
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::Exact("inventory.read".into()),
                    module: Some("inventory".into()),
                    destination: "inventory.availability.read".into(),
                    api: true,
                },
                InventoryAvailabilitySources,
                move |c, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "INVENTORY_AVAILABILITY_SCOPE_REQUIRED",
                                "Use the current Company.",
                            )
                            .into());
                        }
                        let now = clock.now();
                        let mut reader = PgCompanyPurchaseReader::new(
                            current.holding_id().clone(),
                            company.clone(),
                            c,
                            &catalogue,
                        );
                        reader
                            .inspect(
                                &PurchaseRequest {
                                    capabilities: vec!["inventory.stock-core".into()],
                                    purpose: CapabilityPurpose::History,
                                    mode: PackageEnforcementMode::Enforced,
                                },
                                now,
                            )
                            .await?
                            .require_allowed()?;
                        lock_availability_sources(c).await?;
                        let branch = current
                            .selection()
                            .workspace()
                            .branch_id
                            .as_ref()
                            .map(|value| value.as_str());
                        let data = read_availability(c, company.as_str(), branch).await?;
                        let chart: Option<String> = sqlx::query_scalar(
                            "SELECT base_currency FROM finance_charts WHERE company_id=$1 AND status='active' ORDER BY id LIMIT 1",
                        )
                        .bind(company.as_str())
                        .fetch_optional(&mut *c)
                        .await?;
                        let currency = match chart {
                            Some(value) => value,
                            None => sqlx::query_scalar(
                                "SELECT default_currency FROM company_money_settings WHERE company_id=$1",
                            )
                            .bind(company.as_str())
                            .fetch_optional(&mut *c)
                            .await?
                            .ok_or_else(|| BusinessError::new(
                                FailureKind::Unavailable,
                                "INVENTORY_AVAILABILITY_CURRENCY_REQUIRED",
                                "The Inventory valuation currency is unavailable.",
                            ))?,
                        };
                        Ok(InventoryAvailabilityResponse {
                            data,
                            context: context(current)?,
                            currency,
                        })
                    })
                },
            )
            .await
    }

    pub async fn read_movements<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        workspace: Input,
        cursor: Option<String>,
    ) -> Result<InventoryMovementResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let expected_company = self.company.clone();
        let holding = self.holding.clone();
        let company = self.company.clone();
        let catalogue = self.catalogue.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let mut selected = workspace()?;
                    selected.mutation = false;
                    if selected.company_id != expected_company {
                        return Err(BusinessError::new(
                            FailureKind::Forbidden,
                            "INVENTORY_MOVEMENT_SCOPE_REQUIRED",
                            "Use the current Company.",
                        ));
                    }
                    Ok(selected)
                },
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::Exact("inventory.read".into()),
                    module: Some("inventory".into()),
                    destination: "inventory.movements.read".into(),
                    api: true,
                },
                InventoryMovementSources,
                move |c, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    let cursor = cursor.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "INVENTORY_MOVEMENT_SCOPE_REQUIRED",
                                "Use the current Company.",
                            )
                            .into());
                        }
                        let now = clock.now();
                        let mut reader = PgCompanyPurchaseReader::new(
                            current.holding_id().clone(),
                            company.clone(),
                            c,
                            &catalogue,
                        );
                        let inspection = reader.inspect(&movement_history_request(), now).await?;
                        if !movement_history_allowed(&inspection.access) {
                            inspection.require_allowed()?;
                        }
                        lock_movement_sources(c).await?;
                        let branch = current
                            .selection()
                            .workspace()
                            .branch_id
                            .as_ref()
                            .map(|value| value.as_str());
                        let (data, next_cursor) =
                            read_movements(c, company.as_str(), branch, cursor.as_deref()).await?;
                        Ok(InventoryMovementResponse {
                            data,
                            context: context(current)?,
                            next_cursor,
                        })
                    })
                },
            )
            .await
    }
}

#[derive(Clone)]
struct InventoryMovementSources;
impl HoldingWorkSourcePreparation for InventoryMovementSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_commercial_authority_sources(c).await?;
            lock_movement_sources(c).await?;
            Ok(())
        })
    }
}

#[derive(Clone)]
struct InventoryAvailabilitySources;
impl HoldingWorkSourcePreparation for InventoryAvailabilitySources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_commercial_authority_sources(c).await?;
            lock_availability_sources(c).await?;
            Ok(())
        })
    }
}

fn detail_not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn detail_business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => detail_unavailable(),
    }
}

fn detail_actor(current: &AuthorizedWorkContext) -> InventoryFlowActor {
    let workspace = current.selection().workspace();
    let assignment = current.selection().assignment();
    InventoryFlowActor {
        user_id: current.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        has_inventory_read: current.has_permission("inventory.read"),
    }
}

pub struct InventoryDetailReadBackend<C> {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub company: CompanyId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> InventoryDetailReadHttpBackend
    for InventoryDetailReadBackend<C>
{
    fn availability<'a>(
        &'a self,
        request: &'a AvailabilityDetailHttpRequest<'a>,
    ) -> AvailabilityDetailHttpFuture<'a> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(detail_not_found());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let captured =
                CapturedHoldingMutation::capture(request.headers, branch, department);
            let expected_company = self.company.clone();
            let proof = inbound.into_proof();
            let holding = self.holding.clone();
            let company = self.company.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let warehouse_id = request.warehouse_id.to_owned();
            let product_id = request.product_id.to_owned();
            self.authorizer
                .execute_with_sources_deferred(
                    request.host,
                    proof,
                    move || {
                        let mut selected = captured.resolve_read(expected_company)?;
                        selected.mutation = false;
                        Ok(selected)
                    },
                    WorkAuthorizationRequest {
                        permission: "inventory.read".into(),
                        module: Some("inventory".into()),
                        destination: "inventory.availability.detail".into(),
                        api: true,
                    },
                    InventoryAvailabilitySources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let warehouse_id = warehouse_id.clone();
                        let product_id = product_id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(BusinessError::new(
                                    FailureKind::Forbidden,
                                    "INVENTORY_AVAILABILITY_SCOPE_REQUIRED",
                                    "Use the current Company.",
                                )
                                .into());
                            }
                            let now = clock.now();
                            let mut reader = PgCompanyPurchaseReader::new(
                                current.holding_id().clone(),
                                company.clone(),
                                c,
                                &catalogue,
                            );
                            reader
                                .inspect(
                                    &PurchaseRequest {
                                        capabilities: vec!["inventory.stock-core".into()],
                                        purpose: CapabilityPurpose::History,
                                        mode: PackageEnforcementMode::Enforced,
                                    },
                                    now,
                                )
                                .await?
                                .require_allowed()?;
                            let actor = detail_actor(current);
                            read_availability_detail_pg(c, &actor, &warehouse_id, &product_id)
                                .await
                        })
                    },
                )
                .await
                .map_err(detail_business)
        })
    }

    fn movement<'a>(
        &'a self,
        request: &'a MovementDetailHttpRequest<'a>,
    ) -> MovementDetailHttpFuture<'a> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(detail_not_found());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let captured =
                CapturedHoldingMutation::capture(request.headers, branch, department);
            let expected_company = self.company.clone();
            let proof = inbound.into_proof();
            let holding = self.holding.clone();
            let company = self.company.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let id = request.id.to_owned();
            self.authorizer
                .execute_with_sources_deferred(
                    request.host,
                    proof,
                    move || {
                        let mut selected = captured.resolve_read(expected_company)?;
                        selected.mutation = false;
                        Ok(selected)
                    },
                    WorkAuthorizationRequest {
                        permission: "inventory.read".into(),
                        module: Some("inventory".into()),
                        destination: "inventory.movements.detail".into(),
                        api: true,
                    },
                    InventoryMovementSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let id = id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(BusinessError::new(
                                    FailureKind::Forbidden,
                                    "INVENTORY_MOVEMENT_SCOPE_REQUIRED",
                                    "Use the current Company.",
                                )
                                .into());
                            }
                            let now = clock.now();
                            let mut reader = PgCompanyPurchaseReader::new(
                                current.holding_id().clone(),
                                company.clone(),
                                c,
                                &catalogue,
                            );
                            let inspection =
                                reader.inspect(&movement_history_request(), now).await?;
                            if !movement_history_allowed(&inspection.access) {
                                inspection.require_allowed()?;
                            }
                            let actor = detail_actor(current);
                            read_movement_detail_pg(c, &actor, &id).await
                        })
                    },
                )
                .await
                .map_err(detail_business)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderMap, HeaderValue};

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(
                axum::http::HeaderName::from_static(name),
                HeaderValue::from_static(value),
            );
        }
        map
    }

    fn resolve(
        map: &HeaderMap,
        branch: Option<&str>,
        department: Option<&str>,
    ) -> Result<HoldingWorkspaceRequest, BusinessError> {
        CapturedHoldingMutation::capture(
            map,
            branch.map(str::to_owned),
            department.map(str::to_owned),
        )
        .resolve_read(CompanyId::new("company-1").unwrap())
    }

    #[test]
    fn deep_link_without_cas_keeps_slugs_and_no_expected_selection() {
        let selected = resolve(&HeaderMap::new(), Some("main"), None).unwrap();
        assert_eq!(selected.company_id.as_str(), "company-1");
        assert_eq!(selected.branch_slug.as_deref(), Some("main"));
        assert_eq!(selected.department_slug, None);
        assert!(selected.expected.is_none());
        assert!(!selected.mutation);
    }

    #[test]
    fn fresh_cas_after_mutation_is_honored() {
        let map = headers(&[
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-revision", "2"),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-assignment-version", "3"),
        ]);
        let selected = resolve(&map, Some("main"), None).unwrap();
        let expected = selected.expected.expect("complete CAS");
        assert_eq!(expected.revision, 2);
        assert_eq!(expected.assignment_id.as_str(), "assignment-1");
        assert_eq!(expected.assignment_version, 3);
        assert!(!selected.mutation);
    }

    #[test]
    fn partial_or_foreign_cas_fails_closed_without_a_selection() {
        let partial = headers(&[("x-erpx-context-company", "company-1")]);
        assert_eq!(
            resolve(&partial, None, None).unwrap_err().code,
            "WORK_CONTEXT_CHANGED"
        );
        let foreign = headers(&[
            ("x-erpx-context-company", "company-2"),
            ("x-erpx-context-revision", "2"),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-assignment-version", "3"),
        ]);
        assert_eq!(
            resolve(&foreign, None, None).unwrap_err().code,
            "WORK_CONTEXT_CHANGED"
        );
    }

    use erpx_commercial_server::public::purchases::{PackageDecision, PackageDecisionCode};

    fn movement_access(
        capability: &str,
        purpose: CapabilityPurpose,
        allowed: bool,
    ) -> CapabilityAccess {
        CapabilityAccess {
            capability: capability.to_owned(),
            purpose,
            decision: PackageDecision {
                allowed,
                code: if allowed {
                    PackageDecisionCode::Granted
                } else {
                    PackageDecisionCode::PackageRequired
                },
            },
            allowed_by_mode: allowed,
        }
    }

    #[test]
    fn movement_history_request_pins_exact_history_capabilities() {
        let request = movement_history_request();
        assert_eq!(
            request
                .capabilities
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["inventory.stock-core", "supply.stock"]
        );
        assert_eq!(request.purpose, CapabilityPurpose::History);
        assert_eq!(request.mode, PackageEnforcementMode::Enforced);
    }

    #[test]
    fn movement_history_allows_supply_stock_only() {
        let access = [
            movement_access("inventory.stock-core", CapabilityPurpose::History, false),
            movement_access("supply.stock", CapabilityPurpose::History, true),
        ];
        assert!(movement_history_allowed(&access));
    }

    #[test]
    fn movement_history_allows_stock_core_only() {
        let access = [
            movement_access("inventory.stock-core", CapabilityPurpose::History, true),
            movement_access("supply.stock", CapabilityPurpose::History, false),
        ];
        assert!(movement_history_allowed(&access));
    }

    #[test]
    fn movement_history_allows_both_granted() {
        let access = [
            movement_access("inventory.stock-core", CapabilityPurpose::History, true),
            movement_access("supply.stock", CapabilityPurpose::History, true),
        ];
        assert!(movement_history_allowed(&access));
    }

    #[test]
    fn movement_history_denies_neither_granted() {
        let access = [
            movement_access("inventory.stock-core", CapabilityPurpose::History, false),
            movement_access("supply.stock", CapabilityPurpose::History, false),
        ];
        assert!(!movement_history_allowed(&access));
        assert!(!movement_history_allowed(&[]));
    }

    #[test]
    fn movement_history_denies_other_capability_or_purpose() {
        let other = [movement_access(
            "supply.purchasing",
            CapabilityPurpose::History,
            true,
        )];
        assert!(!movement_history_allowed(&other));
        let new_work = [movement_access(
            "supply.stock",
            CapabilityPurpose::NewWork,
            true,
        )];
        assert!(!movement_history_allowed(&new_work));
        let settle = [movement_access(
            "inventory.stock-core",
            CapabilityPurpose::SettleExisting,
            true,
        )];
        assert!(!movement_history_allowed(&settle));
    }
}
