//! Rust launcher enumeration port behind `SwitcherLauncherPort`, mirroring
//! the TS wiring in `account-switcher.ts` (`workspaces:30`), `adapters/
//! product-launcher.ts` (`productLaunchChoices`) and `adapters/
//! admin-launcher.ts` (`adminLaunchChoices`) over the shared application
//! rules in `application/product-launcher.ts` and `application/
//! admin-launcher.ts`.
//!
//! Split of authority:
//! - Candidates: [`PgSwitcherLauncherPorts::for_holdings`] binds the real
//!   pool-backed [`HoldingSwitcherWorkspaceChoicesPort`]: the account
//!   session verifies on the Control pool, then each registered Holding
//!   pool executes the Organization owner plans
//!   (`workspace_choice_assignments`, `workspace_choice_nodes` via
//!   `owner_statement`) plus the IAM role-scope read, flattened by the
//!   pure [`workspace_candidates`] port of TS
//!   `buildWorkspaceHoldingChoice(includeInheritedDepartments=true)` +
//!   `productWorkspaceCandidates`. [`fail_closed`] keeps the unavailable
//!   default for tests.
//! - Access: the Pg adapter reads the existing identity SQL in each
//!   registered Holding unit (`read_account_work_roles` assignments and
//!   modules, `workspace_choices` lineages, `require_current`), exactly
//!   like the front/work legs of `PgAccountSwitcherPorts`.
//! - Purchase facts, module access/presentation, module readiness and the
//!   ten per-product startup entries are connection-bound nested ports
//!   invoked inside the same Holding unit, mirroring
//!   `ExpenseCreationProbe`. Their real implementations live in
//!   `account_switcher_launcher_ports` (owner planned reads executed on
//!   the caller's connection plus the pure owner rules ported there);
//!   the `No*`/`Never*`/`Empty*` defaults here stay fail closed for
//!   tests. `for_holdings` stores the implementations composition
//!   passes for these legs and for the product catalogue.
//! - Product definitions, office landings, startup landing paths, entry
//!   capabilities and commercial-admission deferral stay with the
//!   commercial/product-landings catalogue behind
//!   [`SwitcherLauncherProductsPort`]; its default is empty.
//!
//! Pure builders in this module own only the launcher gating, purpose
//! priority and href construction from `application/product-launcher.ts`
//! and `application/admin-launcher.ts`. Presentation predicates owned by
//! the startup-entry crates are delegated to the startup port returning
//! `None`; this module never fabricates a landing, purchase or readiness.
use crate::adapters::account_switcher_backend::SwitcherLauncherPort;
use crate::adapters::account_switcher_backend::SwitcherOriginPort;
use crate::adapters::account_switcher_http::AccountSwitcherFuture;
use crate::domain::account_switcher::{
    AdminLaunchChoice, AdminWorkspaceTarget, HoldingWorkspaceScope, ProductLaunchChoice,
    admin_workspace_target, component_encode, form_encode, invalid_workspace, workspace_base,
};
use erpx_identity_access_server::public::account_holding_bindings::{
    ConfiguredHoldingRegistry, lock_holding_binding_sources,
};
use erpx_identity_access_server::public::account_inbound_http::parse_inbound_account_request;
use erpx_identity_access_server::public::account_sessions::verify_session_in_transaction;
use erpx_identity_access_server::public::account_work_roles::{
    lock_account_work_roles, read_account_work_roles,
};
use erpx_identity_access_server::public::effective_authority::HoldingWorkSourcePreparation;
use erpx_identity_access_server::public::work_context::{
    HoldingAccountWorkScope, HoldingWorkContextInspector, HoldingWorkspaceRequest,
};
use erpx_identity_access_server::public::{AccountPolicy, RequestAudience};
use erpx_organization_server::public::organization_owner_write::owner_statement;
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind};
use serde_json::{Value, json};
use sqlx::postgres::PgArguments;
use sqlx::{Arguments, PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

/// Exact blocker for the TS-only organization workspace-choices reader.
pub fn workspace_choices_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ACCOUNT_SWITCHER_WORKSPACE_CHOICES_UNAVAILABLE",
        "Workspace choices are unavailable.",
    )
}

fn persistence() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ACCOUNT_SWITCHER_UNAVAILABLE",
        "The account switcher is temporarily unavailable.",
    )
}

fn transaction(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => persistence(),
    }
}

/// TS `denied(error)`: account-access refusals skip one candidate instead
/// of blanking the whole enumeration (`product-launcher.ts:90`).
fn is_denied(error: &BusinessError) -> bool {
    matches!(
        error.kind,
        FailureKind::Unauthenticated | FailureKind::Forbidden | FailureKind::NotFound
    ) || matches!(
        error.code,
        "FORBIDDEN" | "WORKSPACE_NOT_FOUND" | "COMPANY_REQUIRED"
    )
}

/// One flattened workspace candidate (`WorkspaceChoice` company/branch/
/// department destinations, `product-launcher.ts:24-38`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LauncherWorkspaceCandidate {
    pub holding_label: String,
    pub company_label: String,
    pub company_id: String,
    pub workspace_label: String,
    pub branch_label: Option<String>,
    pub scope: HoldingWorkspaceScope,
}

pub fn scope_kind(scope: &HoldingWorkspaceScope) -> &'static str {
    match scope {
        HoldingWorkspaceScope::Holding { .. } => "holding",
        HoldingWorkspaceScope::Branch { .. } => "branch",
        HoldingWorkspaceScope::Department { .. } => "department",
    }
}

fn scope_slugs(scope: &HoldingWorkspaceScope) -> (Option<String>, Option<String>) {
    match scope {
        HoldingWorkspaceScope::Holding { .. } => (None, None),
        HoldingWorkspaceScope::Branch { branch_slug, .. } => (Some(branch_slug.clone()), None),
        HoldingWorkspaceScope::Department {
            branch_slug,
            department_slug,
            ..
        } => (branch_slug.clone(), Some(department_slug.clone())),
    }
}

/// Organization choices enumeration (TS `productWorkspaceChoices`).
pub trait SwitcherWorkspaceChoicesPort: Send + Sync {
    fn workspace_choices<'a>(
        &'a self,
        headers: &'a HeaderMap,
    ) -> AccountSwitcherFuture<'a, Vec<LauncherWorkspaceCandidate>>;
}

/// Fail-closed default: composition injects the organization reader port.
pub struct UnavailableSwitcherWorkspaceChoicesPort;

impl SwitcherWorkspaceChoicesPort for UnavailableSwitcherWorkspaceChoicesPort {
    fn workspace_choices<'a>(
        &'a self,
        _headers: &'a HeaderMap,
    ) -> AccountSwitcherFuture<'a, Vec<LauncherWorkspaceCandidate>> {
        Box::pin(async move { Err(workspace_choices_unavailable()) })
    }
}

/// Company purchase facts for the `history` purpose (TS
/// `readCompanyPurchaseFacts` + `visiblePurchasedProducts` +
/// `purchasedCapabilityPurpose`): visible product ids plus the resolved
/// purpose (`new-work` / `settle-existing` / `history`) per capability.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LauncherPurchaseFacts {
    pub visible_products: Vec<String>,
    pub capability_purposes: BTreeMap<String, String>,
}

impl LauncherPurchaseFacts {
    pub fn purpose(&self, capability: &str) -> Option<&str> {
        self.capability_purposes.get(capability).map(String::as_str)
    }
    pub fn capabilities(&self) -> Vec<String> {
        self.capability_purposes.keys().cloned().collect()
    }
    pub fn has_capabilities(&self, required: &[&str]) -> bool {
        required.iter().all(|c| self.purpose(c).is_some())
    }
}

/// Purchase-facts read on the caller's Holding connection. The Commercial
/// owner port is bound by composition; it must never open a transaction.
pub trait SwitcherPurchaseFactsPort: Send + Sync {
    fn purchase_facts<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        holding_id: &'a str,
        company_id: &'a str,
        now: i64,
    ) -> PgWorkFuture<'a, LauncherPurchaseFacts, BusinessError>;
}

/// Fail-closed default: no purchased product is ever fabricated.
pub struct NoSwitcherPurchaseFactsPort;

impl SwitcherPurchaseFactsPort for NoSwitcherPurchaseFactsPort {
    fn purchase_facts<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _holding_id: &'a str,
        _company_id: &'a str,
        _now: i64,
    ) -> PgWorkFuture<'a, LauncherPurchaseFacts, BusinessError> {
        Box::pin(async move { Ok(LauncherPurchaseFacts::default()) })
    }
}

/// Identity facts for one assignment leg of the launcher read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LauncherAssignmentRef {
    pub id: String,
    pub role: String,
    pub version: i64,
    pub modules: Vec<String>,
    pub scope_kind: String,
}

/// Module-access facts (TS `accountWorkModuleAccess`): presentation
/// modules, published permissions and the beta flag per assignment.
/// `permissions: None` with `Some` access means the assignment carries no
/// permission map and is skipped, as in TS.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LauncherModuleAccess {
    pub presentation_modules: Vec<String>,
    pub permissions: Option<Vec<String>>,
    pub beta: bool,
}

pub trait SwitcherModuleAccessPort: Send + Sync {
    #[allow(clippy::too_many_arguments)]
    fn module_access<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        holding_id: &'a str,
        company_id: &'a str,
        assignment: &'a LauncherAssignmentRef,
        user_id: &'a str,
        session_id: Option<&'a str>,
        now: i64,
    ) -> PgWorkFuture<'a, Option<LauncherModuleAccess>, BusinessError>;
}

/// Fail-closed default: the Pg adapter falls back to probing the bounded
/// launcher permission set through the existing identity role SQL.
pub struct NoSwitcherModuleAccessPort;

impl SwitcherModuleAccessPort for NoSwitcherModuleAccessPort {
    fn module_access<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _holding_id: &'a str,
        _company_id: &'a str,
        _assignment: &'a LauncherAssignmentRef,
        _user_id: &'a str,
        _session_id: Option<&'a str>,
        _now: i64,
    ) -> PgWorkFuture<'a, Option<LauncherModuleAccess>, BusinessError> {
        Box::pin(async move { Ok(None) })
    }
}

/// Production module readiness (TS `assertProductionModuleEnabled`;
/// `FEATURE_COMING_SOON` returns `false`, other errors propagate).
pub trait SwitcherReadinessPort: Send + Sync {
    fn module_ready<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        holding_id: &'a str,
        company_id: &'a str,
        module_id: &'a str,
        now: i64,
    ) -> PgWorkFuture<'a, bool, BusinessError>;
}

/// Fail-closed default: no module is reported ready.
pub struct NeverReadySwitcherReadinessPort;

impl SwitcherReadinessPort for NeverReadySwitcherReadinessPort {
    fn module_ready<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _holding_id: &'a str,
        _company_id: &'a str,
        _module_id: &'a str,
        _now: i64,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move { Ok(false) })
    }
}

/// The ten TS startup/source-record entry legs
/// (`product-launcher.ts:78-87`), in TS evaluation order.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum StartupEntryKind {
    ExpensePostingPrerequisites,
    PayrollPostingPrerequisites,
    PeopleFinancialExpense,
    PeopleFinancialPayroll,
    AssetsFinancial,
    LearningWorkerStartup,
    ProjectWorkerStartup,
    PosStartup,
    ManufacturingPostingSetup,
    ManufacturingInitialPhysicalStockCount,
    InitialPhysicalStockCount,
}

pub const STARTUP_ENTRY_KINDS: [StartupEntryKind; 11] = [
    StartupEntryKind::ExpensePostingPrerequisites,
    StartupEntryKind::PayrollPostingPrerequisites,
    StartupEntryKind::PeopleFinancialExpense,
    StartupEntryKind::PeopleFinancialPayroll,
    StartupEntryKind::AssetsFinancial,
    StartupEntryKind::LearningWorkerStartup,
    StartupEntryKind::ProjectWorkerStartup,
    StartupEntryKind::PosStartup,
    StartupEntryKind::ManufacturingPostingSetup,
    StartupEntryKind::ManufacturingInitialPhysicalStockCount,
    StartupEntryKind::InitialPhysicalStockCount,
];

/// A present startup source record (TS `{ revision, purchasePurpose }`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LauncherStartupFact {
    pub purchase_purpose: String,
}

/// Candidate workspace scope facts the startup entries gate on (TS
/// `ProductScope` branch/department ids plus the verified session user).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LauncherStartupScope {
    pub scope_kind: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub user_id: String,
    pub session_id: Option<String>,
}

/// Startup source records on the caller's Holding connection. The owner
/// port also owns the TS presentation predicate per kind: returning
/// `None` is the fail-closed answer for every gate in this module.
pub trait SwitcherStartupEntriesPort: Send + Sync {
    #[allow(clippy::too_many_arguments)]
    fn startup_entry<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        holding_id: &'a str,
        company_id: &'a str,
        kind: StartupEntryKind,
        assignment: &'a LauncherAssignmentRef,
        scope: &'a LauncherStartupScope,
        now: i64,
    ) -> PgWorkFuture<'a, Option<LauncherStartupFact>, BusinessError>;
}

/// Fail-closed default: no startup source record exists.
pub struct NoSwitcherStartupEntriesPort;

impl SwitcherStartupEntriesPort for NoSwitcherStartupEntriesPort {
    fn startup_entry<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _holding_id: &'a str,
        _company_id: &'a str,
        _kind: StartupEntryKind,
        _assignment: &'a LauncherAssignmentRef,
        _scope: &'a LauncherStartupScope,
        _now: i64,
    ) -> PgWorkFuture<'a, Option<LauncherStartupFact>, BusinessError> {
        Box::pin(async move { Ok(None) })
    }
}

/// Verified-session facts the admin availability reader re-derives its
/// access from inside the Holding unit (TS `adminWorkspaceAvailabilityReader`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LauncherAdminContext {
    pub user_id: String,
    pub session_id: Option<String>,
    pub assignments: Vec<LauncherAssignmentRef>,
    pub scope_kind: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Admin workspace availability (TS `adminWorkspaceAvailabilityReader`).
pub trait SwitcherAdminAvailabilityPort: Send + Sync {
    fn admin_available<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        holding_id: &'a str,
        target: &'a AdminWorkspaceTarget,
        context: &'a LauncherAdminContext,
        now: i64,
    ) -> PgWorkFuture<'a, bool, BusinessError>;
}

/// Fail-closed default: administration is never reported available.
pub struct NoSwitcherAdminAvailabilityPort;

impl SwitcherAdminAvailabilityPort for NoSwitcherAdminAvailabilityPort {
    fn admin_available<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _holding_id: &'a str,
        _target: &'a AdminWorkspaceTarget,
        _context: &'a LauncherAdminContext,
        _now: i64,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move { Ok(false) })
    }
}

/// Per-Holding admin origin (TS `configuredProductOrigin('admin', slug)`);
/// the product-key origin port cannot carry a Holding slug.
pub trait SwitcherAdminOriginPort: Send + Sync {
    fn admin_origin(&self, holding_slug: &str) -> Option<String>;
}

pub struct NoSwitcherAdminOriginPort;

impl SwitcherAdminOriginPort for NoSwitcherAdminOriginPort {
    fn admin_origin(&self, _holding_slug: &str) -> Option<String> {
        None
    }
}

/// Product catalogue vocabulary (TS `products` definitions).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LauncherProductDefinition {
    pub id: String,
    pub label: String,
    pub shell_front: bool,
    pub landing: Option<String>,
    pub modules: Vec<String>,
}

/// Office-landing context (TS `context` in `product-launcher.ts:113`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LauncherLandingContext {
    pub role: String,
    pub permissions: Vec<String>,
    pub scope_kind: String,
    pub modules: Vec<String>,
    pub ready_modules: Vec<String>,
    pub beta: bool,
    pub commercial_admission_deferred: bool,
    pub capabilities: Vec<String>,
}

/// Commercial catalogue port: product definitions, deferral, office
/// landings (`productOfficeLanding`), startup landing paths, entry
/// capabilities (`productEntryCapability`) and the Holding front URL
/// rewrite (`holdingFrontUiUrl`, `None` keeps the origin SSO href).
pub trait SwitcherLauncherProductsPort: Send + Sync {
    fn products(&self) -> Vec<LauncherProductDefinition>;
    fn deferred(&self, _product_id: &str) -> bool {
        false
    }
    fn office_landing(
        &self,
        _definition: &LauncherProductDefinition,
        _context: &LauncherLandingContext,
    ) -> Option<String> {
        None
    }
    fn startup_landing(&self, _kind: StartupEntryKind) -> Option<String> {
        None
    }
    fn entry_capability(&self, _product_id: &str, _landing: &str) -> Option<String> {
        None
    }
    fn holding_front_url(&self, _target: &str, _app: &str) -> Option<String> {
        None
    }
}

/// Fail-closed default: no product definition, landing or capability.
pub struct EmptySwitcherLauncherProductsPort;

impl SwitcherLauncherProductsPort for EmptySwitcherLauncherProductsPort {
    fn products(&self) -> Vec<LauncherProductDefinition> {
        Vec::new()
    }
}

/// Resolved per-assignment launcher facts after the identity reads.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LauncherAssignmentFacts {
    pub id: String,
    pub role: String,
    pub version: Option<i64>,
    pub modules: Vec<String>,
    pub presentation_modules: Vec<String>,
    pub permissions: Vec<String>,
    pub beta: bool,
    pub startup: BTreeMap<StartupEntryKind, LauncherStartupFact>,
}

/// Resolved per-candidate access facts (TS `AccountAccessContext` plus
/// `ProductModuleAccess` merged per assignment).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LauncherAccessFacts {
    pub holding_id: String,
    pub scope_kind: String,
    pub assignments: Vec<LauncherAssignmentFacts>,
    /// Modules the readiness port reported ready for this candidate.
    pub ready_modules: BTreeSet<String>,
}

/// The nested launcher ports bundle bound by composition. `Default` and
/// [`PgSwitcherLauncherPorts::fail_closed`] are fully fail-closed.
#[derive(Clone)]
pub struct PgSwitcherLauncherPorts {
    pub choices: Arc<dyn SwitcherWorkspaceChoicesPort>,
    pub purchase: Arc<dyn SwitcherPurchaseFactsPort>,
    pub module_access: Arc<dyn SwitcherModuleAccessPort>,
    pub readiness: Arc<dyn SwitcherReadinessPort>,
    pub startup: Arc<dyn SwitcherStartupEntriesPort>,
    pub admin_availability: Arc<dyn SwitcherAdminAvailabilityPort>,
    pub admin_origin: Arc<dyn SwitcherAdminOriginPort>,
    pub products: Arc<dyn SwitcherLauncherProductsPort>,
    /// TS `holdingRoutingEnabled`: launch hrefs carry `app=` and pos/pms
    /// front targets rewrite through the catalogue front URL.
    pub holding_addresses: bool,
}

impl Default for PgSwitcherLauncherPorts {
    fn default() -> Self {
        Self::fail_closed()
    }
}

impl PgSwitcherLauncherPorts {
    pub fn fail_closed() -> Self {
        Self {
            choices: Arc::new(UnavailableSwitcherWorkspaceChoicesPort),
            purchase: Arc::new(NoSwitcherPurchaseFactsPort),
            module_access: Arc::new(NoSwitcherModuleAccessPort),
            readiness: Arc::new(NeverReadySwitcherReadinessPort),
            startup: Arc::new(NoSwitcherStartupEntriesPort),
            admin_availability: Arc::new(NoSwitcherAdminAvailabilityPort),
            admin_origin: Arc::new(NoSwitcherAdminOriginPort),
            products: Arc::new(EmptySwitcherLauncherProductsPort),
            holding_addresses: false,
        }
    }
}

fn launcher_configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ACCOUNT_SWITCHER_LAUNCHER_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding pools.",
    )
}

/// Exact coverage check for `for_holdings` entries: non-empty, distinct,
/// and exactly the slugs of the configured Holding registry. A missing
/// Holding pool would silently drop that Holding from enumeration, so it
/// fails closed at build time instead (legal/finance `for_holdings`
/// precedent).
fn validate_holding_entry_slugs(
    slugs: &[String],
    configured: &BTreeSet<String>,
) -> Result<(), BusinessError> {
    if slugs.is_empty() || slugs.len() > 64 {
        return Err(launcher_configuration_invalid());
    }
    let seen: BTreeSet<&String> = slugs.iter().collect();
    if seen.len() != slugs.len()
        || slugs.iter().any(|slug| slug.is_empty())
        || seen.iter().any(|slug| !configured.contains(*slug))
        || configured.iter().any(|slug| !seen.contains(slug))
    {
        return Err(launcher_configuration_invalid());
    }
    Ok(())
}

/// Real per-Holding admin origins from the configured policy and registry
/// (TS `configuredProductOrigin('admin', slug)`): the `admin` product
/// origin registered for that Holding, falling back to the Holding's own
/// configured origin. Holdings without either stay unavailable.
#[derive(Clone, Debug, Default)]
pub struct PolicySwitcherAdminOrigins {
    by_slug: BTreeMap<String, String>,
}

impl PolicySwitcherAdminOrigins {
    pub fn new(policy: &AccountPolicy, registry: &ConfiguredHoldingRegistry) -> Self {
        let mut by_slug = BTreeMap::new();
        for entry in registry.configured() {
            if by_slug.contains_key(&entry.slug) {
                continue;
            }
            let product_origin = policy
                .products
                .iter()
                .find(|product| {
                    product.audience == "admin" && product.holding_id == entry.holding_id
                })
                .map(|product| product.origin.clone());
            let holding_origin = policy
                .holdings
                .iter()
                .find(|holding| {
                    holding
                        .audience
                        .splitn(4, ':')
                        .nth(2)
                        .is_some_and(|id| id == entry.holding_id.as_str())
                })
                .map(|holding| holding.origin.clone());
            if let Some(origin) = product_origin.or(holding_origin) {
                by_slug.insert(entry.slug.clone(), origin);
            }
        }
        Self { by_slug }
    }
}

impl SwitcherAdminOriginPort for PolicySwitcherAdminOrigins {
    fn admin_origin(&self, holding_slug: &str) -> Option<String> {
        self.by_slug.get(holding_slug).cloned()
    }
}

/// One assignment row of the Organization `workspace_choice_assignments`
/// plan, after the role-scope filter (`WorkspaceChoiceAssignment`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LauncherChoiceAssignment {
    pub role: String,
    pub company_id: String,
    pub company_name: String,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
}

/// One branch/department row of the `workspace_choice_nodes` plan
/// (`WorkspaceChoiceNode`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LauncherChoiceNode {
    pub id: String,
    pub kind: String,
    pub slug: String,
    pub label: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub branch_slug: Option<String>,
}

fn label_then_id(label_a: &str, id_a: &str, label_b: &str, id_b: &str) -> std::cmp::Ordering {
    label_a
        .to_lowercase()
        .cmp(&label_b.to_lowercase())
        .then_with(|| id_a.cmp(id_b))
}

/// Pure port of TS `buildWorkspaceHoldingChoice` with
/// `includeInheritedDepartments=true` flattened by
/// `productWorkspaceCandidates`: Holding grants expose the Company and
/// every Branch (with its Departments as Department candidates); Branch
/// grants expose that Branch; direct Department grants expose only the
/// Department. Companies, branches and departments sort by label, then
/// id. Brands are presentation-only in TS and no candidate consumes
/// them, so they are not read here.
pub fn workspace_candidates(
    holding_slug: &str,
    holding_label: &str,
    assignments: &[LauncherChoiceAssignment],
    nodes: &[LauncherChoiceNode],
) -> Vec<LauncherWorkspaceCandidate> {
    let mut grants_by_company: BTreeMap<&str, Vec<&LauncherChoiceAssignment>> = BTreeMap::new();
    for assignment in assignments {
        grants_by_company
            .entry(assignment.company_id.as_str())
            .or_default()
            .push(assignment);
    }
    let mut company_rows: Vec<(&str, &str, &Vec<&LauncherChoiceAssignment>)> = grants_by_company
        .iter()
        .filter_map(|(company_id, grants)| {
            grants
                .first()
                .filter(|first| !first.company_name.is_empty())
                .map(|first| (*company_id, first.company_name.as_str(), grants))
        })
        .collect();
    company_rows.sort_by(|a, b| label_then_id(a.1, a.0, b.1, b.0));
    let mut candidates = Vec::new();
    for (company_id, company_name, grants) in &company_rows {
        let holding_grant = grants.iter().any(|g| g.scope_kind == "holding");
        let branch_grants: BTreeSet<&str> = grants
            .iter()
            .filter(|g| g.scope_kind == "branch")
            .filter_map(|g| g.scope_node_id.as_deref())
            .collect();
        let department_grants: BTreeSet<&str> = grants
            .iter()
            .filter(|g| g.scope_kind == "department")
            .filter_map(|g| g.scope_node_id.as_deref())
            .collect();
        let company_nodes: Vec<&LauncherChoiceNode> = nodes
            .iter()
            .filter(|node| node.company_id == *company_id)
            .collect();
        let mut branch_nodes: Vec<&LauncherChoiceNode> = company_nodes
            .iter()
            .copied()
            .filter(|node| node.kind == "branch")
            .collect();
        branch_nodes.sort_by(|a, b| label_then_id(&a.label, &a.id, &b.label, &b.id));
        let visible_branches: BTreeSet<&str> = branch_nodes
            .iter()
            .filter(|branch| holding_grant || branch_grants.contains(branch.id.as_str()))
            .map(|branch| branch.id.as_str())
            .collect();
        let mut fallback_departments: Vec<&LauncherChoiceNode> = company_nodes
            .iter()
            .copied()
            .filter(|node| node.kind == "department")
            .filter(|department| {
                holding_grant
                    || department
                        .branch_id
                        .as_deref()
                        .is_some_and(|branch| branch_grants.contains(branch))
                    || department_grants.contains(department.id.as_str())
            })
            .collect();
        fallback_departments.sort_by(|a, b| label_then_id(&a.label, &a.id, &b.label, &b.id));
        let fallback_branches: BTreeSet<&str> = fallback_departments
            .iter()
            .filter_map(|department| department.branch_id.as_deref())
            .collect();
        let candidate =
            |scope: HoldingWorkspaceScope,
             workspace_label: String,
             branch_label: Option<String>| LauncherWorkspaceCandidate {
                holding_label: holding_label.to_owned(),
                company_label: (*company_name).to_owned(),
                company_id: (*company_id).to_owned(),
                workspace_label,
                branch_label,
                scope,
            };
        if holding_grant {
            candidates.push(candidate(
                HoldingWorkspaceScope::Holding {
                    holding_slug: holding_slug.to_owned(),
                },
                (*company_name).to_owned(),
                None,
            ));
        }
        for branch in &branch_nodes {
            if visible_branches.contains(branch.id.as_str()) {
                candidates.push(candidate(
                    HoldingWorkspaceScope::Branch {
                        holding_slug: holding_slug.to_owned(),
                        branch_slug: branch.slug.clone(),
                    },
                    branch.label.clone(),
                    None,
                ));
            } else if !fallback_branches.contains(branch.id.as_str()) {
                continue;
            }
            for department in fallback_departments
                .iter()
                .filter(|department| department.branch_id.as_deref() == Some(branch.id.as_str()))
            {
                candidates.push(candidate(
                    HoldingWorkspaceScope::Department {
                        holding_slug: holding_slug.to_owned(),
                        branch_slug: Some(
                            department
                                .branch_slug
                                .clone()
                                .unwrap_or_else(|| branch.slug.clone()),
                        ),
                        department_slug: department.slug.clone(),
                    },
                    format!("{} / {}", branch.label, department.label),
                    Some(branch.label.clone()),
                ));
            }
        }
        for department in fallback_departments
            .iter()
            .filter(|department| department.branch_id.is_none())
        {
            candidates.push(candidate(
                HoldingWorkspaceScope::Department {
                    holding_slug: holding_slug.to_owned(),
                    branch_slug: None,
                    department_slug: department.slug.clone(),
                },
                department.label.clone(),
                None,
            ));
        }
    }
    candidates
}

/// Translate Organization plan `?` markers to positional `$N` binds
/// (the `department_step_eligible`/`feature_availability_pg` precedent).
/// Plan SQL contains no literal `?` beyond its markers.
pub(crate) fn positional_sql(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

pub(crate) fn plan_args(values: &[Value]) -> Result<PgArguments, BusinessError> {
    let mut args = PgArguments::default();
    for value in values {
        match value {
            Value::String(text) => args.add(text.clone()),
            Value::Number(number) => {
                if let Some(int) = number.as_i64() {
                    args.add(int)
                } else if let Some(float) = number.as_f64() {
                    args.add(float)
                } else {
                    return Err(persistence());
                }
            }
            Value::Bool(flag) => args.add(*flag),
            Value::Null => args.add(None::<String>),
            other => args.add(other.to_string()),
        }
        .map_err(|_| persistence())?;
    }
    Ok(args)
}

/// Execute one registered Organization owner plan on the caller's Holding
/// connection. SQL text comes only from `owner_statement`; failures hide
/// SQL details behind the shared persistence blocker.
async fn planned_rows(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<Vec<sqlx::postgres::PgRow>, BusinessError> {
    let (sql, bound) = owner_statement(kind, values).map_err(|_| persistence())?;
    sqlx::query_with(
        sqlx::AssertSqlSafe(positional_sql(&sql)),
        plan_args(&bound)?,
    )
    .fetch_all(&mut *connection)
    .await
    .map_err(|_| persistence())
}

fn row_text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get::<String, _>(column).map_err(|_| persistence())
}

fn row_optional_text(
    row: &sqlx::postgres::PgRow,
    column: &str,
) -> Result<Option<String>, BusinessError> {
    row.try_get::<Option<String>, _>(column)
        .map_err(|_| persistence())
}

/// Published IAM role scopes per role for one Company (TS `iamRoles`
/// scopes projection, identity `SQL_IAM_ROLES_JSON` column set).
async fn role_scopes(
    connection: &mut PgConnection,
    company_id: &str,
    roles: &[String],
) -> Result<BTreeMap<String, Vec<String>>, BusinessError> {
    if roles.is_empty() {
        return Ok(BTreeMap::new());
    }
    let rows = sqlx::query(
        "SELECT r.id, v.scopes_json::text AS scopes_json FROM iam_roles r \
         JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id \
         AND v.revision=r.published_revision \
         WHERE r.company_id IN ('*',$1) AND r.id = ANY($2::text[]) AND r.status='active'",
    )
    .bind(company_id)
    .bind(roles)
    .fetch_all(&mut *connection)
    .await
    .map_err(|_| persistence())?;
    let mut scopes = BTreeMap::new();
    for row in &rows {
        let role = row_text(row, "id")?;
        let parsed: Value =
            serde_json::from_str(&row_text(row, "scopes_json")?).map_err(|_| persistence())?;
        let values = parsed
            .as_array()
            .ok_or_else(persistence)?
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        scopes.entry(role).or_insert(values);
    }
    Ok(scopes)
}

async fn choice_assignments(
    connection: &mut PgConnection,
    user_id: &str,
    now: i64,
) -> Result<Vec<LauncherChoiceAssignment>, BusinessError> {
    let rows = planned_rows(
        connection,
        "workspace_choice_assignments",
        &[json!(user_id), json!(now), json!(now)],
    )
    .await?;
    let mut wide = Vec::with_capacity(rows.len());
    for row in &rows {
        wide.push(LauncherChoiceAssignment {
            role: row_text(row, "role")?,
            company_id: row_text(row, "company_id")?,
            company_name: row_text(row, "company_name")?,
            scope_kind: row_text(row, "scope_kind")?,
            scope_node_id: row_optional_text(row, "scope_node_id")?,
        });
    }
    // TS `workspaceChoiceAssignments`: an assignment survives only when
    // its published role scopes include its scope kind.
    let mut companies: Vec<String> = wide.iter().map(|a| a.company_id.clone()).collect();
    companies.sort();
    companies.dedup();
    let mut kept = Vec::new();
    for company_id in &companies {
        let mut roles: Vec<String> = wide
            .iter()
            .filter(|a| &a.company_id == company_id)
            .map(|a| a.role.clone())
            .collect();
        roles.sort();
        roles.dedup();
        let scopes = role_scopes(connection, company_id, &roles).await?;
        for assignment in wide.iter().filter(|a| &a.company_id == company_id) {
            if scopes
                .get(&assignment.role)
                .is_some_and(|kinds| kinds.contains(&assignment.scope_kind))
            {
                kept.push(assignment.clone());
            }
        }
    }
    Ok(kept)
}

async fn choice_nodes(
    connection: &mut PgConnection,
    company_ids: &[String],
) -> Result<Vec<LauncherChoiceNode>, BusinessError> {
    if company_ids.is_empty() {
        return Ok(Vec::new());
    }
    let values: Vec<Value> = company_ids.iter().map(|id| json!(id)).collect();
    let rows = planned_rows(connection, "workspace_choice_nodes", &values).await?;
    let mut nodes = Vec::with_capacity(rows.len());
    for row in &rows {
        nodes.push(LauncherChoiceNode {
            id: row_text(row, "id")?,
            kind: row_text(row, "kind")?,
            slug: row_text(row, "slug")?,
            label: row_text(row, "display_name")?,
            company_id: row_text(row, "company_id")?,
            branch_id: row_optional_text(row, "branch_id")?,
            branch_slug: row_optional_text(row, "branch_slug")?,
        });
    }
    Ok(nodes)
}

fn session_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SESSION_INVALID",
        "Sign in again.",
    )
}

/// Real organization workspace-choices enumeration over the registered
/// Holding pools (TS `productWorkspaceChoices`): the caller's account
/// session verifies once on Control, Holding display names read from the
/// current bindings in the same Control unit, then each Holding pool
/// runs the assignment/role-scope/node reads above. Holdings sort by
/// label, then slug, as in TS `application().all(true)`.
pub struct HoldingSwitcherWorkspaceChoicesPort {
    control: DatabasePool,
    policy: Arc<AccountPolicy>,
    registry: Arc<ConfiguredHoldingRegistry>,
    clock: Arc<dyn Clock + Send + Sync>,
    pools: BTreeMap<String, DatabasePool>,
}

impl HoldingSwitcherWorkspaceChoicesPort {
    pub fn new(
        control: DatabasePool,
        policy: Arc<AccountPolicy>,
        registry: Arc<ConfiguredHoldingRegistry>,
        clock: Arc<dyn Clock + Send + Sync>,
        pools: BTreeMap<String, DatabasePool>,
    ) -> Self {
        Self {
            control,
            policy,
            registry,
            clock,
            pools,
        }
    }
}

impl SwitcherWorkspaceChoicesPort for HoldingSwitcherWorkspaceChoicesPort {
    fn workspace_choices<'a>(
        &'a self,
        headers: &'a HeaderMap,
    ) -> AccountSwitcherFuture<'a, Vec<LauncherWorkspaceCandidate>> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, headers)?;
            let audience = inbound.audience().clone();
            let proof = inbound.into_proof();
            let environment = self.policy.environment.clone();
            let registry = self.registry.clone();
            let slugs: Vec<String> = self.pools.keys().cloned().collect();
            let now = self.clock.now().get();
            let (user_id, labels) = PgUnitOfWork::new(self.control.clone())
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |c| {
                    let proof = proof.clone();
                    let audience = audience.clone();
                    let environment = environment.clone();
                    let registry = registry.clone();
                    let slugs = slugs.clone();
                    Box::pin(async move {
                        lock_holding_binding_sources(c).await?;
                        let session = verify_session_in_transaction(
                            c,
                            &proof,
                            &audience,
                            &environment,
                            now,
                            &registry,
                        )
                        .await?
                        .ok_or_else(|| PgTransactionError::Business(session_invalid()))?;
                        let mut labels = BTreeMap::new();
                        for slug in &slugs {
                            let entry = registry
                                .configured()
                                .find(|configured| &configured.slug == slug)
                                .cloned()
                                .ok_or_else(|| PgTransactionError::Business(persistence()))?;
                            let binding_audience =
                                registry.audience_for_holding(&entry.holding_id)?;
                            let binding = registry.read_current(c, &binding_audience).await?;
                            labels.insert(slug.clone(), binding.display_name(c).await?);
                        }
                        Ok((session.user.id.clone(), labels))
                    })
                })
                .await
                .map_err(transaction)?;
            let mut holdings: Vec<(String, String, Vec<LauncherWorkspaceCandidate>)> = Vec::new();
            for (slug, pool) in &self.pools {
                let label = labels.get(slug).cloned().ok_or_else(persistence)?;
                let slug_owned = slug.clone();
                let user_owned = user_id.clone();
                let label_owned = label.clone();
                let candidates = PgUnitOfWork::new(pool.clone())
                    .run::<_, BusinessError, _>(TransactionOptions::default(), move |c| {
                        let slug_owned = slug_owned.clone();
                        let user_owned = user_owned.clone();
                        let label = label_owned.clone();
                        Box::pin(async move {
                            let assignments = choice_assignments(c, &user_owned, now).await?;
                            let mut company_ids: Vec<String> =
                                assignments.iter().map(|a| a.company_id.clone()).collect();
                            company_ids.sort();
                            company_ids.dedup();
                            let nodes = choice_nodes(c, &company_ids).await?;
                            Ok(workspace_candidates(
                                &slug_owned,
                                &label,
                                &assignments,
                                &nodes,
                            ))
                        })
                    })
                    .await
                    .map_err(transaction)?;
                holdings.push((label, slug.clone(), candidates));
            }
            holdings.sort_by(|a, b| label_then_id(&a.0, &a.1, &b.0, &b.1));
            Ok(holdings
                .into_iter()
                .flat_map(|(_, _, candidates)| candidates)
                .collect())
        })
    }
}

impl PgSwitcherLauncherPorts {
    /// Composition-ready assembly over the registered Holding pools.
    ///
    /// Binds the real pool-backed choices port and real per-Holding
    /// admin origins from `policy`/`registry`. The purchase,
    /// module-access, readiness, startup-entry, admin-availability and
    /// product-catalogue legs stay with their owner crates (no reach
    /// from this crate, see module docs): composition passes those real
    /// implementations in as the `Arc<dyn …>` arguments. Entries must
    /// cover exactly the configured registry slugs, each once.
    #[allow(clippy::too_many_arguments)]
    pub fn for_holdings(
        entries: Vec<(String, DatabasePool)>,
        control: DatabasePool,
        policy: Arc<AccountPolicy>,
        registry: Arc<ConfiguredHoldingRegistry>,
        clock: Arc<dyn Clock + Send + Sync>,
        purchase: Arc<dyn SwitcherPurchaseFactsPort>,
        module_access: Arc<dyn SwitcherModuleAccessPort>,
        readiness: Arc<dyn SwitcherReadinessPort>,
        startup: Arc<dyn SwitcherStartupEntriesPort>,
        admin_availability: Arc<dyn SwitcherAdminAvailabilityPort>,
        products: Arc<dyn SwitcherLauncherProductsPort>,
        holding_addresses: bool,
    ) -> Result<Self, BusinessError> {
        policy.validate()?;
        let configured: BTreeSet<String> = registry
            .configured()
            .map(|entry| entry.slug.clone())
            .collect();
        let slugs: Vec<String> = entries.iter().map(|(slug, _)| slug.clone()).collect();
        validate_holding_entry_slugs(&slugs, &configured)?;
        let mut pools = BTreeMap::new();
        for (slug, pool) in entries {
            pools.insert(slug, pool);
        }
        let choices = Arc::new(HoldingSwitcherWorkspaceChoicesPort::new(
            control,
            policy.clone(),
            registry.clone(),
            clock,
            pools,
        ));
        Ok(Self {
            choices,
            purchase,
            module_access,
            readiness,
            startup,
            admin_availability,
            admin_origin: Arc::new(PolicySwitcherAdminOrigins::new(&policy, &registry)),
            products,
            holding_addresses,
        })
    }
}

/// One chosen landing before href construction (TS `roleLanding` plus its
/// resolved purchase purpose and the `dest` rule at `:190`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LauncherLandingDecision {
    pub landing: String,
    pub purpose: String,
    pub source_record: bool,
    /// True when the launch `next` destination is the landing itself
    /// (front-shell and financial/posting-prerequisite landings).
    pub dest_from_landing: bool,
}

fn purpose_rank(purpose: &str) -> Option<usize> {
    match purpose {
        "new-work" => Some(0),
        "settle-existing" => Some(1),
        "history" => Some(2),
        _ => None,
    }
}

fn ready(ready_modules: &BTreeSet<String>, module: &str) -> bool {
    ready_modules.contains(module)
}

fn version_ok(assignment: &LauncherAssignmentFacts) -> bool {
    assignment.version.is_some_and(|version| version > 0)
}

fn has(assignment: &LauncherAssignmentFacts, permission: &str) -> bool {
    assignment
        .permissions
        .iter()
        .any(|value| value == permission)
}

/// TS per-assignment landing selection (`product-launcher.ts:111-172`):
/// front-shell landing, office landing, then the startup/source-record
/// fallbacks in TS order. Presentation predicates stay with the startup
/// port (a present fact is the predicate).
pub fn choose_landing(
    definition: &LauncherProductDefinition,
    assignment: &LauncherAssignmentFacts,
    access: &LauncherAccessFacts,
    purchase: &LauncherPurchaseFacts,
    catalogue: &dyn SwitcherLauncherProductsPort,
) -> Option<LauncherLandingDecision> {
    let deferred = catalogue.deferred(&definition.id);
    let purchased = purchase
        .visible_products
        .iter()
        .any(|id| id == &definition.id);
    let mut ready_modules: Vec<String> = assignment
        .presentation_modules
        .iter()
        .filter(|module| ready(&access.ready_modules, module))
        .cloned()
        .collect();
    if definition.id == "apps" && ready(&access.ready_modules, "operations") {
        ready_modules.push("operations".to_owned());
    }
    let context = LauncherLandingContext {
        role: assignment.role.clone(),
        permissions: assignment.permissions.clone(),
        scope_kind: access.scope_kind.clone(),
        modules: assignment.modules.clone(),
        ready_modules,
        beta: assignment.beta,
        commercial_admission_deferred: deferred,
        capabilities: purchase.capabilities(),
    };
    let mut landing: Option<String> = None;
    let front_read = format!("{}.read", definition.id);
    if definition.shell_front
        && access.scope_kind != "department"
        && definition.modules.iter().any(|module| {
            assignment.modules.contains(module) && context.ready_modules.contains(module)
        })
        && has(assignment, &front_read)
    {
        landing = definition.landing.clone();
    } else if deferred || purchased {
        landing = catalogue.office_landing(definition, &context);
    }
    let startup = |kind: StartupEntryKind, dest_from_landing: bool| {
        assignment.startup.get(&kind).and_then(|fact| {
            catalogue
                .startup_landing(kind)
                .map(|path| LauncherLandingDecision {
                    landing: path,
                    purpose: fact.purchase_purpose.clone(),
                    source_record: true,
                    dest_from_landing,
                })
        })
    };
    let all_ready = |modules: &[&str]| modules.iter().all(|m| ready(&access.ready_modules, m));
    // Finance/people financial continuation (`:119-125`).
    if landing.is_none() && matches!(definition.id.as_str(), "finance" | "people") {
        let (kind, capability) = if definition.id == "finance" {
            (StartupEntryKind::PeopleFinancialExpense, "people.expenses")
        } else {
            (StartupEntryKind::PeopleFinancialPayroll, "people.payroll")
        };
        if purchase.purpose(capability).is_some()
            && version_ok(assignment)
            && all_ready(&["people_payroll", "finance"])
        {
            if let Some(decision) = startup(kind, true) {
                return finish(definition, purchase, catalogue, deferred, decision);
            }
        }
    }
    // Expense posting prerequisites for finance (`:126-129`).
    if landing.is_none()
        && definition.id == "finance"
        && purchase.has_capabilities(&["people.directory", "people.expenses"])
        && version_ok(assignment)
        && all_ready(&["people_payroll", "finance"])
    {
        if let Some(decision) = startup(StartupEntryKind::ExpensePostingPrerequisites, true) {
            return finish(definition, purchase, catalogue, deferred, decision);
        }
    }
    // Payroll posting prerequisites for people (`:130-133`).
    if landing.is_none()
        && definition.id == "people"
        && purchase.has_capabilities(&["people.directory", "people.payroll"])
        && version_ok(assignment)
        && all_ready(&["people_payroll", "finance"])
    {
        if let Some(decision) = startup(StartupEntryKind::PayrollPostingPrerequisites, true) {
            return finish(definition, purchase, catalogue, deferred, decision);
        }
    }
    // Worker startup source records (`:134-149`).
    let worker: Option<(StartupEntryKind, &[&str])> = match definition.id.as_str() {
        "learn" => Some((
            StartupEntryKind::LearningWorkerStartup,
            &["learning", "people_payroll"],
        )),
        "projects" => Some((
            StartupEntryKind::ProjectWorkerStartup,
            &["projects", "people_payroll"],
        )),
        "assets" => Some((StartupEntryKind::AssetsFinancial, &["assets", "finance"])),
        "pos" => Some((
            StartupEntryKind::PosStartup,
            &["pos", "inventory", "finance"],
        )),
        _ => None,
    };
    if landing.is_none() {
        if let Some((kind, modules)) = worker {
            if version_ok(assignment) && all_ready(modules) {
                if let Some(decision) = startup(kind, definition.shell_front) {
                    return finish(definition, purchase, catalogue, deferred, decision);
                }
            }
        }
    }
    // Manufacturing initial stock count (`:150-156`): a stock landing
    // without its source record yields no choice for this assignment.
    if definition.id == "manufacturing" {
        let stock_landing =
            catalogue.startup_landing(StartupEntryKind::ManufacturingInitialPhysicalStockCount);
        if landing.is_none() || landing == stock_landing {
            let eligible = access.scope_kind != "department"
                && has(assignment, "inventory.read")
                && has(assignment, "inventory.prepare")
                && version_ok(assignment)
                && all_ready(&["manufacturing", "inventory", "finance"]);
            if eligible {
                if let Some(decision) = startup(
                    StartupEntryKind::ManufacturingInitialPhysicalStockCount,
                    false,
                ) {
                    return finish(definition, purchase, catalogue, deferred, decision);
                }
            }
            if landing == stock_landing && stock_landing.is_some() {
                return None;
            }
        }
    }
    // Manufacturing posting setup (`:157-162`): any failed gate or a
    // missing source record yields no choice for this assignment.
    if definition.id == "manufacturing" {
        let setup_landing = catalogue.startup_landing(StartupEntryKind::ManufacturingPostingSetup);
        if landing.is_none() || landing == setup_landing {
            let eligible = !assignment.beta
                && access.scope_kind == "holding"
                && has(assignment, "finance.read")
                && (has(assignment, "finance.write") || has(assignment, "finance.approve"))
                && version_ok(assignment)
                && all_ready(&["manufacturing", "inventory", "finance"]);
            if !eligible {
                return None;
            }
            match startup(StartupEntryKind::ManufacturingPostingSetup, false) {
                Some(decision) => {
                    return finish(definition, purchase, catalogue, deferred, decision);
                }
                None => return None,
            }
        }
    }
    // Sales initial stock count (`:163-166`).
    if landing.is_none()
        && definition.id == "sales"
        && access.scope_kind != "department"
        && has(assignment, "inventory.read")
        && has(assignment, "inventory.prepare")
        && all_ready(&["inventory", "sales", "finance"])
    {
        if let Some(decision) = startup(StartupEntryKind::InitialPhysicalStockCount, false) {
            return finish(definition, purchase, catalogue, deferred, decision);
        }
    }
    let landing = landing?;
    let decision = LauncherLandingDecision {
        landing,
        purpose: String::new(),
        source_record: false,
        dest_from_landing: definition.shell_front,
    };
    finish(definition, purchase, catalogue, deferred, decision)
}

/// TS purpose resolution (`:167-169`): a startup fact keeps its own
/// purpose; otherwise the entry capability purpose, with deferred
/// admission resolving to `new-work`. Unknown purposes fail closed.
fn finish(
    definition: &LauncherProductDefinition,
    purchase: &LauncherPurchaseFacts,
    catalogue: &dyn SwitcherLauncherProductsPort,
    deferred: bool,
    mut decision: LauncherLandingDecision,
) -> Option<LauncherLandingDecision> {
    if decision.source_record {
        return purpose_rank(&decision.purpose).map(|_| decision);
    }
    let capability = catalogue.entry_capability(&definition.id, &decision.landing)?;
    decision.purpose = if deferred {
        "new-work".to_owned()
    } else {
        purchase.purpose(&capability)?.to_owned()
    };
    purpose_rank(&decision.purpose).map(|_| decision)
}

fn front_location(scope: &HoldingWorkspaceScope) -> String {
    match scope {
        HoldingWorkspaceScope::Holding { .. } => "holding".to_owned(),
        HoldingWorkspaceScope::Branch { branch_slug, .. } => {
            format!("branches/{}", component_encode(branch_slug))
        }
        HoldingWorkspaceScope::Department {
            branch_slug,
            department_slug,
            ..
        } => {
            let branch = branch_slug
                .as_ref()
                .map(|slug| format!("branches/{}/", component_encode(slug)))
                .unwrap_or_default();
            format!("{branch}departments/{}", component_encode(department_slug))
        }
    }
}

/// TS per-candidate product enumeration (`product-launcher.ts:96-200`):
/// origin and purchase/deferred/expense gates, best landing per product
/// by purpose priority, then launch href construction.
pub fn product_choices_for_candidate(
    candidate: &LauncherWorkspaceCandidate,
    access: &LauncherAccessFacts,
    purchase: &LauncherPurchaseFacts,
    catalogue: &dyn SwitcherLauncherProductsPort,
    origin_for: &dyn Fn(&str) -> Option<String>,
    holding_addresses: bool,
    company_slug: Option<&str>,
) -> Vec<ProductLaunchChoice> {
    let products = catalogue.products();
    let any_deferred = products.iter().any(|def| catalogue.deferred(&def.id));
    if purchase.visible_products.is_empty() && !any_deferred {
        return Vec::new();
    }
    let mut choices = Vec::new();
    for definition in &products {
        let deferred = catalogue.deferred(&definition.id);
        let expense_included =
            definition.id == "finance" && purchase.purpose("people.expenses").is_some();
        if !deferred
            && !purchase
                .visible_products
                .iter()
                .any(|id| id == &definition.id)
            && !expense_included
        {
            continue;
        }
        let Some(origin) = origin_for(&definition.id) else {
            continue;
        };
        let mut best: Option<LauncherLandingDecision> = None;
        for assignment in &access.assignments {
            let Some(decision) =
                choose_landing(definition, assignment, access, purchase, catalogue)
            else {
                continue;
            };
            let better = match &best {
                None => true,
                Some(current) => purpose_rank(&decision.purpose) < purpose_rank(&current.purpose),
            };
            if better {
                let rank = purpose_rank(&decision.purpose);
                best = Some(decision);
                if rank == Some(0) {
                    break;
                }
            }
        }
        let Some(decision) = best else {
            continue;
        };
        let front_default = definition.shell_front
            && definition.landing.as_deref() == Some(decision.landing.as_str());
        let (href, product_label) = if front_default {
            let Some(slug) = company_slug else {
                continue;
            };
            let target = format!(
                "/{}/{}/{}/",
                component_encode(candidate.scope.holding_slug()),
                component_encode(slug),
                front_location(&candidate.scope)
            );
            let href = if holding_addresses && matches!(definition.id.as_str(), "pos" | "pms") {
                catalogue
                    .holding_front_url(&target, &definition.id)
                    .unwrap_or_else(|| format!("{origin}/sso/start?next={}", form_encode(&target)))
            } else {
                format!("{origin}/sso/start?next={}", form_encode(&target))
            };
            (href, definition.label.clone())
        } else {
            let destination = if decision.dest_from_landing {
                decision.landing.clone()
            } else {
                definition.landing.clone().unwrap_or_default()
            };
            let mut query = format!("companyId={}", form_encode(&candidate.company_id));
            if holding_addresses {
                query.push_str(&format!("&app={}", form_encode(&definition.id)));
            }
            let next = format!("{}/{destination}", workspace_base(&candidate.scope));
            query.push_str(&format!("&next={}", form_encode(&next)));
            let launch = format!("/launch?{query}");
            let href = if holding_addresses {
                format!("{origin}{launch}")
            } else {
                format!("{origin}/sso/start?next={}", form_encode(&launch))
            };
            (href, definition.label.clone())
        };
        choices.push(ProductLaunchChoice {
            holding: candidate.holding_label.clone(),
            company: candidate.company_label.clone(),
            workspace: candidate.workspace_label.clone(),
            branch: candidate.branch_label.clone(),
            scope: candidate.scope.clone(),
            company_id: candidate.company_id.clone(),
            product_id: definition.id.clone(),
            product_label,
            shell_front: definition.shell_front,
            purchase_purpose: decision.purpose.clone(),
            source_record: decision.source_record,
            href,
        });
    }
    choices
}

/// TS admin enumeration (`admin-launcher.ts`): company administration for
/// every candidate, ERPX management only at the erpx Holding scope.
pub fn admin_choices_for_candidate(
    candidate: &LauncherWorkspaceCandidate,
    company_available: bool,
    management_available: bool,
    origin: Option<&str>,
) -> Vec<AdminLaunchChoice> {
    let Some(origin) = origin else {
        return Vec::new();
    };
    let mut choices = Vec::new();
    for (management, available) in [(false, company_available), (true, management_available)] {
        if !available {
            continue;
        }
        let suffix = if management {
            "erpx-management"
        } else {
            "administration"
        };
        if management
            && !(candidate.scope.holding_slug() == "erpx"
                && matches!(candidate.scope, HoldingWorkspaceScope::Holding { .. }))
        {
            continue;
        }
        let target = format!("{}/{}", workspace_base(&candidate.scope), suffix);
        let Some(input) = admin_workspace_target(Some(&candidate.company_id), Some(&target)) else {
            continue;
        };
        let launch = format!(
            "/admin/launch?companyId={}&next={}",
            form_encode(&input.company_id),
            form_encode(&input.target)
        );
        choices.push(AdminLaunchChoice {
            holding: candidate.holding_label.clone(),
            company: candidate.company_label.clone(),
            workspace: candidate.workspace_label.clone(),
            scope: candidate.scope.clone(),
            company_id: candidate.company_id.clone(),
            management,
            href: format!("{origin}/sso/start?next={}", form_encode(&launch)),
        });
    }
    choices
}

/// Read-only source locks for one launcher unit: the identity role
/// capture only (no preference or audit writes happen here).
#[derive(Clone)]
struct LauncherRoleSources;

impl HoldingWorkSourcePreparation for LauncherRoleSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { lock_account_work_roles(c, true).await })
    }
}

/// Facts resolved inside one Holding unit for one candidate.
struct CandidateUnitFacts {
    access: LauncherAccessFacts,
    purchase: LauncherPurchaseFacts,
    company_slug: String,
    admin_company: bool,
    admin_management: bool,
}

const NAMED_READY_MODULES: &[&str] = &[
    "operations",
    "people_payroll",
    "finance",
    "learning",
    "projects",
    "assets",
    "pos",
    "inventory",
    "manufacturing",
    "sales",
];

fn candidate_matches_choices(
    candidate: &LauncherWorkspaceCandidate,
    choices: &[erpx_identity_access_server::public::account_work_roles::AccountWorkspaceChoice],
) -> bool {
    let (branch_slug, department_slug) = scope_slugs(&candidate.scope);
    choices.iter().any(|choice| match choice.kind {
        "holding" => {
            branch_slug.is_none()
                && department_slug.is_none()
                && matches!(candidate.scope, HoldingWorkspaceScope::Holding { .. })
        }
        "branch" => {
            department_slug.is_none() && branch_slug.is_some() && choice.branch_slug == branch_slug
        }
        "department" => {
            department_slug.is_some()
                && choice.department_slug == department_slug
                && choice.branch_slug == branch_slug
        }
        _ => false,
    })
}

/// Bounded permission probe set for the identity-SQL fallback when the
/// module-access port supplies no permission map (TS checks these names).
fn probe_permissions(products: &[LauncherProductDefinition]) -> Vec<String> {
    let mut set: Vec<String> = vec![
        "inventory.read".into(),
        "inventory.prepare".into(),
        "finance.read".into(),
        "finance.write".into(),
        "finance.approve".into(),
        "records.read".into(),
    ];
    for definition in products {
        set.push(format!("{}.read", definition.id));
    }
    set.sort();
    set.dedup();
    set
}

/// PostgreSQL launcher enumeration over the registered Holding
/// inspectors. Composition-ready: `PgAccountSwitcherPorts` owns one per
/// instance through its nested [`PgSwitcherLauncherPorts`] bundle.
pub struct PgSwitcherLauncher {
    policy: Arc<AccountPolicy>,
    holdings: BTreeMap<String, Arc<HoldingWorkContextInspector>>,
    clock: Arc<dyn Clock + Send + Sync>,
    origins: Arc<dyn SwitcherOriginPort>,
    ports: PgSwitcherLauncherPorts,
}

impl PgSwitcherLauncher {
    pub fn new(
        policy: Arc<AccountPolicy>,
        holdings: BTreeMap<String, Arc<HoldingWorkContextInspector>>,
        clock: Arc<dyn Clock + Send + Sync>,
        origins: Arc<dyn SwitcherOriginPort>,
        ports: PgSwitcherLauncherPorts,
    ) -> Self {
        Self {
            policy,
            holdings,
            clock,
            origins,
            ports,
        }
    }

    async fn candidate_facts(
        &self,
        candidate: &LauncherWorkspaceCandidate,
        headers: &HeaderMap,
    ) -> Result<Option<CandidateUnitFacts>, BusinessError> {
        let inspector = match self.holdings.get(candidate.scope.holding_slug()) {
            Some(inspector) => inspector.clone(),
            None => return Ok(None),
        };
        let company_id =
            CompanyId::new(candidate.company_id.clone()).map_err(|_| invalid_workspace())?;
        let (branch_slug, department_slug) = scope_slugs(&candidate.scope);
        let request = HoldingWorkspaceRequest {
            company_id,
            branch_slug,
            department_slug,
            expected: None,
            mutation: false,
        };
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(invalid_workspace());
        }
        let host = inbound.host().to_owned();
        let proof = inbound.into_proof();
        let clock = self.clock.clone();
        let ports = self.ports.clone();
        let catalogue_products = ports.products.products();
        let candidate_scope = candidate.scope.clone();
        let company_key = candidate.company_id.clone();
        let outcome = inspector
            .with_account_work(
                &host,
                proof,
                request,
                LauncherRoleSources,
                move |c, scope| {
                    let clock = clock.clone();
                    let ports = ports.clone();
                    let catalogue_products = catalogue_products.clone();
                    let candidate_scope = candidate_scope.clone();
                    let company_key = company_key.clone();
                    Box::pin(async move {
                        let mut purchase_cache: HashMap<(String, String), LauncherPurchaseFacts> =
                            HashMap::new();
                        let mut ready_cache: HashMap<(String, String, String), bool> =
                            HashMap::new();
                        let now = clock.now().get();
                        let facts = read_account_work_roles(c, scope, now, true).await?;
                        facts.require_current(c, scope, now).await?;
                        let choices = facts.workspace_choices(c, scope, now).await?;
                        if !candidate_matches_choices(
                            &LauncherWorkspaceCandidate {
                                holding_label: String::new(),
                                company_label: String::new(),
                                company_id: company_key.clone(),
                                workspace_label: String::new(),
                                branch_label: None,
                                scope: candidate_scope.clone(),
                            },
                            &choices,
                        ) {
                            return Ok(None);
                        }
                        let holding_id = scope.request().holding_id.as_str().to_owned();
                        let purchase_key = (holding_id.clone(), company_key.clone());
                        let purchase = match purchase_cache.get(&purchase_key) {
                            Some(facts) => facts.clone(),
                            None => {
                                let facts = ports
                                    .purchase
                                    .purchase_facts(c, &holding_id, &company_key, now)
                                    .await?;
                                purchase_cache.insert(purchase_key, facts.clone());
                                facts
                            }
                        };
                        let probe_set = probe_permissions(&catalogue_products);
                        let probe_refs: Vec<&str> = probe_set.iter().map(String::as_str).collect();
                        let mut assignments = Vec::new();
                        let mut ready_modules: BTreeSet<String> = BTreeSet::new();
                        for choice in facts.eligible() {
                            let assignment = choice.assignment();
                            let reference = LauncherAssignmentRef {
                                id: assignment.id.as_str().to_owned(),
                                role: assignment.role.clone(),
                                version: assignment.version,
                                modules: assignment.modules.clone(),
                                scope_kind: match assignment.scope_kind {
                                    erpx_identity_access_server::public::work_context::WorkScopeKind::Holding => "holding",
                                    erpx_identity_access_server::public::work_context::WorkScopeKind::Branch => "branch",
                                    erpx_identity_access_server::public::work_context::WorkScopeKind::Department => "department",
                                }
                                .to_owned(),
                            };
                            let session_user = scope.request().user_id.as_str().to_owned();
                            let session_id = scope.request().session_id.as_str().to_owned();
                            let module_access = ports
                                .module_access
                                .module_access(
                                    c,
                                    &holding_id,
                                    &company_key,
                                    &reference,
                                    &session_user,
                                    Some(&session_id),
                                    now,
                                )
                                .await?;
                            let (presentation_modules, permissions, beta) = match &module_access {
                                Some(access) => {
                                    let Some(permissions) = &access.permissions else {
                                        continue;
                                    };
                                    (
                                        access.presentation_modules.clone(),
                                        permissions.clone(),
                                        access.beta,
                                    )
                                }
                                None => {
                                    let probed = facts
                                        .eligible_role_permissions(
                                            c,
                                            &assignment.id,
                                            assignment.version,
                                            &probe_refs,
                                        )
                                        .await?;
                                    let Some(flags) = probed else { continue };
                                    let permissions = probe_set
                                        .iter()
                                        .zip(flags.iter())
                                        .filter(|(_, allowed)| **allowed)
                                        .map(|(name, _)| name.clone())
                                        .collect();
                                    (Vec::new(), permissions, false)
                                }
                            };
                            let mut modules_to_probe: Vec<String> = presentation_modules.clone();
                            modules_to_probe
                                .extend(NAMED_READY_MODULES.iter().map(|m| m.to_string()));
                            for module in &modules_to_probe {
                                let key = (holding_id.clone(), company_key.clone(), module.clone());
                                let is_ready = match ready_cache.get(&key) {
                                    Some(value) => *value,
                                    None => {
                                        let value = ports
                                            .readiness
                                            .module_ready(c, &holding_id, &company_key, module, now)
                                            .await?;
                                        ready_cache.insert(key, value);
                                        value
                                    }
                                };
                                if is_ready {
                                    ready_modules.insert(module.clone());
                                }
                            }
                            let startup_scope = LauncherStartupScope {
                                scope_kind: scope_kind(&candidate_scope).to_owned(),
                                branch_id: facts
                                    .workspace()
                                    .branch_id
                                    .as_ref()
                                    .map(|id| id.as_str().to_owned()),
                                department_id: facts
                                    .workspace()
                                    .department_id
                                    .as_ref()
                                    .map(|id| id.as_str().to_owned()),
                                user_id: session_user,
                                session_id: Some(session_id),
                            };
                            let mut startup = BTreeMap::new();
                            for kind in STARTUP_ENTRY_KINDS {
                                if let Some(fact) = ports
                                    .startup
                                    .startup_entry(
                                        c,
                                        &holding_id,
                                        &company_key,
                                        kind,
                                        &reference,
                                        &startup_scope,
                                        now,
                                    )
                                    .await?
                                {
                                    startup.insert(kind, fact);
                                }
                            }
                            assignments.push(LauncherAssignmentFacts {
                                id: reference.id.clone(),
                                role: reference.role.clone(),
                                version: Some(reference.version),
                                modules: reference.modules.clone(),
                                presentation_modules,
                                permissions,
                                beta,
                                startup,
                            });
                        }
                        let base = workspace_base(&candidate_scope);
                        let admin_target = |suffix: &str| {
                            admin_workspace_target(
                                Some(&company_key),
                                Some(&format!("{base}/{suffix}")),
                            )
                        };
                        let admin_context = LauncherAdminContext {
                            user_id: scope.request().user_id.as_str().to_owned(),
                            session_id: Some(scope.request().session_id.as_str().to_owned()),
                            assignments: facts
                                .eligible()
                                .map(|choice| {
                                    let a = choice.assignment();
                                    LauncherAssignmentRef {
                                        id: a.id.as_str().to_owned(),
                                        role: a.role.clone(),
                                        version: a.version,
                                        modules: a.modules.clone(),
                                        scope_kind: match a.scope_kind {
                                            erpx_identity_access_server::public::work_context::WorkScopeKind::Holding => "holding",
                                            erpx_identity_access_server::public::work_context::WorkScopeKind::Branch => "branch",
                                            erpx_identity_access_server::public::work_context::WorkScopeKind::Department => "department",
                                        }
                                        .to_owned(),
                                    }
                                })
                                .collect(),
                            scope_kind: scope_kind(&candidate_scope).to_owned(),
                            branch_id: facts
                                .workspace()
                                .branch_id
                                .as_ref()
                                .map(|id| id.as_str().to_owned()),
                            department_id: facts
                                .workspace()
                                .department_id
                                .as_ref()
                                .map(|id| id.as_str().to_owned()),
                        };
                        let mut admin_company = false;
                        let mut admin_management = false;
                        if let Some(target) = admin_target("administration") {
                            admin_company = ports
                                .admin_availability
                                .admin_available(c, &holding_id, &target, &admin_context, now)
                                .await?;
                        }
                        if let Some(target) = admin_target("erpx-management") {
                            admin_management = ports
                                .admin_availability
                                .admin_available(c, &holding_id, &target, &admin_context, now)
                                .await?;
                        }
                        Ok(Some(CandidateUnitFacts {
                            access: LauncherAccessFacts {
                                holding_id,
                                scope_kind: scope_kind(&candidate_scope).to_owned(),
                                assignments,
                                ready_modules,
                            },
                            purchase,
                            company_slug: facts.company_slug().to_owned(),
                            admin_company,
                            admin_management,
                        }))
                    })
                },
            )
            .await;
        match outcome {
            Ok(facts) => Ok(facts),
            Err(error) => {
                let business = transaction(error);
                if is_denied(&business) {
                    Ok(None)
                } else {
                    Err(business)
                }
            }
        }
    }
}

impl SwitcherLauncherPort for PgSwitcherLauncher {
    fn launch_choices<'a>(
        &'a self,
        headers: &'a HeaderMap,
    ) -> AccountSwitcherFuture<'a, (Vec<ProductLaunchChoice>, Vec<AdminLaunchChoice>)> {
        Box::pin(async move {
            let candidates = self.ports.choices.workspace_choices(headers).await?;
            let catalogue = self.ports.products.clone();
            let mut products = Vec::new();
            let mut admins = Vec::new();
            for candidate in &candidates {
                let Some(facts) = self.candidate_facts(candidate, headers).await? else {
                    continue;
                };
                let origins = self.origins.clone();
                products.extend(product_choices_for_candidate(
                    candidate,
                    &facts.access,
                    &facts.purchase,
                    catalogue.as_ref(),
                    &|product_id| origins.product_origin(product_id),
                    self.ports.holding_addresses,
                    Some(&facts.company_slug),
                ));
                let admin_origin = self
                    .ports
                    .admin_origin
                    .admin_origin(candidate.scope.holding_slug());
                admins.extend(admin_choices_for_candidate(
                    candidate,
                    facts.admin_company,
                    facts.admin_management,
                    admin_origin.as_deref(),
                ));
            }
            Ok((products, admins))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::account_switcher::launch_target;
    use erpx_platform_shared_server::public::TimestampMillis;

    struct FixedClock(i64);
    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(self.0)
        }
    }

    struct FakeOrigins;
    impl SwitcherOriginPort for FakeOrigins {
        fn product_origin(&self, product_id: &str) -> Option<String> {
            match product_id {
                "sales" => Some("https://sales.test".into()),
                "pos" => Some("https://pos.test".into()),
                "finance" => Some("https://finance.test".into()),
                _ => None,
            }
        }
    }

    #[derive(Default)]
    struct FakeCatalogue {
        defs: Vec<LauncherProductDefinition>,
        deferred: Vec<String>,
        office: BTreeMap<String, String>,
        capabilities: BTreeMap<(String, String), String>,
        startup_landings: BTreeMap<StartupEntryKind, String>,
    }

    impl SwitcherLauncherProductsPort for FakeCatalogue {
        fn products(&self) -> Vec<LauncherProductDefinition> {
            self.defs.clone()
        }
        fn deferred(&self, product_id: &str) -> bool {
            self.deferred.iter().any(|id| id == product_id)
        }
        fn office_landing(
            &self,
            definition: &LauncherProductDefinition,
            context: &LauncherLandingContext,
        ) -> Option<String> {
            self.office
                .get(&format!("{}:{}", definition.id, context.role))
                .cloned()
                .or_else(|| self.office.get(&definition.id).cloned())
        }
        fn startup_landing(&self, kind: StartupEntryKind) -> Option<String> {
            self.startup_landings.get(&kind).cloned()
        }
        fn entry_capability(&self, product_id: &str, landing: &str) -> Option<String> {
            self.capabilities
                .get(&(product_id.to_owned(), landing.to_owned()))
                .cloned()
        }
    }

    fn definition(
        id: &str,
        shell_front: bool,
        landing: &str,
        modules: &[&str],
    ) -> LauncherProductDefinition {
        LauncherProductDefinition {
            id: id.into(),
            label: id.to_owned(),
            shell_front,
            landing: Some(landing.into()),
            modules: modules.iter().map(|m| m.to_string()).collect(),
        }
    }

    fn assignment(role: &str) -> LauncherAssignmentFacts {
        LauncherAssignmentFacts {
            id: format!("a-{role}"),
            role: role.into(),
            version: Some(2),
            modules: vec![
                "sales".into(),
                "pos".into(),
                "people_payroll".into(),
                "finance".into(),
            ],
            presentation_modules: vec!["sales".into(), "pos".into()],
            permissions: vec![
                "sales.read".into(),
                "pos.read".into(),
                "inventory.read".into(),
                "inventory.prepare".into(),
                "finance.read".into(),
                "finance.write".into(),
            ],
            beta: false,
            startup: BTreeMap::new(),
        }
    }

    fn access(assignments: Vec<LauncherAssignmentFacts>) -> LauncherAccessFacts {
        LauncherAccessFacts {
            holding_id: "h1".into(),
            scope_kind: "holding".into(),
            assignments,
            ready_modules: [
                "sales",
                "pos",
                "people_payroll",
                "finance",
                "manufacturing",
                "inventory",
            ]
            .iter()
            .map(|m| m.to_string())
            .collect(),
        }
    }

    fn candidate(slug: &str) -> LauncherWorkspaceCandidate {
        LauncherWorkspaceCandidate {
            holding_label: "Acme".into(),
            company_label: "Acme Co".into(),
            company_id: "c1".into(),
            workspace_label: "Acme Co".into(),
            branch_label: None,
            scope: HoldingWorkspaceScope::Holding {
                holding_slug: slug.into(),
            },
        }
    }

    fn purchase(products: &[&str], purposes: &[(&str, &str)]) -> LauncherPurchaseFacts {
        LauncherPurchaseFacts {
            visible_products: products.iter().map(|p| p.to_string()).collect(),
            capability_purposes: purposes
                .iter()
                .map(|(c, p)| (c.to_string(), p.to_string()))
                .collect(),
        }
    }

    fn sales_catalogue() -> FakeCatalogue {
        let mut catalogue = FakeCatalogue {
            defs: vec![definition("sales", false, "sales/orders", &["sales"])],
            ..Default::default()
        };
        catalogue
            .office
            .insert("sales".into(), "sales/orders".into());
        catalogue.capabilities.insert(
            ("sales".into(), "sales/orders".into()),
            "sales.orders".into(),
        );
        catalogue
    }

    fn policy() -> Arc<AccountPolicy> {
        Arc::new(AccountPolicy {
            account_origin: "https://account.test".into(),
            account_host: "account.test".into(),
            environment: "test".into(),
            require_email_verification: false,
            holdings: Vec::new(),
            products: Vec::new(),
        })
    }

    fn launcher(ports: PgSwitcherLauncherPorts) -> PgSwitcherLauncher {
        PgSwitcherLauncher::new(
            policy(),
            BTreeMap::new(),
            Arc::new(FixedClock(100)),
            Arc::new(FakeOrigins),
            ports,
        )
    }

    struct StaticChoices(Vec<LauncherWorkspaceCandidate>);
    impl SwitcherWorkspaceChoicesPort for StaticChoices {
        fn workspace_choices<'a>(
            &'a self,
            _headers: &'a HeaderMap,
        ) -> AccountSwitcherFuture<'a, Vec<LauncherWorkspaceCandidate>> {
            let values = self.0.clone();
            Box::pin(async move { Ok(values) })
        }
    }

    struct ErrChoices;
    impl SwitcherWorkspaceChoicesPort for ErrChoices {
        fn workspace_choices<'a>(
            &'a self,
            _headers: &'a HeaderMap,
        ) -> AccountSwitcherFuture<'a, Vec<LauncherWorkspaceCandidate>> {
            Box::pin(async move {
                Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "CUSTOM_CHOICES_DOWN",
                    "Down.",
                ))
            })
        }
    }

    #[tokio::test]
    async fn fail_closed_default_choices_blocker_is_exact() {
        let headers = HeaderMap::new();
        let error = launcher(PgSwitcherLauncherPorts::fail_closed())
            .launch_choices(&headers)
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "ACCOUNT_SWITCHER_WORKSPACE_CHOICES_UNAVAILABLE");
        let direct = UnavailableSwitcherWorkspaceChoicesPort
            .workspace_choices(&headers)
            .await
            .unwrap_err();
        assert_eq!(direct.code, error.code);
    }

    #[tokio::test]
    async fn choices_error_propagates_and_unregistered_holding_skips() {
        let headers = HeaderMap::new();
        let mut ports = PgSwitcherLauncherPorts::fail_closed();
        ports.choices = Arc::new(StaticChoices(vec![candidate("ghost")]));
        let (products, admins) = launcher(ports).launch_choices(&headers).await.unwrap();
        assert!(products.is_empty());
        assert!(admins.is_empty());

        let mut ports = PgSwitcherLauncherPorts::fail_closed();
        ports.choices = Arc::new(ErrChoices);
        let error = launcher(ports).launch_choices(&headers).await.unwrap_err();
        assert_eq!(error.code, "CUSTOM_CHOICES_DOWN");
    }

    #[test]
    fn purchased_office_product_builds_launch_href() {
        let catalogue = sales_catalogue();
        let choices = product_choices_for_candidate(
            &candidate("acme"),
            &access(vec![assignment("lead")]),
            &purchase(&["sales"], &[("sales.orders", "history")]),
            &catalogue,
            &|id| FakeOrigins.product_origin(id),
            false,
            Some("acme-co"),
        );
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].product_id, "sales");
        assert_eq!(
            launch_target(&choices[0].href),
            "/holdings/acme/sales/orders"
        );
        assert!(
            choices[0]
                .href
                .starts_with("https://sales.test/sso/start?next=")
        );
    }

    #[test]
    fn unpurchased_product_skips_but_deferred_admits_new_work() {
        let catalogue = sales_catalogue();
        let access = access(vec![assignment("lead")]);
        let none = product_choices_for_candidate(
            &candidate("acme"),
            &access,
            &purchase(&[], &[("sales.orders", "history")]),
            &catalogue,
            &|id| FakeOrigins.product_origin(id),
            false,
            Some("acme-co"),
        );
        assert!(none.is_empty());

        let mut deferred = sales_catalogue();
        deferred.deferred = vec!["sales".into()];
        let admitted = product_choices_for_candidate(
            &candidate("acme"),
            &access,
            &purchase(&[], &[]),
            &deferred,
            &|id| FakeOrigins.product_origin(id),
            false,
            Some("acme-co"),
        );
        assert_eq!(admitted.len(), 1);
    }

    #[test]
    fn front_shell_product_needs_company_slug() {
        let mut catalogue = FakeCatalogue {
            defs: vec![definition("pos", true, "pos/home", &["pos"])],
            ..Default::default()
        };
        catalogue
            .capabilities
            .insert(("pos".into(), "pos/home".into()), "pos.read".into());
        let access = access(vec![assignment("cashier")]);
        let facts = purchase(&["pos"], &[("pos.read", "history")]);
        let with_slug = product_choices_for_candidate(
            &candidate("acme"),
            &access,
            &facts,
            &catalogue,
            &|id| FakeOrigins.product_origin(id),
            false,
            Some("acme-co"),
        );
        assert_eq!(with_slug.len(), 1);
        assert_eq!(launch_target(&with_slug[0].href), "/acme/acme-co/holding/");
        let without_slug = product_choices_for_candidate(
            &candidate("acme"),
            &access,
            &facts,
            &catalogue,
            &|id| FakeOrigins.product_origin(id),
            false,
            None,
        );
        assert!(without_slug.is_empty());
    }

    #[test]
    fn best_purpose_wins_across_assignments() {
        let mut catalogue = sales_catalogue();
        catalogue
            .office
            .insert("sales:rep".into(), "sales/quotes".into());
        catalogue.capabilities.insert(
            ("sales".into(), "sales/quotes".into()),
            "sales.quotes".into(),
        );
        let facts = purchase(
            &["sales"],
            &[("sales.orders", "history"), ("sales.quotes", "new-work")],
        );
        let definitions = catalogue.products();
        let both = access(vec![assignment("lead"), assignment("rep")]);
        let lead = choose_landing(
            &definitions[0],
            &both.assignments[0],
            &both,
            &facts,
            &catalogue,
        )
        .unwrap();
        assert_eq!(lead.purpose, "history");
        let rep = choose_landing(
            &definitions[0],
            &both.assignments[1],
            &both,
            &facts,
            &catalogue,
        )
        .unwrap();
        assert_eq!(rep.purpose, "new-work");
        assert_eq!(rep.landing, "sales/quotes");
        let choices = product_choices_for_candidate(
            &candidate("acme"),
            &both,
            &facts,
            &catalogue,
            &|id| FakeOrigins.product_origin(id),
            false,
            Some("acme-co"),
        );
        assert_eq!(choices.len(), 1);
        assert_eq!(
            launch_target(&choices[0].href),
            "/holdings/acme/sales/orders"
        );
    }

    fn finance_setup() -> (FakeCatalogue, LauncherAssignmentFacts, LauncherAccessFacts) {
        let mut catalogue = FakeCatalogue {
            defs: vec![definition("finance", false, "finance/home", &["finance"])],
            ..Default::default()
        };
        catalogue.startup_landings.insert(
            StartupEntryKind::PeopleFinancialExpense,
            "finance/expenses".into(),
        );
        let mut facts = assignment("clerk");
        facts.startup.insert(
            StartupEntryKind::PeopleFinancialExpense,
            LauncherStartupFact {
                purchase_purpose: "history".into(),
            },
        );
        (catalogue, facts.clone(), access(vec![facts]))
    }

    #[test]
    fn expense_startup_landing_gates_on_capability_version_and_readiness() {
        let (catalogue, facts, access) = finance_setup();
        let definition = catalogue.defs[0].clone();
        let bought = purchase(&["people"], &[("people.expenses", "history")]);
        let decision = choose_landing(&definition, &facts, &access, &bought, &catalogue).unwrap();
        assert_eq!(decision.landing, "finance/expenses");
        assert!(decision.source_record);
        assert!(decision.dest_from_landing);

        let mut stale = facts.clone();
        stale.version = Some(0);
        assert!(choose_landing(&definition, &stale, &access, &bought, &catalogue).is_none());
        let mut unversioned = facts.clone();
        unversioned.version = None;
        assert!(choose_landing(&definition, &unversioned, &access, &bought, &catalogue).is_none());

        let mut unready = access.clone();
        unready.ready_modules.remove("finance");
        assert!(choose_landing(&definition, &facts, &unready, &bought, &catalogue).is_none());

        let unbought = purchase(&["people"], &[]);
        assert!(choose_landing(&definition, &facts, &access, &unbought, &catalogue).is_none());
    }

    #[test]
    fn manufacturing_setup_gate_fails_closed_on_beta() {
        let mut catalogue = FakeCatalogue {
            defs: vec![definition(
                "manufacturing",
                false,
                "manufacturing/home",
                &[],
            )],
            ..Default::default()
        };
        catalogue.startup_landings.insert(
            StartupEntryKind::ManufacturingPostingSetup,
            "manufacturing/setup".into(),
        );
        let mut facts = assignment("planner");
        facts.startup.insert(
            StartupEntryKind::ManufacturingPostingSetup,
            LauncherStartupFact {
                purchase_purpose: "history".into(),
            },
        );
        let access = access(vec![facts.clone()]);
        let bought = purchase(&["manufacturing"], &[]);
        let decision = choose_landing(
            &catalogue.defs[0].clone(),
            &facts,
            &access,
            &bought,
            &catalogue,
        )
        .unwrap();
        assert_eq!(decision.landing, "manufacturing/setup");
        facts.beta = true;
        assert!(
            choose_landing(
                &catalogue.defs[0].clone(),
                &facts,
                &access,
                &bought,
                &catalogue,
            )
            .is_none()
        );
    }

    #[test]
    fn admin_choices_gate_management_to_erpx_holding() {
        let erpx = candidate("erpx");
        let choices = admin_choices_for_candidate(&erpx, true, true, Some("https://admin.test"));
        assert_eq!(choices.len(), 2);
        assert!(choices[0].management == false);
        assert_eq!(
            launch_target(&choices[0].href),
            "/holdings/erpx/administration"
        );
        assert_eq!(
            launch_target(&choices[1].href),
            "/holdings/erpx/erpx-management"
        );

        let acme =
            admin_choices_for_candidate(&candidate("acme"), true, true, Some("https://admin.test"));
        assert_eq!(acme.len(), 1);
        assert!(!acme[0].management);
        assert!(admin_choices_for_candidate(&erpx, true, true, None).is_empty());
        assert!(
            admin_choices_for_candidate(&erpx, false, false, Some("https://admin.test")).is_empty()
        );
    }

    #[test]
    fn defaults_are_fail_closed() {
        let ports = PgSwitcherLauncherPorts::default();
        assert!(!ports.holding_addresses);
        assert!(ports.products.products().is_empty());
        assert_eq!(ports.admin_origin.admin_origin("acme"), None);
        let facts = LauncherPurchaseFacts::default();
        assert!(facts.visible_products.is_empty());
        assert!(facts.purpose("people.expenses").is_none());
    }

    fn choice_assignment(
        role: &str,
        company_id: &str,
        scope_kind: &str,
        scope_node_id: Option<&str>,
    ) -> LauncherChoiceAssignment {
        LauncherChoiceAssignment {
            role: role.into(),
            company_id: company_id.into(),
            company_name: "Acme Co".into(),
            scope_kind: scope_kind.into(),
            scope_node_id: scope_node_id.map(str::to_owned),
        }
    }

    fn choice_node(
        id: &str,
        kind: &str,
        slug: &str,
        label: &str,
        branch_id: Option<&str>,
        branch_slug: Option<&str>,
    ) -> LauncherChoiceNode {
        LauncherChoiceNode {
            id: id.into(),
            kind: kind.into(),
            slug: slug.into(),
            label: label.into(),
            company_id: "c1".into(),
            branch_id: branch_id.map(str::to_owned),
            branch_slug: branch_slug.map(str::to_owned),
        }
    }

    #[test]
    fn workspace_candidates_holding_grant_exposes_inherited_tree() {
        let assignments = vec![choice_assignment("owner", "c1", "holding", None)];
        let nodes = vec![
            choice_node("b1", "branch", "main", "Main", None, None),
            choice_node("d1", "department", "ops", "Ops", Some("b1"), Some("main")),
            choice_node("d2", "department", "hq", "HQ", None, None),
        ];
        let candidates = workspace_candidates("acme", "Acme", &assignments, &nodes);
        assert_eq!(candidates.len(), 4);
        assert!(matches!(
            candidates[0].scope,
            HoldingWorkspaceScope::Holding { .. }
        ));
        assert_eq!(candidates[0].workspace_label, "Acme Co");
        assert!(matches!(
            &candidates[1].scope,
            HoldingWorkspaceScope::Branch { branch_slug, .. } if branch_slug == "main"
        ));
        assert!(matches!(
            &candidates[2].scope,
            HoldingWorkspaceScope::Department { branch_slug: Some(slug), department_slug, .. }
                if slug == "main" && department_slug == "ops"
        ));
        assert_eq!(candidates[2].workspace_label, "Main / Ops");
        assert_eq!(candidates[2].branch_label.as_deref(), Some("Main"));
        assert!(matches!(
            &candidates[3].scope,
            HoldingWorkspaceScope::Department { branch_slug: None, department_slug, .. }
                if department_slug == "hq"
        ));
        assert_eq!(candidates[3].holding_label, "Acme");
        assert_eq!(candidates[3].company_label, "Acme Co");
    }

    #[test]
    fn workspace_candidates_branch_and_department_grants() {
        let nodes = vec![
            choice_node("b1", "branch", "main", "Main", None, None),
            choice_node("b2", "branch", "west", "West", None, None),
            choice_node("d1", "department", "ops", "Ops", Some("b1"), Some("main")),
            choice_node("d2", "department", "labs", "Labs", Some("b2"), Some("west")),
        ];
        let branch_only = vec![choice_assignment("lead", "c1", "branch", Some("b1"))];
        let candidates = workspace_candidates("acme", "Acme", &branch_only, &nodes);
        // Branch candidate plus its inherited department; West/Labs stay out.
        assert_eq!(candidates.len(), 2);
        assert!(matches!(
            candidates[0].scope,
            HoldingWorkspaceScope::Branch { .. }
        ));
        assert!(matches!(
            &candidates[1].scope,
            HoldingWorkspaceScope::Department { department_slug, .. } if department_slug == "ops"
        ));

        let department_only = vec![choice_assignment("rep", "c1", "department", Some("d2"))];
        let candidates = workspace_candidates("acme", "Acme", &department_only, &nodes);
        // No branch candidate: the department surfaces under its branch label.
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].workspace_label, "West / Labs");
        assert_eq!(candidates[0].branch_label.as_deref(), Some("West"));

        assert!(workspace_candidates("acme", "Acme", &[], &nodes).is_empty());
    }

    fn registry_policy() -> (Arc<AccountPolicy>, Arc<ConfiguredHoldingRegistry>) {
        use erpx_identity_access_server::public::ProductOrigin;
        use erpx_identity_access_server::public::account_holding_bindings::ConfiguredAccountHolding;
        use erpx_platform_shared_server::public::HoldingId;
        let h1 = HoldingId::new("h1").unwrap();
        let h2 = HoldingId::new("h2").unwrap();
        let policy = Arc::new(AccountPolicy {
            account_origin: "https://account.example.test".into(),
            account_host: "account.example.test".into(),
            environment: "test".into(),
            require_email_verification: false,
            holdings: vec![
                erpx_identity_access_server::public::HoldingOrigin {
                    origin: "https://acme.example.test".into(),
                    host: "acme.example.test".into(),
                    audience: "holding:test:h1:acme.example.test".into(),
                },
                erpx_identity_access_server::public::HoldingOrigin {
                    origin: "https://north.example.test".into(),
                    host: "north.example.test".into(),
                    audience: "holding:test:h2:north.example.test".into(),
                },
            ],
            products: vec![ProductOrigin {
                origin: "https://admin.acme.example.test".into(),
                host: "admin.acme.example.test".into(),
                audience: "admin".into(),
                holding_id: h1.clone(),
            }],
        });
        let registry = Arc::new(
            ConfiguredHoldingRegistry::new(
                &policy,
                vec![
                    ConfiguredAccountHolding {
                        holding_id: h1,
                        slug: "acme".into(),
                        write_binding: "acme_write".into(),
                        read_binding: "acme_read".into(),
                        files_binding: "acme_files".into(),
                    },
                    ConfiguredAccountHolding {
                        holding_id: h2,
                        slug: "north".into(),
                        write_binding: "north_write".into(),
                        read_binding: "north_read".into(),
                        files_binding: "north_files".into(),
                    },
                ],
            )
            .unwrap(),
        );
        (policy, registry)
    }

    #[test]
    fn admin_origins_prefer_admin_product_then_holding_origin() {
        let (policy, registry) = registry_policy();
        let origins = PolicySwitcherAdminOrigins::new(&policy, &registry);
        assert_eq!(
            origins.admin_origin("acme").as_deref(),
            Some("https://admin.acme.example.test")
        );
        assert_eq!(
            origins.admin_origin("north").as_deref(),
            Some("https://north.example.test")
        );
        assert_eq!(origins.admin_origin("ghost"), None);
    }

    #[test]
    fn holding_entry_validation_requires_exact_coverage() {
        let configured: BTreeSet<String> = ["acme".to_owned(), "north".to_owned()]
            .into_iter()
            .collect();
        let ok = vec!["acme".to_owned(), "north".to_owned()];
        assert!(validate_holding_entry_slugs(&ok, &configured).is_ok());
        for bad in [
            Vec::new(),
            vec!["acme".to_owned()],
            vec!["acme".to_owned(), "acme".to_owned()],
            vec!["acme".to_owned(), "ghost".to_owned()],
            vec!["acme".to_owned(), "north".to_owned(), "ghost".to_owned()],
            vec![String::new(), "north".to_owned()],
        ] {
            let error = validate_holding_entry_slugs(&bad, &configured).unwrap_err();
            assert_eq!(
                error.code, "ACCOUNT_SWITCHER_LAUNCHER_CONFIGURATION_INVALID",
                "{bad:?}"
            );
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
    }

    #[test]
    fn positional_sql_numbers_markers_in_order() {
        assert_eq!(
            positional_sql("SELECT ? AND x=? OR ?"),
            "SELECT $1 AND x=$2 OR $3"
        );
        assert_eq!(positional_sql("SELECT 1"), "SELECT 1");
    }
}
