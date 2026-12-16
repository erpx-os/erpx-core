//! POS-startup prerequisites read orchestration (TS
//! `adapters/pos-startup-prerequisites.ts::posStartupPrerequisites`,
//! lines 60-74) over composition-bound ports.
//!
//! Order is verbatim: permission pick (`finance.write` over
//! `finance.approve`) -> scope/permission gate (`authority-required`,
//! before any port call) -> read leases -> queued-authority fetch ->
//! enforced purchased accesses (`purchase-required` when any history
//! access is false) -> Finance references + the five cross-owner
//! posting-state fact groups -> `can*` facts from the re-resolved
//! actor -> authority-image re-check (409
//! `POS_POSTING_CONTEXT_CHANGED`) -> enforced history purchase
//! re-checks -> the retained view via `build_view`.
//!
//! Ports only: lease LOCKs, queued authority, Commercial purchase
//! reads/checks and the Commerce/POS/Inventory/Finance-retained state
//! SQL stay with composition and the owning modules; the Finance
//! references port is bound in adapters to
//! `PgPosStartupPrerequisitesReader`. The TS command path
//! (`withPosStartupPrerequisiteCommand`, receipt/boundary/replay) is
//! deliberately not ported here.
use crate::adapters::pos_startup_prerequisites::{
    ConfigurationFacts, PosStartupContextKeyActor, authority_image, build_view,
    pos_startup_context_key, posting_state_facts,
};
use crate::domain::pos_startup_prerequisites::{
    AccountRef, ChartRef, POS_STARTUP_CAPABILITIES, PeriodRef, PosStartupPrerequisitesFacts,
    PosStartupPrerequisitesView, PosStartupUnavailable, RateRef, data_unavailable,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

pub type PosStartupFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// TS `ApiError(409, 'POS_POSTING_CONTEXT_CHANGED', ...)` from the
/// read-path authority re-check.
pub fn pos_posting_context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "POS_POSTING_CONTEXT_CHANGED",
        "The selected Finance authority changed during prerequisite discovery.",
    )
}

/// Selected WorkContext facts the orchestration reads (TS `WorkContext`
/// subset): identity/scope for the gate and authority images, exact
/// permission strings for `hasPermission` mirrors.
#[derive(Clone, Debug)]
pub struct PosStartupActor {
    pub holding_id: String,
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub scope_kind: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
    pub authority: Option<Value>,
    pub queued_assignment_version: Option<i64>,
    pub identity_version: Option<i64>,
    pub role_revision: Option<i64>,
    pub hr_appointment_version: Option<i64>,
}

impl PosStartupActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|held| held == permission)
    }

    /// TS permission pick: `finance.write` when granted, else
    /// `finance.approve`.
    pub fn view_permission(&self) -> &'static str {
        if self.has_permission("finance.write") {
            "finance.write"
        } else {
            "finance.approve"
        }
    }

    /// TS line-62 gate: holding scope, no branch/department narrowing,
    /// `finance.read` plus the picked permission.
    pub fn authority_ready(&self) -> bool {
        self.scope_kind == "holding"
            && self.branch_id.is_none()
            && self.department_id.is_none()
            && self.has_permission("finance.read")
            && self.has_permission(self.view_permission())
    }

    pub fn context_actor(&self) -> PosStartupContextKeyActor {
        PosStartupContextKeyActor {
            holding_id: self.holding_id.clone(),
            company_id: self.company_id.clone(),
            user_id: self.user_id.clone(),
            assignment_id: self.assignment_id.clone(),
            role: self.role.clone(),
            branch_id: self.branch_id.clone(),
            department_id: self.department_id.clone(),
            authority: self.authority.clone(),
            queued_assignment_version: self.queued_assignment_version,
            identity_version: self.identity_version,
            role_revision: self.role_revision,
            hr_appointment_version: self.hr_appointment_version,
        }
    }
}

/// One capability's enforced accesses the orchestration reads (TS
/// `PurchasedAccess` reduced to `history`/`newWork`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PurchasedAccessFacts {
    pub new_work: bool,
    pub history: bool,
}

/// Commerce mapping group (`posStartupMappingState`): the reduced
/// configuration fields plus `JSON.stringify(configuration)` verbatim
/// (`"null"` when absent, rendered by the binding).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommerceMappingFacts {
    pub chart_id: String,
    pub currency: String,
    pub inventory_account_id: String,
    pub image: String,
}

/// Commerce documents group (`posStartupDocumentState`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommerceDocumentFacts {
    pub goods: bool,
    pub image: String,
}

/// POS source group (`posStartupSourceState`, TS `production`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosSourceFacts {
    pub economics: bool,
    pub image: String,
}

/// Inventory stock group (`posStartupInventoryState`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InventoryStockFacts {
    pub economics: bool,
    pub image: String,
}

/// Finance retained group (`posStartupFinanceState`): only the fields
/// TS `postingState` reads. `expected_sales_defaults_json` and
/// `service_json` are the exact `JSON.stringify` renderings of
/// `finance.expectedSalesDefaults` / `finance.service`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FinanceRetainedFacts {
    pub history_invalid: bool,
    pub retained_financial_image: String,
    pub expected_sales_defaults_json: String,
    pub service_json: String,
}

/// Finance reference rows plus the TS `image(rows)` preimage part.
/// Bound in production to `PgPosStartupPrerequisitesReader::load`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PosStartupReferencesFacts {
    pub image: String,
    pub charts: Vec<ChartRef>,
    pub accounts: Vec<AccountRef>,
    pub periods: Vec<PeriodRef>,
    pub rates: Vec<RateRef>,
}

/// Read-path leases (TS `leases(database, companyId)` with no kind):
/// purchase read lock, Commerce/POS/Inventory/Finance read locks,
/// queued-command-authority and scheduled-feature source locks, on
/// the caller's Holding transaction.
pub trait PosStartupLeasePort: Send {
    fn acquire_read_leases<'a>(&'a mut self, company_id: &'a str) -> PosStartupFuture<'a, ()>;
}

/// Queued-authority re-resolution (TS
/// `requirePosStartupFinanceAuthority`): permission/scope checks,
/// queued authority and production-module asserts. Returns the
/// current actor; called twice per read (initial + re-check).
pub trait PosStartupAuthorityPort: Send {
    fn require_authority<'a>(
        &'a mut self,
        actor: &'a PosStartupActor,
        permission: &'static str,
    ) -> PosStartupFuture<'a, PosStartupActor>;
}

/// Enforced Commercial purchase reads/checks for
/// [`POS_STARTUP_CAPABILITIES`] (TS `readPurchasedAccesses` /
/// `checkPurchasedCapability`, mode `'enforced'`).
pub trait PosStartupPurchasePort: Send {
    fn read_purchased_accesses<'a>(
        &'a mut self,
        company_id: &'a str,
        capabilities: &'a [&'static str],
    ) -> PosStartupFuture<'a, BTreeMap<String, PurchasedAccessFacts>>;
    /// TS `checkPurchasedCapability(..., purpose: 'history')`.
    fn check_history_capability<'a>(
        &'a mut self,
        company_id: &'a str,
        capability: &'static str,
    ) -> PosStartupFuture<'a, ()>;
}

/// The five cross-owner posting-state fact groups TS `postingState`
/// reads in parallel. Each binding renders its group image exactly as
/// the TS owner `JSON.stringify`s it.
pub trait PosStartupStatePort: Send {
    fn commerce_mapping<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PosStartupFuture<'a, Option<CommerceMappingFacts>>;
    fn commerce_documents<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PosStartupFuture<'a, CommerceDocumentFacts>;
    fn pos_source<'a>(&'a mut self, company_id: &'a str) -> PosStartupFuture<'a, PosSourceFacts>;
    fn inventory_stock<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PosStartupFuture<'a, InventoryStockFacts>;
    fn finance_retained<'a>(
        &'a mut self,
        actor: &'a PosStartupActor,
    ) -> PosStartupFuture<'a, FinanceRetainedFacts>;
}

/// Finance references (TS `references()`), bound to
/// `PgPosStartupPrerequisitesReader::load` on the caller's Holding
/// transaction connection.
pub trait PosStartupReferencesPort: Send {
    fn load_references<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PosStartupFuture<'a, PosStartupReferencesFacts>;
}

/// All ports bound by composition for one Holding transaction.
pub trait PosStartupPorts:
    PosStartupLeasePort
    + PosStartupAuthorityPort
    + PosStartupPurchasePort
    + PosStartupStatePort
    + PosStartupReferencesPort
{
}
impl<T> PosStartupPorts for T where
    T: PosStartupLeasePort
        + PosStartupAuthorityPort
        + PosStartupPurchasePort
        + PosStartupStatePort
        + PosStartupReferencesPort
{
}

fn json_bool(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}

fn json_str(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

/// TS `JSON.stringify([configuration, documents.image, production.image,
/// stock.image, finance.expectedSalesDefaults, finance.service,
/// finance.historyInvalid, finance.retainedFinancialImage])`.
fn combined_image(
    mapping: &Option<CommerceMappingFacts>,
    documents: &CommerceDocumentFacts,
    production: &PosSourceFacts,
    stock: &InventoryStockFacts,
    finance: &FinanceRetainedFacts,
) -> String {
    let configuration = mapping
        .as_ref()
        .map(|row| row.image.as_str())
        .unwrap_or("null");
    format!(
        "[{},{},{},{},{},{},{},{}]",
        configuration,
        json_str(&documents.image),
        json_str(&production.image),
        json_str(&stock.image),
        finance.expected_sales_defaults_json,
        finance.service_json,
        json_bool(finance.history_invalid),
        json_str(&finance.retained_financial_image),
    )
}

fn access<'a>(
    accesses: &'a BTreeMap<String, PurchasedAccessFacts>,
    capability: &str,
) -> Result<&'a PurchasedAccessFacts, BusinessError> {
    accesses.get(capability).ok_or_else(data_unavailable)
}

/// Full POS-startup prerequisites read (TS `posStartupPrerequisites`).
/// Composition runs this inside the Holding transaction after
/// resolving the selected actor; every port executes on that same
/// transaction snapshot.
pub async fn pos_startup_prerequisites<P: PosStartupPorts>(
    ports: &mut P,
    actor: &PosStartupActor,
) -> Result<PosStartupPrerequisitesView, BusinessError> {
    let permission = actor.view_permission();
    if !actor.authority_ready() {
        return Ok(PosStartupPrerequisitesView::unavailable(
            actor.company_id.clone(),
            PosStartupUnavailable::AuthorityRequired,
        ));
    }
    ports.acquire_read_leases(&actor.company_id.clone()).await?;
    let current = ports.require_authority(actor, permission).await?;
    let accesses = ports
        .read_purchased_accesses(&actor.company_id.clone(), &POS_STARTUP_CAPABILITIES)
        .await?;
    // A binding must return an entry per capability; a missing entry
    // fails closed instead of fabricating either verdict.
    for capability in POS_STARTUP_CAPABILITIES {
        access(&accesses, capability)?;
    }
    if !POS_STARTUP_CAPABILITIES.iter().all(|capability| {
        access(&accesses, capability)
            .map(|row| row.history)
            .unwrap_or(false)
    }) {
        return Ok(PosStartupPrerequisitesView::unavailable(
            actor.company_id.clone(),
            PosStartupUnavailable::PurchaseRequired,
        ));
    }
    let refs = ports.load_references(&current.company_id.clone()).await?;
    let mapping = ports.commerce_mapping(&current.company_id.clone()).await?;
    let documents = ports
        .commerce_documents(&current.company_id.clone())
        .await?;
    let production = ports.pos_source(&current.company_id.clone()).await?;
    let stock = ports.inventory_stock(&current.company_id.clone()).await?;
    let finance = ports.finance_retained(&current).await?;
    let configuration = mapping.as_ref().map(|row| ConfigurationFacts {
        chart_id: row.chart_id.clone(),
        currency: row.currency.clone(),
        inventory_account_id: row.inventory_account_id.clone(),
    });
    let state = posting_state_facts(
        configuration.as_ref(),
        documents.goods,
        production.economics,
        stock.economics,
        finance.history_invalid,
        &refs.charts,
        mapping
            .as_ref()
            .map(|row| row.image.clone())
            .unwrap_or_else(|| "null".to_owned()),
        finance.retained_financial_image.clone(),
        documents.image.clone(),
        stock.image.clone(),
        production.image.clone(),
        combined_image(&mapping, &documents, &production, &stock, &finance),
    );
    let active = POS_STARTUP_CAPABILITIES.iter().all(|capability| {
        access(&accesses, capability)
            .map(|row| row.new_work)
            .unwrap_or(false)
    });
    let final_actor = ports.require_authority(actor, permission).await?;
    if authority_image(&current.context_actor()) != authority_image(&final_actor.context_actor()) {
        return Err(pos_posting_context_changed());
    }
    for capability in POS_STARTUP_CAPABILITIES {
        ports
            .check_history_capability(&current.company_id.clone(), capability)
            .await?;
    }
    let facts = PosStartupPrerequisitesFacts {
        company_id: current.company_id.clone(),
        authority_ready: true,
        purchase_history: true,
        purchase_new_work: active,
        can_write: current.has_permission("finance.write"),
        can_approve: current.has_permission("finance.approve"),
        configured: state.configured,
        history: state.history,
        unsupported_existing_mapping: state.unsupported_existing_mapping,
        context_key: pos_startup_context_key(&current.context_actor(), &refs.image, &state),
    };
    build_view(
        &facts,
        &refs.charts,
        &refs.accounts,
        &refs.periods,
        &refs.rates,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::pos_startup_prerequisites::valid_context_key;

    fn actor(permissions: &[&str]) -> PosStartupActor {
        PosStartupActor {
            holding_id: "holding-1".to_owned(),
            company_id: "company-1".to_owned(),
            user_id: "user-1".to_owned(),
            assignment_id: "assign-1".to_owned(),
            role: "finance".to_owned(),
            scope_kind: "holding".to_owned(),
            branch_id: None,
            department_id: None,
            permissions: permissions.iter().map(|row| row.to_string()).collect(),
            authority: None,
            queued_assignment_version: None,
            identity_version: Some(2),
            role_revision: Some(3),
            hr_appointment_version: None,
        }
    }

    fn granted() -> PurchasedAccessFacts {
        PurchasedAccessFacts {
            new_work: true,
            history: true,
        }
    }

    fn refs() -> PosStartupReferencesFacts {
        PosStartupReferencesFacts {
            image: "[[],[],[],[],[]]".to_owned(),
            charts: vec![ChartRef {
                id: "chart-1".to_owned(),
                name: "Main".to_owned(),
                base_currency: "THB".to_owned(),
                status: "active".to_owned(),
            }],
            accounts: vec![AccountRef {
                id: "acc-1".to_owned(),
                chart_id: "chart-1".to_owned(),
                code: "1000".to_owned(),
                name: "Cash".to_owned(),
                category: "asset".to_owned(),
                currency: Some("THB".to_owned()),
                control_kind: "bank".to_owned(),
                status: "active".to_owned(),
            }],
            periods: vec![],
            rates: vec![],
        }
    }

    #[derive(Clone)]
    struct Fake {
        lease_calls: usize,
        lease_fail: bool,
        authority_calls: Vec<&'static str>,
        authority_fail_first: bool,
        current: PosStartupActor,
        final_actor: Option<PosStartupActor>,
        accesses: BTreeMap<String, PurchasedAccessFacts>,
        check_calls: Vec<&'static str>,
        check_fail: Option<&'static str>,
        refs: PosStartupReferencesFacts,
        refs_calls: usize,
        mapping: Option<CommerceMappingFacts>,
        documents: CommerceDocumentFacts,
        pos: PosSourceFacts,
        stock: InventoryStockFacts,
        fin: FinanceRetainedFacts,
        state_calls: usize,
    }

    impl Fake {
        fn new(current: PosStartupActor) -> Self {
            Self {
                lease_calls: 0,
                lease_fail: false,
                authority_calls: Vec::new(),
                authority_fail_first: false,
                current,
                final_actor: None,
                accesses: POS_STARTUP_CAPABILITIES
                    .iter()
                    .map(|capability| (capability.to_string(), granted()))
                    .collect(),
                check_calls: Vec::new(),
                check_fail: None,
                refs: refs(),
                refs_calls: 0,
                mapping: None,
                documents: CommerceDocumentFacts {
                    goods: false,
                    image: "doc".to_owned(),
                },
                pos: PosSourceFacts {
                    economics: false,
                    image: "prod".to_owned(),
                },
                stock: InventoryStockFacts {
                    economics: false,
                    image: "stock".to_owned(),
                },
                fin: FinanceRetainedFacts {
                    history_invalid: false,
                    retained_financial_image: "fin".to_owned(),
                    expected_sales_defaults_json: "null".to_owned(),
                    service_json: "null".to_owned(),
                },
                state_calls: 0,
            }
        }
    }

    impl PosStartupLeasePort for Fake {
        fn acquire_read_leases<'a>(&'a mut self, _company_id: &'a str) -> PosStartupFuture<'a, ()> {
            self.lease_calls += 1;
            let fail = self.lease_fail;
            Box::pin(async move {
                if fail {
                    Err(data_unavailable())
                } else {
                    Ok(())
                }
            })
        }
    }

    impl PosStartupAuthorityPort for Fake {
        fn require_authority<'a>(
            &'a mut self,
            _actor: &'a PosStartupActor,
            permission: &'static str,
        ) -> PosStartupFuture<'a, PosStartupActor> {
            self.authority_calls.push(permission);
            let fail_first = self.authority_fail_first && self.authority_calls.len() == 1;
            let result = if self.authority_calls.len() > 1 {
                self.final_actor
                    .clone()
                    .unwrap_or_else(|| self.current.clone())
            } else {
                self.current.clone()
            };
            Box::pin(async move {
                if fail_first {
                    Err(data_unavailable())
                } else {
                    Ok(result)
                }
            })
        }
    }

    impl PosStartupPurchasePort for Fake {
        fn read_purchased_accesses<'a>(
            &'a mut self,
            _company_id: &'a str,
            _capabilities: &'a [&'static str],
        ) -> PosStartupFuture<'a, BTreeMap<String, PurchasedAccessFacts>> {
            let accesses = self.accesses.clone();
            Box::pin(async move { Ok(accesses) })
        }

        fn check_history_capability<'a>(
            &'a mut self,
            _company_id: &'a str,
            capability: &'static str,
        ) -> PosStartupFuture<'a, ()> {
            self.check_calls.push(capability);
            let fail = self.check_fail == Some(capability);
            Box::pin(async move {
                if fail {
                    Err(data_unavailable())
                } else {
                    Ok(())
                }
            })
        }
    }

    impl PosStartupStatePort for Fake {
        fn commerce_mapping<'a>(
            &'a mut self,
            _company_id: &'a str,
        ) -> PosStartupFuture<'a, Option<CommerceMappingFacts>> {
            self.state_calls += 1;
            let mapping = self.mapping.clone();
            Box::pin(async move { Ok(mapping) })
        }

        fn commerce_documents<'a>(
            &'a mut self,
            _company_id: &'a str,
        ) -> PosStartupFuture<'a, CommerceDocumentFacts> {
            self.state_calls += 1;
            let documents = self.documents.clone();
            Box::pin(async move { Ok(documents) })
        }

        fn pos_source<'a>(
            &'a mut self,
            _company_id: &'a str,
        ) -> PosStartupFuture<'a, PosSourceFacts> {
            self.state_calls += 1;
            let pos = self.pos.clone();
            Box::pin(async move { Ok(pos) })
        }

        fn inventory_stock<'a>(
            &'a mut self,
            _company_id: &'a str,
        ) -> PosStartupFuture<'a, InventoryStockFacts> {
            self.state_calls += 1;
            let stock = self.stock.clone();
            Box::pin(async move { Ok(stock) })
        }

        fn finance_retained<'a>(
            &'a mut self,
            _actor: &'a PosStartupActor,
        ) -> PosStartupFuture<'a, FinanceRetainedFacts> {
            self.state_calls += 1;
            let fin = self.fin.clone();
            Box::pin(async move { Ok(fin) })
        }
    }

    impl PosStartupReferencesPort for Fake {
        fn load_references<'a>(
            &'a mut self,
            _company_id: &'a str,
        ) -> PosStartupFuture<'a, PosStartupReferencesFacts> {
            self.refs_calls += 1;
            let refs = self.refs.clone();
            Box::pin(async move { Ok(refs) })
        }
    }

    fn ready_actor() -> PosStartupActor {
        actor(&["finance.read", "finance.write", "finance.approve"])
    }

    #[tokio::test]
    async fn authority_required_short_circuits_before_any_port() {
        let who = actor(&["finance.read"]);
        let mut fake = Fake::new(who.clone());
        let view = pos_startup_prerequisites(&mut fake, &who).await.unwrap();
        assert_eq!(
            view.unavailable_reason,
            Some(PosStartupUnavailable::AuthorityRequired)
        );
        assert!(!view.available);
        assert_eq!(fake.lease_calls, 0);
        assert!(fake.authority_calls.is_empty());
        assert_eq!(fake.refs_calls, 0);
        assert_eq!(fake.state_calls, 0);
        let mut scoped = ready_actor();
        scoped.branch_id = Some("branch-1".to_owned());
        let mut fake = Fake::new(scoped.clone());
        let view = pos_startup_prerequisites(&mut fake, &scoped).await.unwrap();
        assert_eq!(
            view.unavailable_reason,
            Some(PosStartupUnavailable::AuthorityRequired)
        );
        assert_eq!(fake.lease_calls, 0);
    }

    #[tokio::test]
    async fn permission_pick_is_write_over_approve() {
        let who = actor(&["finance.read", "finance.write", "finance.approve"]);
        let mut fake = Fake::new(who.clone());
        pos_startup_prerequisites(&mut fake, &who).await.unwrap();
        assert_eq!(fake.authority_calls, vec!["finance.write", "finance.write"]);
        let who = actor(&["finance.read", "finance.approve"]);
        let mut fake = Fake::new(who.clone());
        let view = pos_startup_prerequisites(&mut fake, &who).await.unwrap();
        assert_eq!(
            fake.authority_calls,
            vec!["finance.approve", "finance.approve"]
        );
        assert!(view.available);
        assert!(!view.can_create_chart);
        assert!(view.can_confirm_rate);
    }

    #[tokio::test]
    async fn purchase_required_short_circuits_after_authority() {
        let who = ready_actor();
        let mut fake = Fake::new(who.clone());
        fake.accesses.get_mut("pos.sales").unwrap().history = false;
        let view = pos_startup_prerequisites(&mut fake, &who).await.unwrap();
        assert_eq!(
            view.unavailable_reason,
            Some(PosStartupUnavailable::PurchaseRequired)
        );
        assert_eq!(fake.lease_calls, 1);
        assert_eq!(fake.authority_calls.len(), 1);
        assert_eq!(fake.refs_calls, 0);
        assert_eq!(fake.state_calls, 0);
        assert!(fake.check_calls.is_empty());
    }

    #[tokio::test]
    async fn missing_capability_entry_fails_closed() {
        let who = ready_actor();
        let mut fake = Fake::new(who.clone());
        fake.accesses.remove("finance.pos-posting");
        let error = pos_startup_prerequisites(&mut fake, &who)
            .await
            .unwrap_err();
        assert_eq!(error, data_unavailable());
        assert_eq!(fake.refs_calls, 0);
    }

    #[tokio::test]
    async fn happy_initial_view_and_rechecks() {
        let who = ready_actor();
        let mut fake = Fake::new(who.clone());
        let view = pos_startup_prerequisites(&mut fake, &who).await.unwrap();
        assert!(view.available);
        assert_eq!(view.configured, Some(false));
        assert!(view.can_create_chart && view.can_create_account);
        assert!(view.can_create_period && view.can_confirm_rate);
        assert_eq!(view.unavailable_reason, None);
        assert!(view.context_key.as_deref().is_some_and(valid_context_key));
        assert_eq!(view.charts.len(), 1);
        assert_eq!(view.accounts.len(), 1);
        assert_eq!(fake.lease_calls, 1);
        assert_eq!(fake.refs_calls, 1);
        assert_eq!(fake.state_calls, 5);
        assert_eq!(
            fake.check_calls,
            vec!["pos.sales", "inventory.stock-core", "finance.pos-posting"]
        );
    }

    #[tokio::test]
    async fn history_without_mapping_requires_review() {
        let who = ready_actor();
        let mut fake = Fake::new(who.clone());
        fake.documents.goods = true;
        let view = pos_startup_prerequisites(&mut fake, &who).await.unwrap();
        assert!(view.available);
        assert_eq!(
            view.unavailable_reason,
            Some(PosStartupUnavailable::HistoryRequiresReview)
        );
        assert!(!view.can_create_chart);
        assert!(view.can_create_account && view.can_create_period);
    }

    #[tokio::test]
    async fn unsupported_mapping_blocks_account_creation() {
        let who = ready_actor();
        let mut fake = Fake::new(who.clone());
        fake.mapping = Some(CommerceMappingFacts {
            chart_id: "chart-1".to_owned(),
            currency: "USD".to_owned(),
            inventory_account_id: "acc-1".to_owned(),
            image: "{\"chartId\":\"chart-1\"}".to_owned(),
        });
        let view = pos_startup_prerequisites(&mut fake, &who).await.unwrap();
        assert_eq!(view.configured, Some(true));
        assert!(view.unsupported_existing_mapping);
        assert!(!view.can_create_account);
        assert!(!view.can_create_chart);
        assert!(view.can_create_period);
    }

    #[tokio::test]
    async fn authority_change_conflicts_before_purchase_checks() {
        let who = ready_actor();
        let mut fake = Fake::new(who.clone());
        let mut changed = who.clone();
        changed.role_revision = Some(9);
        fake.final_actor = Some(changed);
        let error = pos_startup_prerequisites(&mut fake, &who)
            .await
            .unwrap_err();
        assert_eq!(error, pos_posting_context_changed());
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "POS_POSTING_CONTEXT_CHANGED");
        assert!(fake.check_calls.is_empty());
    }

    #[tokio::test]
    async fn purchase_recheck_failure_propagates_in_capability_order() {
        let who = ready_actor();
        let mut fake = Fake::new(who.clone());
        fake.check_fail = Some("inventory.stock-core");
        let error = pos_startup_prerequisites(&mut fake, &who)
            .await
            .unwrap_err();
        assert_eq!(error, data_unavailable());
        assert_eq!(fake.check_calls, vec!["pos.sales", "inventory.stock-core"]);
    }

    #[tokio::test]
    async fn inactive_new_work_disables_every_can_flag() {
        let who = ready_actor();
        let mut fake = Fake::new(who.clone());
        fake.accesses
            .get_mut("inventory.stock-core")
            .unwrap()
            .new_work = false;
        let view = pos_startup_prerequisites(&mut fake, &who).await.unwrap();
        assert!(view.available);
        assert!(!view.can_create_chart && !view.can_create_account);
        assert!(!view.can_create_period && !view.can_confirm_rate);
    }

    #[tokio::test]
    async fn can_flags_come_from_the_current_actor() {
        let who = ready_actor();
        let mut current = who.clone();
        current.permissions = vec!["finance.read".to_owned(), "finance.write".to_owned()];
        let mut fake = Fake::new(current);
        let view = pos_startup_prerequisites(&mut fake, &who).await.unwrap();
        assert!(view.can_create_chart);
        assert!(!view.can_confirm_rate);
    }

    #[tokio::test]
    async fn lease_and_authority_failures_propagate_before_reads() {
        let who = ready_actor();
        let mut fake = Fake::new(who.clone());
        fake.lease_fail = true;
        let error = pos_startup_prerequisites(&mut fake, &who)
            .await
            .unwrap_err();
        assert_eq!(error, data_unavailable());
        assert!(fake.authority_calls.is_empty());
        let mut fake = Fake::new(who.clone());
        fake.authority_fail_first = true;
        let error = pos_startup_prerequisites(&mut fake, &who)
            .await
            .unwrap_err();
        assert_eq!(error, data_unavailable());
        assert_eq!(fake.refs_calls, 0);
        assert_eq!(fake.state_calls, 0);
    }

    #[test]
    fn combined_image_matches_ts_posting_state_image() {
        let mapping = Some(CommerceMappingFacts {
            chart_id: "chart-1".to_owned(),
            currency: "THB".to_owned(),
            inventory_account_id: "acc-1".to_owned(),
            image: "{\"chartId\":\"chart-1\"}".to_owned(),
        });
        let documents = CommerceDocumentFacts {
            goods: false,
            image: "doc-image".to_owned(),
        };
        let production = PosSourceFacts {
            economics: false,
            image: "prod-image".to_owned(),
        };
        let stock = InventoryStockFacts {
            economics: true,
            image: "stock-image".to_owned(),
        };
        let finance = FinanceRetainedFacts {
            history_invalid: true,
            retained_financial_image: "fin-image".to_owned(),
            expected_sales_defaults_json: "{\"chartId\":\"chart-1\"}".to_owned(),
            service_json: "null".to_owned(),
        };
        assert_eq!(
            combined_image(&mapping, &documents, &production, &stock, &finance),
            "[{\"chartId\":\"chart-1\"},\"doc-image\",\"prod-image\",\"stock-image\",{\"chartId\":\"chart-1\"},null,true,\"fin-image\"]"
        );
        assert_eq!(
            combined_image(&None, &documents, &production, &stock, &finance),
            "[null,\"doc-image\",\"prod-image\",\"stock-image\",{\"chartId\":\"chart-1\"},null,true,\"fin-image\"]"
        );
    }
}
