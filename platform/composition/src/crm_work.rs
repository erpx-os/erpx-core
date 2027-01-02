//! Native CRM work-queue read assembly.
//!
//! Current Account/Holding authority stays with the selected coordinator; the
//! owner ports supply the lead/activity rows, the purchase gates and the
//! per-record visibility filter. This module owns the one serializable Holding
//! unit, the current IAM scope, the `sales.crm` purchase inspection and the
//! source locks. `crm_work_purchased` takes three `&mut` ports at once, but
//! `PgCrmWork`, `PgCrmWorkFilter` and the purchase port each borrow the same
//! connection, so the owner stages run sequentially with one port live at a
//! time, in the retained order. No TypeScript fallback or business rule lives
//! here. The owner GET router is mounted by the lead on the private gateway
//! with the exact registered Holding targets.
use crate::business_http::BusinessScopeSlugs;
use crate::crm::CrmConfiguration;
use erpx_commercial_server::public::purchases::{
    CapabilityAccess, CapabilityPurpose, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, current_package_catalogue, lock_commercial_authority_sources,
};
use erpx_crm_server::public::activity_workspace::ActivityActor;
use erpx_crm_server::public::crm_work::{
    CrmSalesPurchase, CrmWorkEntry, CrmWorkFilterContext, CrmWorkFilterPort, CrmWorkFuture,
    CrmWorkPurchasePort, PgCrmWork, PgCrmWorkFilter, crm_work, filter_crm_work_entries,
};
use erpx_crm_server::public::crm_work_http::{
    CrmWorkHttpBackend, CrmWorkHttpFuture, CrmWorkHttpRequest, CrmWorkHttpTarget,
};
use erpx_identity_access_server::public::account_inbound_http::parse_inbound_account_request;
use erpx_identity_access_server::public::effective_authority::{
    AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
    WorkAuthorizationRequest,
};
use erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest;
use erpx_platform_runtime_server::public::http_support::{HeaderMap, Router};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use sqlx::PgConnection;
use std::collections::BTreeSet;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "CRM_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CRM_WORK_UNAVAILABLE",
        "The CRM work queue is unavailable.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct CrmWorkSources;

/// Source fence for the work read: the activity-workspace tables plus every
/// table the registered lead-records (filtered) and work-filter plans touch
/// (`crm_accounts`, `crm_contacts`, `crm_guest_links`, `finance_parties`,
/// `commerce_orders`, `pms_records`, `pms_properties`), verified against all
/// eight `crm_rd_analytics_work_filter*` variants. The package grant tables
/// are already held by `lock_commercial_authority_sources`.
impl HoldingWorkSourcePreparation for CrmWorkSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_commercial_authority_sources(c)
                .await
                .map_err(business)?;
            sqlx::query(
                "LOCK TABLE public.hr_people,public.hr_engagements,public.assignments, \
                 public.crm_leads,public.crm_opportunities,public.crm_lead_activities, \
                 public.crm_lead_activity_events,public.crm_accounts,public.crm_contacts, \
                 public.crm_guest_links,public.finance_parties,public.commerce_orders, \
                 public.pms_records,public.pms_properties IN SHARE MODE",
            )
            .execute(&mut *c)
            .await?;
            Ok(())
        })
    }
}

/// Development package switch, identical to the activity workspace read.
/// Invalid values and non-local enforcement fail closed; disabled keeps the
/// read unguarded exactly as the retained TypeScript wrapper did.
fn purchase_mode() -> Result<PackageEnforcementMode, BusinessError> {
    let raw = std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")
        .unwrap_or_else(|_| "disabled".to_owned());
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

fn allowed(access: &[CapabilityAccess]) -> bool {
    access
        .iter()
        .find(|row| row.capability == "sales.crm")
        .is_some_and(|row| row.allowed_by_mode)
}

/// Composition `sales.crm` purchase port over the caller's unit: `None` when
/// enforcement is disabled, otherwise the three purpose facts from a real
/// purchase inspection, mirroring the activity workspace read.
pub(crate) struct CrmWorkPurchase<'c> {
    connection: &'c mut PgConnection,
    holding: HoldingId,
    company: CompanyId,
    now: TimestampMillis,
}

impl<'c> CrmWorkPurchase<'c> {
    pub(crate) fn new(
        connection: &'c mut PgConnection,
        holding: HoldingId,
        company: CompanyId,
        now: TimestampMillis,
    ) -> Self {
        Self {
            connection,
            holding,
            company,
            now,
        }
    }
}

impl CrmWorkPurchasePort for CrmWorkPurchase<'_> {
    fn purchase<'a>(
        &'a mut self,
        _actor: &'a ActivityActor,
    ) -> CrmWorkFuture<'a, Option<CrmSalesPurchase>> {
        Box::pin(async move {
            if purchase_mode()? == PackageEnforcementMode::Disabled {
                return Ok(None);
            }
            let catalogue = current_package_catalogue()?;
            let mut reader = PgCompanyPurchaseReader::new(
                self.holding.clone(),
                self.company.clone(),
                &mut *self.connection,
                &catalogue,
            );
            let request = |purpose| PurchaseRequest {
                capabilities: vec!["sales.crm".into()],
                purpose,
                mode: PackageEnforcementMode::Enforced,
            };
            let history = reader
                .inspect(&request(CapabilityPurpose::History), self.now)
                .await
                .map_err(business)?;
            let new_work = reader
                .inspect(&request(CapabilityPurpose::NewWork), self.now)
                .await
                .map_err(business)?;
            let settle = reader
                .inspect(&request(CapabilityPurpose::SettleExisting), self.now)
                .await
                .map_err(business)?;
            Ok(Some(CrmSalesPurchase {
                new_work: allowed(&new_work.access),
                settle_existing: allowed(&settle.access),
                history: allowed(&history.access),
            }))
        })
    }
}

/// Distinct entry ids in first-seen order, as the retained
/// `[...new Set(ids)]` stage deduplicated them.
pub(crate) fn dedup_ids(entries: &[CrmWorkEntry]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for entry in entries {
        if !ids.contains(&entry.id) {
            ids.push(entry.id.clone());
        }
    }
    ids
}

pub(crate) fn scope_actor(current: &AuthorizedWorkContext) -> ActivityActor {
    let workspace = current.selection().workspace();
    ActivityActor {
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
        can_sales: current.has_permission("commerce.sales"),
        can_manage: current.has_permission("commerce.approve"),
        has_read: current.has_permission("commerce.read"),
        same_person_ids: current
            .command_iam_metadata()
            .person_user_ids
            .iter()
            .map(|value| value.as_str().to_owned())
            .collect(),
    }
}

#[derive(Clone)]
pub struct CrmWorkConfiguration {
    registration: CrmConfiguration,
}

impl CrmWorkConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self {
            registration: CrmConfiguration::new(holding, company),
        }
    }

    pub fn with_companies(holding: HoldingId, companies: BTreeSet<CompanyId>) -> Self {
        Self {
            registration: CrmConfiguration::with_companies(holding, companies),
        }
    }

    pub fn holding(&self) -> &HoldingId {
        self.registration.holding()
    }

    pub fn companies(&self) -> &BTreeSet<CompanyId> {
        self.registration.companies()
    }

    pub fn company(&self) -> Option<&CompanyId> {
        self.registration.company()
    }

    pub fn allows(&self, holding: &HoldingId, company: &CompanyId) -> bool {
        self.registration.allows(holding, company)
    }

    fn resolve_read(
        &self,
        headers: &HeaderMap,
        branch: Option<String>,
        department: Option<String>,
    ) -> Result<HoldingWorkspaceRequest, BusinessError> {
        self.registration.resolve_read(headers, branch, department)
    }
}

pub struct CrmWorkService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: CrmWorkConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> CrmWorkService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: CrmWorkConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "commerce.read".into(),
            module: Some("crm".into()),
            destination: "crm".into(),
            api: true,
        }
    }

    fn input<Input>(
        &self,
        input: Input,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let registration = self.configuration.registration.clone();
        move || {
            let mut request = input()?;
            if !registration.companies().contains(&request.company_id) {
                return Err(scope());
            }
            request.mutation = false;
            Ok(request)
        }
    }

    pub async fn work<Input>(
        &self,
        host: &str,
        proof: erpx_identity_access_server::public::DeviceProof,
        input: Input,
    ) -> Result<Vec<CrmWorkEntry>, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding().clone();
        let registration = self.configuration.registration.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                CrmWorkSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let registration = registration.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if registration.resolve(current).is_err() {
                            return Err(scope().into());
                        }
                        let company = current.selection().workspace().company_id.clone();
                        current.require_permission("commerce.read")?;
                        let now = clock.now();
                        let actor = scope_actor(current);
                        if !actor.has_read {
                            return Ok(Vec::new());
                        }
                        // Sequential ports: each phase creates and drops its
                        // port before the next borrows the same connection.
                        let purchase = {
                            let mut port = CrmWorkPurchase::new(
                                &mut *connection,
                                holding.clone(),
                                company.clone(),
                                now,
                            );
                            port.purchase(&actor).await?
                        };
                        let entries = {
                            let mut read = PgCrmWork::new(&mut *connection);
                            crm_work(&mut read, &actor, purchase.as_ref()).await?
                        };
                        let Some(purchase) = &purchase else {
                            return Ok(entries);
                        };
                        if entries.is_empty() {
                            return Ok(entries);
                        }
                        let ids = dedup_ids(&entries);
                        let filter = CrmWorkFilterContext {
                            assignment_id: current.selection().assignment().id.as_str().to_owned(),
                            role: current.selection().assignment().role.clone(),
                            can_pms_read: current.has_permission("pms.read"),
                        };
                        let visible = {
                            let mut filter_port = PgCrmWorkFilter::new(&mut *connection);
                            filter_port.visible(&actor, &filter, &ids).await?
                        };
                        Ok(filter_crm_work_entries(
                            entries,
                            &visible,
                            purchase.settle_existing,
                        ))
                    })
                },
            )
            .await
    }
}

pub struct CrmWorkBackend<C> {
    policy: Arc<erpx_identity_access_server::public::AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<CrmWorkService<C>>,
}

impl<C: Clock + Send + Sync + 'static> CrmWorkBackend<C> {
    pub fn new(
        policy: Arc<erpx_identity_access_server::public::AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<CrmWorkService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<
        (
            erpx_identity_access_server::public::DeviceProof,
            HoldingWorkspaceRequest,
        ),
        BusinessError,
    > {
        use erpx_identity_access_server::public::RequestAudience;
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            self.service
                .configuration
                .resolve_read(headers, branch, department)?,
        ))
    }
}

impl<C: Clock + Send + Sync + 'static> CrmWorkHttpBackend for CrmWorkBackend<C> {
    fn work<'a>(
        &'a self,
        request: CrmWorkHttpRequest<'a>,
    ) -> CrmWorkHttpFuture<'a, Vec<CrmWorkEntry>> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .work(request.host, proof, move || Ok(selection))
                .await
                .map_err(business)
        })
    }
}

/// Build the owner GET router for the registered Holding targets.
#[allow(dead_code)]
pub fn crm_work_router(targets: Vec<CrmWorkHttpTarget>) -> Result<Router, BusinessError> {
    erpx_crm_server::public::crm_work_http::crm_work_http_router(targets)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_commercial_server::public::purchases::{PackageDecision, PackageDecisionCode};

    fn entry(id: &str) -> CrmWorkEntry {
        CrmWorkEntry {
            id: id.to_owned(),
            kind: "crm_lead",
            title: "Lead · Deal".to_owned(),
            detail: "Brief".to_owned(),
            href: "/crm/lead-1".to_owned(),
            status: "open".to_owned(),
            updated_at: 100,
            queue: "todo",
            can_act: Some(true),
            action_kind: None,
            responsible_queue: "Owner Name".to_owned(),
            next_action: "Qualify".to_owned(),
            due_at: 42,
            blocker: None,
            relationships: vec!["assigned"],
        }
    }

    fn access(capability: &str, allowed_by_mode: bool) -> CapabilityAccess {
        CapabilityAccess {
            capability: capability.to_owned(),
            purpose: CapabilityPurpose::History,
            decision: PackageDecision {
                allowed: allowed_by_mode,
                code: if allowed_by_mode {
                    PackageDecisionCode::Granted
                } else {
                    PackageDecisionCode::PackageRequired
                },
            },
            allowed_by_mode,
        }
    }

    #[test]
    fn dedup_ids_keep_first_seen_order() {
        let entries = vec![
            entry("lead-1"),
            entry("act-1"),
            entry("lead-1"),
            entry("act-2"),
            entry("act-1"),
        ];
        assert_eq!(
            dedup_ids(&entries),
            vec!["lead-1".to_owned(), "act-1".to_owned(), "act-2".to_owned()]
        );
        assert!(dedup_ids(&[]).is_empty());
    }

    #[test]
    fn allowed_reads_only_the_sales_crm_row() {
        assert!(allowed(&[access("sales.crm", true)]));
        assert!(!allowed(&[access("sales.crm", false)]));
        assert!(!allowed(&[access("sales.marketing", true)]));
        assert!(allowed(&[
            access("sales.marketing", true),
            access("sales.crm", true)
        ]));
        assert!(!allowed(&[]));
    }

    fn company(value: &str) -> CompanyId {
        CompanyId::new(value).unwrap()
    }

    #[test]
    fn configuration_delegates_registration() {
        let holding = HoldingId::new("h001").unwrap();
        let sole = CrmWorkConfiguration::new(holding.clone(), company("company-1"));
        assert_eq!(sole.holding(), &holding);
        assert_eq!(sole.company().map(CompanyId::as_str), Some("company-1"));
        assert_eq!(sole.companies().len(), 1);
        assert!(sole.allows(&holding, &company("company-1")));
        assert!(!sole.allows(&holding, &company("company-2")));
        assert!(!sole.allows(&HoldingId::new("h002").unwrap(), &company("company-1")));
        let multi = CrmWorkConfiguration::with_companies(
            holding.clone(),
            BTreeSet::from([company("company-1"), company("company-2")]),
        );
        assert_eq!(multi.company(), None);
        assert_eq!(multi.companies().len(), 2);
        assert!(multi.allows(&holding, &company("company-2")));
        assert!(!multi.allows(&holding, &company("company-3")));
        let empty = CrmWorkConfiguration::with_companies(holding.clone(), BTreeSet::new());
        assert_eq!(empty.company(), None);
        assert!(!empty.allows(&holding, &company("company-1")));
    }
}
