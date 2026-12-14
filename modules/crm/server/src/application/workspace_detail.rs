//! Native CRM workspace/detail read use cases: exact successors of the
//! retained TypeScript `crmWorkspace` / `crmDetail`
//! (`adapters/leads.ts:81-82` over `application/leads.ts:20-25`).
//!
//! Repository SQL stays in the owner PostgreSQL adapter, which executes the
//! existing allow-listed read plans (`crm_rd_lead_records[_filtered]`,
//! branches, campaigns, currency, recipients, customers, quotes, sales,
//! guest candidates/reservations, source orders/followups, the purchase
//! source and current-assignment guards, and the case-event history) on the
//! caller's unit. This application owns only the retained order of guards
//! and conditional reads: purchase/current-authority gate first, then the
//! scoped record reads, then the conditional option/source lists. Cross-owner
//! facts arrive through ports: purchase accesses through
//! [`CrmWorkspacePurchasePort`] and Support source cases through
//! [`CrmSupportSourcePort`], both supplied by composition exactly like the
//! pipeline entitlement/directory ports. No SQL is duplicated here.
use crate::domain::pipeline::CrmPurchaseControls;
use crate::domain::workspace_detail::{
    CrmReferenceCapability, CrmWorkspaceDetailActor, CrmWorkspacePurchases, CrmWorkspaceScope,
    access_changed, crm_forecast, entitlement_unproven, integer_field, lead_not_found,
    package_required, source_not_found, text_field,
};
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use serde_json::{Value, json};
use std::future::Future;
use std::pin::Pin;

pub type CrmWorkspaceDetailFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

/// Owner read port. Every method is one retained read-plan execution on the
/// caller's unit with the exact retained binds; rows stay JSON values so the
/// `l.*` record projection keeps its TypeScript shape field-for-field.
#[allow(clippy::too_many_arguments)]
pub trait CrmWorkspaceDetailRepository: Send {
    type Error: From<BusinessError> + Send;

    fn records<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        lead_id: Option<&'a str>,
        filtered: bool,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error>;

    fn branches<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error>;

    fn campaigns<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error>;

    fn currency<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Option<Value>, Self::Error>;

    fn recipients<'a>(
        &'a mut self,
        company_id: &'a str,
        lead_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error>;

    fn customers<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error>;

    fn quotes<'a>(
        &'a mut self,
        company_id: &'a str,
        customer_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error>;

    fn sales<'a>(
        &'a mut self,
        company_id: &'a str,
        quote_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error>;

    fn guest_candidates<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error>;

    fn reservations<'a>(
        &'a mut self,
        contact_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error>;

    fn source_orders<'a>(
        &'a mut self,
        company_id: &'a str,
        account_customer_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error>;

    fn source_followups<'a>(
        &'a mut self,
        company_id: &'a str,
        account_customer_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error>;

    fn purchase_source_lead<'a>(
        &'a mut self,
        lead_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Option<Value>, Self::Error>;

    fn opportunity_lead_exists<'a>(
        &'a mut self,
        lead_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, bool, Self::Error>;

    fn purchase_opportunity_exists<'a>(
        &'a mut self,
        lead_id: &'a str,
        company_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, bool, Self::Error>;

    fn assignment_allowed_commerce_read<'a>(
        &'a mut self,
        actor: &'a CrmWorkspaceDetailActor,
        scope: &'a CrmWorkspaceScope,
    ) -> CrmWorkspaceDetailFuture<'a, bool, Self::Error>;

    fn reference_allowed<'a>(
        &'a mut self,
        actor: &'a CrmWorkspaceDetailActor,
        capability: CrmReferenceCapability,
    ) -> CrmWorkspaceDetailFuture<'a, bool, Self::Error>;

    fn history<'a>(
        &'a mut self,
        lead_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error>;
}

/// Current Commercial purchase accesses through the composition port. The
/// port preloads the facts (as the pipeline entitlement port does); this
/// owner never reads Commercial grant tables.
pub trait CrmWorkspacePurchasePort: Send {
    type Error: Send;

    fn purchases<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, CrmWorkspacePurchases, Self::Error>;
}

/// Support-owned source cases for one reviewed customer: the successor of
/// the retained `supportCustomerSourceCases` call in the detail read.
/// Composition supplies the implementation on the same caller unit (a
/// composite ports struct owning the connection, following the pipeline
/// directory-port shape); CRM never reads Support tables.
pub trait CrmSupportSourcePort: Send {
    type Error: From<BusinessError> + Send;

    fn customer_source_cases<'a>(
        &'a mut self,
        customer_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error>;
}

/// One ports object for composition: a single owner of the caller unit
/// implementing both the CRM repository reads and the Support source port,
/// so the detail read never needs two simultaneous connection borrows.
pub trait CrmWorkspaceDetailPorts: CrmWorkspaceDetailRepository + CrmSupportSourcePort {}

impl<T> CrmWorkspaceDetailPorts for T where T: CrmWorkspaceDetailRepository + CrmSupportSourcePort {}

type DomainResult<T, E> = Result<T, E>;

async fn current_authority<R>(
    repository: &mut R,
    actor: &CrmWorkspaceDetailActor,
    scope: &CrmWorkspaceScope,
) -> Result<(), R::Error>
where
    R: CrmWorkspaceDetailRepository,
{
    if !actor.has("commerce.read")
        || !repository
            .assignment_allowed_commerce_read(actor, scope)
            .await?
    {
        return Err(access_changed().into());
    }
    Ok(())
}

/// The retained `crmReferenceHistory` decision, in its exact order:
/// disabled enforcement admits every reference; otherwise the mapped
/// permission, the Marketing module, the current assignment and the
/// capability's history access must all hold.
async fn reference_history<R>(
    repository: &mut R,
    purchases: &CrmWorkspacePurchases,
    actor: &CrmWorkspaceDetailActor,
    capability: CrmReferenceCapability,
) -> Result<bool, R::Error>
where
    R: CrmWorkspaceDetailRepository,
{
    if !purchases.enforced {
        return Ok(true);
    }
    let access = purchases.reference(capability)?;
    if !actor.has(capability.permission()) {
        return Ok(false);
    }
    if capability == CrmReferenceCapability::Marketing
        && !actor.modules.iter().any(|value| value == "marketing")
    {
        return Ok(false);
    }
    if !repository.reference_allowed(actor, capability).await? {
        return Ok(false);
    }
    Ok(access.history)
}

fn reference_controls(
    purchases: &CrmWorkspacePurchases,
    marketing: bool,
    hotel: bool,
) -> Result<Value, BusinessError> {
    let gated =
        |allowed: bool, access: Option<&CrmPurchaseControls>| -> Result<Value, BusinessError> {
            let access = access.ok_or_else(entitlement_unproven)?;
            Ok(json!({
                "newWork": allowed && access.new_work,
                "settleExisting": allowed && access.settle_existing,
                "history": allowed && access.history,
                "revision": access.revision,
            }))
        };
    Ok(json!({
        "marketing": gated(marketing, purchases.marketing.as_ref())?,
        "hotel": gated(hotel, purchases.hotel.as_ref())?,
    }))
}

async fn purchase_gate<R>(
    repository: &mut R,
    purchases: &CrmWorkspacePurchases,
    actor: &CrmWorkspaceDetailActor,
    scope: &CrmWorkspaceScope,
) -> Result<(), R::Error>
where
    R: CrmWorkspaceDetailRepository,
{
    current_authority(repository, actor, scope).await?;
    if !purchases.crm()?.history {
        return Err(package_required().into());
    }
    Ok(())
}

fn purchase_fields(
    purchases: &CrmWorkspacePurchases,
    marketing: bool,
    hotel: bool,
) -> DomainResult<Value, BusinessError> {
    Ok(json!({
        "purchase": purchases.crm()?,
        "referencePurchases": reference_controls(purchases, marketing, hotel)?,
    }))
}

/// Successor of `crmWorkspace`: scoped records (purchase-filtered exactly
/// when enforcement is not disabled), branch options, gated campaign
/// options and the exact TypeScript forecast, plus the purchase controls
/// when enforced.
pub async fn crm_workspace<R, P>(
    actor: &CrmWorkspaceDetailActor,
    repository: &mut R,
    purchase_port: &mut P,
    now: TimestampMillis,
) -> Result<Value, R::Error>
where
    R: CrmWorkspaceDetailRepository,
    P: CrmWorkspacePurchasePort,
    R::Error: From<P::Error>,
{
    actor.require_read(now)?;
    let purchases = purchase_port
        .purchases(actor.company_id.as_str())
        .await
        .map_err(R::Error::from)?;
    let company = actor.company_id.as_str();
    let branch = actor.branch_id.as_deref();
    let department = actor.department_id.as_deref();
    if purchases.enforced {
        let scope = actor.scope();
        purchase_gate(repository, &purchases, actor, &scope).await?;
    }
    let items = repository
        .records(company, branch, department, None, purchases.enforced)
        .await?;
    let branches = repository.branches(company, branch).await?;
    let marketing = reference_history(
        repository,
        &purchases,
        actor,
        CrmReferenceCapability::Marketing,
    )
    .await?;
    let campaigns = if marketing {
        repository.campaigns(company).await?
    } else {
        Vec::new()
    };
    let forecast = crm_forecast(&items)?;
    let mut view = json!({
        "items": items,
        "branches": branches,
        "campaigns": campaigns,
        "forecast": forecast,
        "canCreate": actor.can_sales(),
    });
    if purchases.enforced {
        let hotel =
            reference_history(repository, &purchases, actor, CrmReferenceCapability::Hotel).await?;
        let fields = purchase_fields(&purchases, marketing, hotel)?;
        view.as_object_mut()
            .expect("workspace view")
            .extend(fields.as_object().expect("purchase fields").clone());
    }
    Ok(view)
}

/// Successor of `crmDetail`: the scoped lead row, recipient/customer/quote/
/// sales option lists, company currency, gated guest/reservation candidates,
/// source orders/support/followups, case-event history and the exact
/// `canAct`/`canManage` flags, plus purchase controls when enforced.
pub async fn crm_detail<R, P>(
    actor: &CrmWorkspaceDetailActor,
    lead_id: &str,
    include_support: bool,
    ports: &mut R,
    purchase_port: &mut P,
    now: TimestampMillis,
) -> Result<Value, <R as CrmWorkspaceDetailRepository>::Error>
where
    R: CrmWorkspaceDetailPorts,
    P: CrmWorkspacePurchasePort,
    <R as CrmWorkspaceDetailRepository>::Error: From<P::Error>,
    <R as CrmWorkspaceDetailRepository>::Error: From<<R as CrmSupportSourcePort>::Error>,
{
    actor.require_read(now)?;
    let purchases = purchase_port
        .purchases(actor.company_id.as_str())
        .await
        .map_err(<R as CrmWorkspaceDetailRepository>::Error::from)?;
    let company = actor.company_id.as_str();
    let branch = actor.branch_id.as_deref();
    let department = actor.department_id.as_deref();
    if purchases.enforced {
        let source = ports
            .purchase_source_lead(lead_id, company, branch, department)
            .await?
            .ok_or_else(|| -> <R as CrmWorkspaceDetailRepository>::Error {
                source_not_found().into()
            })?;
        if ports.opportunity_lead_exists(lead_id).await?
            && !ports.purchase_opportunity_exists(lead_id, company).await?
        {
            return Err(source_not_found().into());
        }
        let scope = CrmWorkspaceScope::from_source(&source);
        purchase_gate(ports, &purchases, actor, &scope).await?;
    }
    let row = ports
        .records(
            company,
            branch,
            department,
            Some(lead_id),
            purchases.enforced,
        )
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| -> <R as CrmWorkspaceDetailRepository>::Error { lead_not_found().into() })?;
    let recipients = ports.recipients(company, lead_id).await?;
    let customers = ports.customers(company).await?;
    let quotes = match text_field(&row, "customer_id") {
        Some(customer_id) => {
            ports
                .quotes(
                    company,
                    &customer_id,
                    text_field(&row, "branch_id").as_deref(),
                    text_field(&row, "department_id").as_deref(),
                )
                .await?
        }
        None => Vec::new(),
    };
    let sales = match text_field(&row, "quote_id") {
        Some(quote_id) => ports.sales(company, &quote_id).await?,
        None => Vec::new(),
    };
    let company_currency = ports
        .currency(company)
        .await?
        .and_then(|row| text_field(&row, "currency"))
        .unwrap_or_else(|| "Company currency not configured".to_owned());
    let guest_candidates = if actor.can_pms()
        && reference_history(ports, &purchases, actor, CrmReferenceCapability::Hotel).await?
    {
        ports.guest_candidates(company, branch).await?
    } else {
        Vec::new()
    };
    let reservations = if actor.can_pms() {
        match text_field(&row, "contact_id") {
            Some(contact_id)
                if reference_history(ports, &purchases, actor, CrmReferenceCapability::Hotel)
                    .await? =>
            {
                ports.reservations(&contact_id, company, branch).await?
            }
            _ => Vec::new(),
        }
    } else {
        Vec::new()
    };
    let account_customer_id = text_field(&row, "account_customer_id");
    let source_orders = match account_customer_id.as_deref() {
        Some(customer_id) => {
            ports
                .source_orders(company, customer_id, branch, department)
                .await?
        }
        None => Vec::new(),
    };
    let source_support = match account_customer_id.as_deref() {
        Some(customer_id) if include_support && actor.has("support.read") => {
            ports.customer_source_cases(customer_id).await?
        }
        _ => Vec::new(),
    };
    let source_followups = match account_customer_id.as_deref() {
        Some(customer_id) => {
            ports
                .source_followups(company, customer_id, branch, department)
                .await?
        }
        None => Vec::new(),
    };
    let history = ports.history(lead_id).await?;
    let can_act = actor.can_sales()
        && text_field(&row, "owner_id").as_deref() == Some(actor.user_id.as_str())
        && integer_field(&row, "owner_eligible").is_some_and(|value| value > 0);
    let can_manage = actor.can_sales() && actor.can_approve();
    let mut view = json!({
        "row": row,
        "companyCurrency": company_currency,
        "recipients": recipients,
        "customers": customers,
        "quotes": quotes,
        "sales": sales,
        "reservations": reservations,
        "guestCandidates": guest_candidates,
        "sourceOrders": source_orders,
        "sourceSupport": source_support,
        "sourceFollowups": source_followups,
        "history": history,
        "canAct": can_act,
        "canManage": can_manage,
    });
    if purchases.enforced {
        let marketing =
            reference_history(ports, &purchases, actor, CrmReferenceCapability::Marketing).await?;
        let hotel =
            reference_history(ports, &purchases, actor, CrmReferenceCapability::Hotel).await?;
        let fields = purchase_fields(&purchases, marketing, hotel)?;
        view.as_object_mut()
            .expect("detail view")
            .extend(fields.as_object().expect("purchase fields").clone());
    }
    Ok(view)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::workspace_detail::CrmWorkspacePurchases;
    use erpx_platform_shared_server::public::CompanyId;

    #[derive(Default)]
    struct Fake {
        items: Vec<Value>,
        branches: Vec<Value>,
        campaigns: Vec<Value>,
        currency: Option<Value>,
        recipients: Vec<Value>,
        customers: Vec<Value>,
        quotes: Vec<Value>,
        sales: Vec<Value>,
        guest_candidates: Vec<Value>,
        reservations: Vec<Value>,
        source_orders: Vec<Value>,
        source_followups: Vec<Value>,
        support_cases: Vec<Value>,
        history: Vec<Value>,
        source: Option<Value>,
        opportunity_exists: bool,
        purchase_opportunity_exists: bool,
        assignment_allowed: bool,
        reference_allowed: bool,
        records_filtered: Option<bool>,
        records_lead: Option<Option<String>>,
        records_calls: usize,
        campaigns_calls: usize,
        quotes_calls: usize,
        sales_calls: usize,
        guest_calls: usize,
        reservations_calls: usize,
        support_calls: usize,
        history_calls: usize,
        reference_calls: usize,
    }

    impl CrmWorkspaceDetailRepository for Fake {
        type Error = BusinessError;

        fn records<'a>(
            &'a mut self,
            _company_id: &'a str,
            _branch_id: Option<&'a str>,
            _department_id: Option<&'a str>,
            lead_id: Option<&'a str>,
            filtered: bool,
        ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
            self.records_calls += 1;
            self.records_filtered = Some(filtered);
            self.records_lead = Some(lead_id.map(str::to_owned));
            let items = self.items.clone();
            Box::pin(async move { Ok(items) })
        }

        fn branches<'a>(
            &'a mut self,
            _company_id: &'a str,
            _branch_id: Option<&'a str>,
        ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
            let rows = self.branches.clone();
            Box::pin(async move { Ok(rows) })
        }

        fn campaigns<'a>(
            &'a mut self,
            _company_id: &'a str,
        ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
            self.campaigns_calls += 1;
            let rows = self.campaigns.clone();
            Box::pin(async move { Ok(rows) })
        }

        fn currency<'a>(
            &'a mut self,
            _company_id: &'a str,
        ) -> CrmWorkspaceDetailFuture<'a, Option<Value>, Self::Error> {
            let row = self.currency.clone();
            Box::pin(async move { Ok(row) })
        }

        fn recipients<'a>(
            &'a mut self,
            _company_id: &'a str,
            _lead_id: &'a str,
        ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
            let rows = self.recipients.clone();
            Box::pin(async move { Ok(rows) })
        }

        fn customers<'a>(
            &'a mut self,
            _company_id: &'a str,
        ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
            let rows = self.customers.clone();
            Box::pin(async move { Ok(rows) })
        }

        fn quotes<'a>(
            &'a mut self,
            _company_id: &'a str,
            _customer_id: &'a str,
            _branch_id: Option<&'a str>,
            _department_id: Option<&'a str>,
        ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
            self.quotes_calls += 1;
            let rows = self.quotes.clone();
            Box::pin(async move { Ok(rows) })
        }

        fn sales<'a>(
            &'a mut self,
            _company_id: &'a str,
            _quote_id: &'a str,
        ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
            self.sales_calls += 1;
            let rows = self.sales.clone();
            Box::pin(async move { Ok(rows) })
        }

        fn guest_candidates<'a>(
            &'a mut self,
            _company_id: &'a str,
            _branch_id: Option<&'a str>,
        ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
            self.guest_calls += 1;
            let rows = self.guest_candidates.clone();
            Box::pin(async move { Ok(rows) })
        }

        fn reservations<'a>(
            &'a mut self,
            _contact_id: &'a str,
            _company_id: &'a str,
            _branch_id: Option<&'a str>,
        ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
            self.reservations_calls += 1;
            let rows = self.reservations.clone();
            Box::pin(async move { Ok(rows) })
        }

        fn source_orders<'a>(
            &'a mut self,
            _company_id: &'a str,
            _account_customer_id: &'a str,
            _branch_id: Option<&'a str>,
            _department_id: Option<&'a str>,
        ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
            let rows = self.source_orders.clone();
            Box::pin(async move { Ok(rows) })
        }

        fn source_followups<'a>(
            &'a mut self,
            _company_id: &'a str,
            _account_customer_id: &'a str,
            _branch_id: Option<&'a str>,
            _department_id: Option<&'a str>,
        ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
            let rows = self.source_followups.clone();
            Box::pin(async move { Ok(rows) })
        }

        fn purchase_source_lead<'a>(
            &'a mut self,
            _lead_id: &'a str,
            _company_id: &'a str,
            _branch_id: Option<&'a str>,
            _department_id: Option<&'a str>,
        ) -> CrmWorkspaceDetailFuture<'a, Option<Value>, Self::Error> {
            let row = self.source.clone();
            Box::pin(async move { Ok(row) })
        }

        fn opportunity_lead_exists<'a>(
            &'a mut self,
            _lead_id: &'a str,
        ) -> CrmWorkspaceDetailFuture<'a, bool, Self::Error> {
            let value = self.opportunity_exists;
            Box::pin(async move { Ok(value) })
        }

        fn purchase_opportunity_exists<'a>(
            &'a mut self,
            _lead_id: &'a str,
            _company_id: &'a str,
        ) -> CrmWorkspaceDetailFuture<'a, bool, Self::Error> {
            let value = self.purchase_opportunity_exists;
            Box::pin(async move { Ok(value) })
        }

        fn assignment_allowed_commerce_read<'a>(
            &'a mut self,
            _actor: &'a CrmWorkspaceDetailActor,
            _scope: &'a CrmWorkspaceScope,
        ) -> CrmWorkspaceDetailFuture<'a, bool, Self::Error> {
            let value = self.assignment_allowed;
            Box::pin(async move { Ok(value) })
        }

        fn reference_allowed<'a>(
            &'a mut self,
            _actor: &'a CrmWorkspaceDetailActor,
            _capability: CrmReferenceCapability,
        ) -> CrmWorkspaceDetailFuture<'a, bool, Self::Error> {
            self.reference_calls += 1;
            let value = self.reference_allowed;
            Box::pin(async move { Ok(value) })
        }

        fn history<'a>(
            &'a mut self,
            _lead_id: &'a str,
        ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
            self.history_calls += 1;
            let rows = self.history.clone();
            Box::pin(async move { Ok(rows) })
        }
    }

    impl CrmSupportSourcePort for Fake {
        type Error = BusinessError;

        fn customer_source_cases<'a>(
            &'a mut self,
            _customer_id: &'a str,
        ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
            self.support_calls += 1;
            let rows = self.support_cases.clone();
            Box::pin(async move { Ok(rows) })
        }
    }

    struct FakePurchases(CrmWorkspacePurchases);

    impl CrmWorkspacePurchasePort for FakePurchases {
        type Error = BusinessError;

        fn purchases<'a>(
            &'a mut self,
            _company_id: &'a str,
        ) -> CrmWorkspaceDetailFuture<'a, CrmWorkspacePurchases, Self::Error> {
            let purchases = self.0.clone();
            Box::pin(async move { Ok(purchases) })
        }
    }

    fn controls(history: bool) -> CrmPurchaseControls {
        CrmPurchaseControls {
            new_work: true,
            settle_existing: true,
            history,
            revision: "rev-1".to_owned(),
        }
    }

    fn enforced(history: bool) -> FakePurchases {
        FakePurchases(CrmWorkspacePurchases {
            enforced: true,
            crm: Some(controls(history)),
            marketing: Some(controls(history)),
            hotel: Some(controls(history)),
        })
    }

    fn actor() -> CrmWorkspaceDetailActor {
        CrmWorkspaceDetailActor {
            user_id: "user-1".to_owned(),
            assignment_id: "assignment-1".to_owned(),
            role: "sales".to_owned(),
            company_id: CompanyId::new("company").expect("company"),
            branch_id: Some("branch-1".to_owned()),
            department_id: Some("department-1".to_owned()),
            permissions: vec![
                "commerce.read".to_owned(),
                "commerce.sales".to_owned(),
                "commerce.approve".to_owned(),
                "pms.read".to_owned(),
                "records.read".to_owned(),
                "support.read".to_owned(),
            ],
            modules: vec!["crm".to_owned(), "marketing".to_owned()],
            expires_at: 200,
        }
    }

    fn run<T, E>(future: impl Future<Output = Result<T, E>>) -> Result<T, E> {
        use std::task::{Context, Poll, Waker};
        let waker = Waker::noop();
        let mut context = Context::from_waker(waker);
        let mut future = Box::pin(future);
        match future.as_mut().poll(&mut context) {
            Poll::Ready(result) => result,
            Poll::Pending => panic!("test future must be ready"),
        }
    }

    fn lead_row() -> Value {
        json!({
            "id": "lead-1",
            "company_id": "company",
            "branch_id": "branch-1",
            "department_id": "department-1",
            "customer_id": "customer-1",
            "quote_id": "quote-1",
            "contact_id": "contact-1",
            "account_customer_id": "customer-1",
            "owner_id": "user-1",
            "owner_eligible": 1,
        })
    }

    #[test]
    fn workspace_returns_scoped_items_forecast_and_purchase_fields() {
        let mut fake = Fake {
            items: vec![
                json!({"id":"lead-1","opportunity_id":"opp-1","stage":"discovery","currency":"THB","expected_minor":1000}),
                json!({"id":"lead-2","opportunity_id":"opp-2","stage":"won","currency":"THB","expected_minor":500}),
            ],
            branches: vec![json!({"id":"branch-1","display_name":"HQ"})],
            campaigns: vec![json!({"id":"campaign-1"})],
            assignment_allowed: true,
            reference_allowed: true,
            ..Fake::default()
        };
        let view = run(crm_workspace(
            &actor(),
            &mut fake,
            &mut enforced(true),
            TimestampMillis::new(100),
        ))
        .expect("workspace");
        assert_eq!(view["items"].as_array().expect("items").len(), 2);
        assert_eq!(view["forecast"]["THB"]["weightedMinor"], "250");
        assert_eq!(view["forecast"]["THB"]["wonMinor"], "500");
        assert_eq!(view["canCreate"], true);
        assert_eq!(view["purchase"]["history"], true);
        assert_eq!(view["referencePurchases"]["marketing"]["history"], true);
        assert_eq!(fake.records_filtered, Some(true));
        assert_eq!(fake.records_lead, Some(None));
        assert_eq!(fake.campaigns_calls, 1);
    }

    #[test]
    fn workspace_empty_scope_and_denied_reference_stay_empty() {
        let mut fake = Fake {
            assignment_allowed: true,
            reference_allowed: false,
            campaigns: vec![json!({"id":"campaign-1"})],
            ..Fake::default()
        };
        let view = run(crm_workspace(
            &actor(),
            &mut fake,
            &mut enforced(true),
            TimestampMillis::new(100),
        ))
        .expect("workspace");
        assert!(view["items"].as_array().expect("items").is_empty());
        assert!(view["forecast"].as_object().expect("forecast").is_empty());
        assert!(view["campaigns"].as_array().expect("campaigns").is_empty());
        assert_eq!(fake.campaigns_calls, 0);
        assert_eq!(view["referencePurchases"]["marketing"]["history"], false);
    }

    #[test]
    fn workspace_unenforced_omits_purchase_and_reads_unfiltered() {
        let mut fake = Fake {
            campaigns: vec![json!({"id":"campaign-1"})],
            ..Fake::default()
        };
        let mut port = FakePurchases(CrmWorkspacePurchases::billing_disabled());
        let view = run(crm_workspace(
            &actor(),
            &mut fake,
            &mut port,
            TimestampMillis::new(100),
        ))
        .expect("workspace");
        assert!(view.get("purchase").is_none());
        assert!(view.get("referencePurchases").is_none());
        assert_eq!(fake.records_filtered, Some(false));
        assert_eq!(fake.campaigns_calls, 1);
        assert_eq!(fake.reference_calls, 0);
    }

    #[test]
    fn workspace_scope_and_purchase_denials_fail_closed() {
        let mut no_read = actor();
        no_read.permissions.retain(|value| value != "commerce.read");
        let mut fake = Fake::default();
        let error = run(crm_workspace(
            &no_read,
            &mut fake,
            &mut enforced(true),
            TimestampMillis::new(100),
        ))
        .unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        assert_eq!(fake.records_calls, 0);

        let mut stale = Fake {
            assignment_allowed: false,
            ..Fake::default()
        };
        let error = run(crm_workspace(
            &actor(),
            &mut stale,
            &mut enforced(true),
            TimestampMillis::new(100),
        ))
        .unwrap_err();
        assert_eq!(error.code, "CRM_ACCESS_CHANGED");

        let mut denied = Fake {
            assignment_allowed: true,
            ..Fake::default()
        };
        let error = run(crm_workspace(
            &actor(),
            &mut denied,
            &mut enforced(false),
            TimestampMillis::new(100),
        ))
        .unwrap_err();
        assert_eq!(error.code, "PACKAGE_REQUIRED");
    }

    #[test]
    fn detail_returns_full_payload_and_conditional_reads() {
        let mut fake = Fake {
            items: vec![lead_row()],
            recipients: vec![json!({"id":"user-1","name":"Owner"})],
            customers: vec![json!({"id":"customer-1","name":"Customer"})],
            quotes: vec![json!({"id":"quote-1"})],
            sales: vec![json!({"id":"sale-1"})],
            guest_candidates: vec![json!({"id":"guest-1"})],
            reservations: vec![json!({"id":"reservation-1","state":"confirmed"})],
            source_orders: vec![json!({"id":"order-1"})],
            source_followups: vec![json!({"id":"followup-1"})],
            support_cases: vec![json!({"id":"ticket-1"})],
            history: vec![json!({"id":"event-1","action":"create"})],
            currency: Some(json!({"currency":"THB"})),
            source: Some(
                json!({"company_id":"company","branch_id":"branch-1","department_id":"department-1"}),
            ),
            assignment_allowed: true,
            reference_allowed: true,
            ..Fake::default()
        };
        let view = run(crm_detail(
            &actor(),
            "lead-1",
            true,
            &mut fake,
            &mut enforced(true),
            TimestampMillis::new(100),
        ))
        .expect("detail");
        assert_eq!(view["row"]["id"], "lead-1");
        assert_eq!(view["companyCurrency"], "THB");
        assert_eq!(view["quotes"][0]["id"], "quote-1");
        assert_eq!(view["sales"][0]["id"], "sale-1");
        assert_eq!(view["guestCandidates"][0]["id"], "guest-1");
        assert_eq!(view["reservations"][0]["state"], "confirmed");
        assert_eq!(view["sourceOrders"][0]["id"], "order-1");
        assert_eq!(view["sourceSupport"][0]["id"], "ticket-1");
        assert_eq!(view["sourceFollowups"][0]["id"], "followup-1");
        assert_eq!(view["history"][0]["action"], "create");
        assert_eq!(view["canAct"], true);
        assert_eq!(view["canManage"], true);
        assert_eq!(view["purchase"]["revision"], "rev-1");
        assert_eq!(fake.records_lead, Some(Some("lead-1".to_owned())));
        assert_eq!(fake.records_filtered, Some(true));
        assert_eq!(fake.support_calls, 1);
        assert_eq!(fake.history_calls, 1);
    }

    #[test]
    fn detail_bare_row_skips_optional_reads_and_support_stays_gated() {
        let bare = json!({
            "id": "lead-1",
            "company_id": "company",
            "branch_id": "branch-1",
            "department_id": null,
            "owner_id": "someone-else",
            "owner_eligible": 0,
        });
        let mut fake = Fake {
            items: vec![bare],
            source: Some(
                json!({"company_id":"company","branch_id":"branch-1","department_id":null}),
            ),
            assignment_allowed: true,
            reference_allowed: true,
            support_cases: vec![json!({"id":"ticket-1"})],
            ..Fake::default()
        };
        let view = run(crm_detail(
            &actor(),
            "lead-1",
            false,
            &mut fake,
            &mut enforced(true),
            TimestampMillis::new(100),
        ))
        .expect("detail");
        assert_eq!(view["companyCurrency"], "Company currency not configured");
        assert!(view["quotes"].as_array().expect("quotes").is_empty());
        assert!(view["sales"].as_array().expect("sales").is_empty());
        assert!(view["sourceOrders"].as_array().expect("orders").is_empty());
        assert!(
            view["sourceSupport"]
                .as_array()
                .expect("support")
                .is_empty()
        );
        assert_eq!(view["canAct"], false);
        assert_eq!(fake.quotes_calls, 0);
        assert_eq!(fake.sales_calls, 0);
        assert_eq!(fake.support_calls, 0);
        assert_eq!(fake.history_calls, 1);
    }

    #[test]
    fn detail_denials_cover_source_scope_purchase_and_missing_lead() {
        // Enforced source missing: 404 before any record read.
        let mut fake = Fake {
            assignment_allowed: true,
            ..Fake::default()
        };
        let error = run(crm_detail(
            &actor(),
            "lead-1",
            true,
            &mut fake,
            &mut enforced(true),
            TimestampMillis::new(100),
        ))
        .unwrap_err();
        assert_eq!(error.code, "CRM_SOURCE_NOT_FOUND");
        assert_eq!(fake.records_calls, 0);

        // Source present but opportunity witness missing: same 404.
        let mut fake = Fake {
            source: Some(
                json!({"company_id":"company","branch_id":"branch-1","department_id":null}),
            ),
            opportunity_exists: true,
            purchase_opportunity_exists: false,
            assignment_allowed: true,
            ..Fake::default()
        };
        let error = run(crm_detail(
            &actor(),
            "lead-1",
            true,
            &mut fake,
            &mut enforced(true),
            TimestampMillis::new(100),
        ))
        .unwrap_err();
        assert_eq!(error.code, "CRM_SOURCE_NOT_FOUND");

        // History not entitled: PACKAGE_REQUIRED.
        let mut fake = Fake {
            source: Some(
                json!({"company_id":"company","branch_id":"branch-1","department_id":null}),
            ),
            assignment_allowed: true,
            ..Fake::default()
        };
        let error = run(crm_detail(
            &actor(),
            "lead-1",
            true,
            &mut fake,
            &mut enforced(false),
            TimestampMillis::new(100),
        ))
        .unwrap_err();
        assert_eq!(error.code, "PACKAGE_REQUIRED");

        // Unenforced but scoped out: CRM_LEAD_NOT_FOUND.
        let mut fake = Fake::default();
        let mut port = FakePurchases(CrmWorkspacePurchases::billing_disabled());
        let error = run(crm_detail(
            &actor(),
            "lead-1",
            true,
            &mut fake,
            &mut port,
            TimestampMillis::new(100),
        ))
        .unwrap_err();
        assert_eq!(error.code, "CRM_LEAD_NOT_FOUND");
    }
}
