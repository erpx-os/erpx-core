//! PostgreSQL-backed `account_switcher_backend` ports. Session and provider
//! legs run in one serializable Control unit per call; Front/Admin role
//! legs run inside the Holding inspector unit (identity session, source
//! locks, current-role capture, CAS select, saved preference and audit in
//! one transaction), mirroring composition `native_work_roles::execute`
//! Select/Inspect without importing platform composition.
//!
//! Binding for the lead: build one [`PgAccountSwitcherPorts`] from the
//! Control pool, `AccountPolicy`, holding registry and clock it already
//! constructs for the native work-role targets, plus one
//! [`PgAccountSwitcherHolding`] per registered Holding inspector, then pass
//! `Arc<PgAccountSwitcherPorts>` clones as the session/front/work/provider
//! ports of `LocalAccountSwitcherBackend`. For the launcher leg use
//! [`PgAccountSwitcherPorts::for_composition`]: it additionally takes one
//! Holding pool entry per registered Holding plus the owner-crate
//! purchase/module-access/readiness/startup/admin-availability/products
//! ports, and binds the real pool-backed choices enumeration and real
//! per-Holding admin origins. [`PgAccountSwitcherPorts::new`] keeps the
//! fail-closed launcher for tests and not-yet-bound mounts.
//!
//! Launcher enumeration is implemented by
//! [`PgSwitcherLauncher`](crate::adapters::account_switcher_launcher::PgSwitcherLauncher)
//! over the same Holding inspectors plus a nested
//! [`PgSwitcherLauncherPorts`](crate::adapters::account_switcher_launcher::PgSwitcherLauncherPorts)
//! bundle; `PgAccountSwitcherPorts` implements `SwitcherLauncherPort`
//! through it. `for_composition` binds the bundle's real choices and
//! admin-origin ports over the Holding pools and stores the owner-crate
//! purchase/module-access/readiness/startup/admin-availability/catalogue
//! ports composition passes in (this crate adds no dependency for them);
//! `new`/`fail_closed` keep every leg fail-closed for tests.
//!
//! Work-kind targets validate through the domain
//! `product_workspace_target` with shell/page policy from the retained
//! owner products port (`SwitcherLauncherProductsPort`): office products
//! require the destination to be owned by the product, Front products
//! require the backoffice page rule, and a missing/empty products port
//! denies every Work target (`INVALID_WORKSPACE`). Work role choices are
//! gated through the launcher landing authority (visible purchase or
//! deferred admission, presentation-module readiness, entry-capability
//! purpose, plus startup source-record fallbacks); no authorized choice
//! is `PRODUCT_PACKAGE_REQUIRED` without purchase or retained entry,
//! otherwise `PRODUCT_ROLE_REQUIRED` (denied).
//! Admin-kind targets validate through the pure domain
//! `admin_workspace_target`.
use crate::adapters::account_switcher_backend::{
    FrontRoleFacts, RawWorkRoles, SwitcherFrontRolePort, SwitcherLauncherPort, SwitcherOriginPort,
    SwitcherProviderPort, SwitcherSessionPort, SwitcherWorkRolePort,
};
use crate::adapters::account_switcher_http::{
    AccountSwitcherFuture, FrontRoleScope, SwitcherWorkspace, SwitcherWorkspaceKind,
};
use crate::adapters::account_switcher_launcher::{
    LauncherAccessFacts, LauncherAssignmentFacts, LauncherAssignmentRef, LauncherLandingContext,
    LauncherProductDefinition, LauncherPurchaseFacts, LauncherStartupScope,
    STARTUP_ENTRY_KINDS, StartupEntryKind, SwitcherAdminAvailabilityPort,
    SwitcherLauncherProductsPort, SwitcherModuleAccessPort, SwitcherPurchaseFactsPort,
    SwitcherReadinessPort, SwitcherStartupEntriesPort, choose_landing,
};
use crate::adapters::identity_selection_preferences::{
    lock_work_role_preferences, read_work_role_preference,
};
use crate::application::account_switcher::{FrontRoleSelection, FrontSelection};
use crate::domain::account_switcher::{
    AdminLaunchChoice, FrontRoleOption, HoldingWorkspaceScope, ProductLaunchChoice, SessionActor,
    WorkRoleOption, admin_workspace_target, invalid_workspace, parse_holding_workspace,
    percent_decode_strict, product_workspace_target,
};
use crate::domain::work_role_store::WorkRoleReference;
use erpx_identity_access_server::public::account_holding_bindings::ConfiguredHoldingRegistry;
use erpx_identity_access_server::public::account_inbound_http::parse_inbound_account_request;
use erpx_identity_access_server::public::account_sessions::verify_session_in_transaction;
use erpx_identity_access_server::public::account_work_roles::{
    CurrentAccountWorkRoles, RetainedAccountWorkSelection, lock_account_work_roles,
    read_account_work_roles,
};
use erpx_identity_access_server::public::effective_authority::HoldingWorkSourcePreparation;
use erpx_identity_access_server::public::provider_context::{
    ProviderContextActor, ProviderContextSelection, read_provider_context, select_provider_context,
};
use erpx_identity_access_server::public::work_context::{
    HoldingAccountWorkScope, HoldingWorkContextInspector, HoldingWorkspaceRequest,
};
use erpx_identity_access_server::public::{AccountPolicy, RequestAudience};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind,
};
use erpx_workflow_server::public::work_role_audit::{
    PgWorkRoleSelectionAuditSource, WorkRoleSelectionAudit, lock_work_role_audit_sources,
    write_work_role_selection_audit,
};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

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

fn session_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SESSION_INVALID",
        "Sign in again.",
    )
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your access or work role changed. Review and choose again.",
    )
}

fn holding_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ACCOUNT_SWITCHER_HOLDING_UNAVAILABLE",
        "This workspace is unavailable.",
    )
}

/// Exact blocker for the not-yet-ported launcher enumeration (module docs).
pub fn launcher_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ACCOUNT_SWITCHER_LAUNCHER_UNAVAILABLE",
        "Workspace choices are unavailable.",
    )
}

/// Retained for API compatibility; Work targets now validate through
/// the owner products-port policy and deny as `INVALID_WORKSPACE`.
pub fn product_policy_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ACCOUNT_SWITCHER_PRODUCT_POLICY_UNAVAILABLE",
        "Product role choices are unavailable.",
    )
}

fn digest_id(parts: &[&str]) -> String {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update(part.as_bytes());
        hash.update(b"\0");
    }
    hash.finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Same source locks as composition `RoleSources { context: false }`:
/// identity role capture, Work-owned role preferences, workflow audit.
#[derive(Clone)]
struct SwitcherRoleSources;

impl HoldingWorkSourcePreparation for SwitcherRoleSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_account_work_roles(c, true).await?;
            lock_work_role_preferences(c).await?;
            lock_work_role_audit_sources(c).await
        })
    }
}

fn company_id(value: &str) -> Result<CompanyId, BusinessError> {
    CompanyId::new(value.to_owned()).map_err(|_| invalid_workspace())
}

/// Front inspect request: Company from the matched launcher workspace,
/// branch/department slugs from the front location segments.
fn front_request(scope: &FrontRoleScope) -> Result<HoldingWorkspaceRequest, BusinessError> {
    let segments: Vec<String> = scope
        .location
        .split('/')
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect();
    let (parsed, _) = parse_holding_workspace("holding", &segments);
    let (branch_slug, department_slug) = match parsed {
        HoldingWorkspaceScope::Holding { .. } => (None, None),
        HoldingWorkspaceScope::Branch { branch_slug, .. } => (Some(branch_slug), None),
        HoldingWorkspaceScope::Department {
            branch_slug,
            department_slug,
            ..
        } => (branch_slug, Some(department_slug)),
    };
    Ok(HoldingWorkspaceRequest {
        company_id: company_id(&scope.company_id)?,
        branch_slug,
        department_slug,
        expected: None,
        mutation: false,
    })
}

/// Front select request: the selection command carries Company but no
/// location, so the unit resolves at Holding scope; identity `select`
/// still CAS-checks against every current Company choice.
fn front_select_request(
    selection: &FrontRoleSelection,
) -> Result<HoldingWorkspaceRequest, BusinessError> {
    Ok(HoldingWorkspaceRequest {
        company_id: company_id(&selection.company_id)?,
        branch_slug: None,
        department_slug: None,
        expected: None,
        mutation: false,
    })
}

#[derive(Debug)]
pub(crate) enum ResolvedWorkTarget {
    Admin {
        holding_slug: String,
        request: HoldingWorkspaceRequest,
    },
    Product {
        holding_slug: String,
        request: HoldingWorkspaceRequest,
    },
}

/// Validate a Work/Admin workspace target before any database is touched.
/// Admin targets go through the pure domain rule; Work targets go through
/// the domain product rule with the owner products-port policy below.
fn front_options(facts: &CurrentAccountWorkRoles) -> Vec<FrontRoleOption> {
    facts
        .choices()
        .map(|choice| {
            let assignment = choice.assignment();
            FrontRoleOption {
                id: assignment.id.as_str().to_owned(),
                label: None,
                role: assignment.role.clone(),
                version: Some(assignment.version),
            }
        })
        .collect()
}

fn work_options(facts: &CurrentAccountWorkRoles) -> Vec<WorkRoleOption> {
    facts
        .choices()
        .map(|choice| WorkRoleOption {
            assignment_id: choice.assignment().id.as_str().to_owned(),
            label: choice.label().to_owned(),
            assignment_version: choice.assignment().version,
        })
        .collect()
}

struct AuditSource<'a> {
    selection: &'a RetainedAccountWorkSelection,
    scope: &'a HoldingAccountWorkScope,
    clock: &'a (dyn Clock + Send + Sync),
    facts: WorkRoleSelectionAudit,
}

impl PgWorkRoleSelectionAuditSource for AuditSource<'_> {
    fn facts(&self) -> &WorkRoleSelectionAudit {
        &self.facts
    }
    async fn require_current(
        &self,
        c: &mut PgConnection,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        self.selection
            .require_current(c, self.scope, self.clock.now().get())
            .await
    }
}

/// One selection unit, mirroring composition `execute_in` Select: current
/// capture, assignment/version check, identity CAS select, saved
/// preference and audit, then post-effect revalidation (identity).
async fn select_work_role_unit(
    c: &mut PgConnection,
    scope: &HoldingAccountWorkScope,
    assignment_id: &str,
    version: i64,
    revision: i64,
    clock: &(dyn Clock + Send + Sync),
) -> Result<(), PgTransactionError<BusinessError>> {
    let now = clock.now().get();
    let before = read_account_work_roles(c, scope, now, false).await?;
    let request = scope.request().clone();
    let preference = read_work_role_preference(c, &request.user_id, &request.company_id).await?;
    let choice = before
        .choices()
        .find(|choice| choice.assignment().id.as_str() == assignment_id)
        .ok_or_else(|| {
            PgTransactionError::Business(BusinessError::new(
                FailureKind::Forbidden,
                "ASSIGNMENT_UNAVAILABLE",
                "Choose one of your active assignments.",
            ))
        })?;
    if choice.assignment().version != version {
        return Err(changed().into());
    }
    let reference = WorkRoleReference {
        id: AssignmentId::new(assignment_id.to_owned())?,
        version,
    };
    let selected = before
        .select(c, scope, &reference.id, version, revision, now)
        .await?;
    let (saved, audit) = if selected.changed() {
        let saved = preference.remember(c, &reference, now).await?;
        let command_id = digest_id(&[
            "account-switcher.select",
            request.user_id.as_str(),
            request.session_id.as_str(),
            assignment_id,
            &revision.to_string(),
            &now.to_string(),
        ]);
        let audit_id = digest_id(&[
            "account-switcher.audit",
            request.user_id.as_str(),
            request.session_id.as_str(),
            assignment_id,
            &revision.to_string(),
            &now.to_string(),
        ]);
        let facts = WorkRoleSelectionAudit {
            id: audit_id,
            command_id,
            user_id: request.user_id.as_str().to_owned(),
            assignment_id: assignment_id.to_owned(),
            company_id: request.company_id.as_str().to_owned(),
            revision: selected
                .current()
                .selection()
                .ok_or_else(|| PgTransactionError::Business(changed()))?
                .revision,
            restoring: false,
            created_at: now,
            authority: selected.audit_authority(),
        };
        let audit = write_work_role_selection_audit(
            c,
            &AuditSource {
                selection: &selected,
                scope,
                clock,
                facts,
            },
        )
        .await?;
        (saved, Some(audit))
    } else {
        (preference, None)
    };
    sqlx::raw_sql("SET CONSTRAINTS ALL IMMEDIATE")
        .execute(&mut *c)
        .await?;
    selected
        .require_current(c, scope, clock.now().get())
        .await?;
    saved.require_current(c).await?;
    if let Some(audit) = &audit {
        audit.require_current(c).await?;
    }
    Ok(())
}

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get("cookie")?.to_str().ok()?;
    raw.split(';').find_map(|part| {
        let (key, value) = part.trim().split_once('=')?;
        (key == name && !value.is_empty() && value.chars().count() <= 128).then(|| value.to_owned())
    })
}

fn provider_audience(audience: &RequestAudience) -> Option<String> {
    match audience {
        RequestAudience::Account => Some("account".to_owned()),
        RequestAudience::Holding { audience } => Some(audience.clone()),
    }
}

/// One registered Holding inspector, keyed by Holding slug.
pub struct PgAccountSwitcherHolding {
    pub slug: String,
    pub inspector: Arc<HoldingWorkContextInspector>,
}

/// PostgreSQL session/front/work/provider/launcher ports plus configured
/// product origins. The launcher leg delegates to `PgSwitcherLauncher`
/// over the nested ports bundle (module docs).
pub struct PgAccountSwitcherPorts {
    control: DatabasePool,
    policy: Arc<AccountPolicy>,
    registry: Arc<
        erpx_identity_access_server::public::account_holding_bindings::ConfiguredHoldingRegistry,
    >,
    clock: Arc<dyn Clock + Send + Sync>,
    holdings: BTreeMap<String, Arc<HoldingWorkContextInspector>>,
    launcher: Arc<crate::adapters::account_switcher_launcher::PgSwitcherLauncher>,
    products: Arc<dyn SwitcherLauncherProductsPort>,
    purchase: Arc<dyn SwitcherPurchaseFactsPort>,
    module_access: Arc<dyn SwitcherModuleAccessPort>,
    readiness: Arc<dyn SwitcherReadinessPort>,
    startup: Arc<dyn SwitcherStartupEntriesPort>,
}

impl PgAccountSwitcherPorts {
    pub fn new(
        control: DatabasePool,
        policy: Arc<AccountPolicy>,
        registry: Arc<ConfiguredHoldingRegistry>,
        clock: Arc<dyn Clock + Send + Sync>,
        holdings: Vec<PgAccountSwitcherHolding>,
    ) -> Result<Self, BusinessError> {
        Self::with_launcher(
            control,
            policy,
            registry,
            clock,
            holdings,
            crate::adapters::account_switcher_launcher::PgSwitcherLauncherPorts::fail_closed(),
        )
    }

    /// Composition-ready constructor: bind the real organization choices,
    /// purchase-facts, module-access, readiness, startup-entry,
    /// admin-availability/origin and product-catalogue ports here. The
    /// launcher enumeration itself runs over the same Holding inspectors
    /// and identity reads as the front/work legs.
    pub fn with_launcher(
        control: DatabasePool,
        policy: Arc<AccountPolicy>,
        registry: Arc<ConfiguredHoldingRegistry>,
        clock: Arc<dyn Clock + Send + Sync>,
        holdings: Vec<PgAccountSwitcherHolding>,
        launcher: crate::adapters::account_switcher_launcher::PgSwitcherLauncherPorts,
    ) -> Result<Self, BusinessError> {
        policy.validate()?;
        let mut by_slug: BTreeMap<String, Arc<HoldingWorkContextInspector>> = BTreeMap::new();
        for holding in holdings {
            if holding.slug.is_empty() || by_slug.insert(holding.slug, holding.inspector).is_some()
            {
                return Err(BusinessError::invalid(
                    "ACCOUNT_SWITCHER_POSTGRES_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        let products = launcher.products.clone();
        let purchase = launcher.purchase.clone();
        let module_access = launcher.module_access.clone();
        let readiness = launcher.readiness.clone();
        let startup = launcher.startup.clone();
        let launcher = Arc::new(
            crate::adapters::account_switcher_launcher::PgSwitcherLauncher::new(
                policy.clone(),
                by_slug.clone(),
                clock.clone(),
                Arc::new(PolicySwitcherOrigins::new(policy.clone())),
                launcher,
            ),
        );
        Ok(Self {
            control,
            policy,
            registry,
            clock,
            holdings: by_slug,
            launcher,
            products,
            purchase,
            module_access,
            readiness,
            startup,
        })
    }

    /// Composition-ready constructor: the `new` bindings plus the real
    /// launcher assembly. `holdings` (inspectors) and `holding_pools`
    /// (choices enumeration) must name exactly the same distinct slugs,
    /// and the pools must cover exactly the registry slugs (enforced by
    /// `PgSwitcherLauncherPorts::for_holdings`). The six owner-crate
    /// ports are passed through unchanged; this crate cannot construct
    /// them without owner dependencies.
    #[allow(clippy::too_many_arguments)]
    pub fn for_composition(
        control: DatabasePool,
        policy: Arc<AccountPolicy>,
        registry: Arc<ConfiguredHoldingRegistry>,
        clock: Arc<dyn Clock + Send + Sync>,
        holdings: Vec<PgAccountSwitcherHolding>,
        holding_pools: Vec<(String, DatabasePool)>,
        purchase: Arc<dyn SwitcherPurchaseFactsPort>,
        module_access: Arc<dyn SwitcherModuleAccessPort>,
        readiness: Arc<dyn SwitcherReadinessPort>,
        startup: Arc<dyn SwitcherStartupEntriesPort>,
        admin_availability: Arc<dyn SwitcherAdminAvailabilityPort>,
        products: Arc<dyn SwitcherLauncherProductsPort>,
        holding_addresses: bool,
    ) -> Result<Self, BusinessError> {
        let inspector_slugs: BTreeSet<String> = holdings
            .iter()
            .map(|holding| holding.slug.clone())
            .collect();
        let pool_slugs: BTreeSet<String> =
            holding_pools.iter().map(|(slug, _)| slug.clone()).collect();
        if holdings.len() != holding_pools.len()
            || !holding_slug_sets_match(&inspector_slugs, &pool_slugs)
        {
            return Err(BusinessError::invalid(
                "ACCOUNT_SWITCHER_POSTGRES_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
        let launcher =
            crate::adapters::account_switcher_launcher::PgSwitcherLauncherPorts::for_holdings(
                holding_pools,
                control.clone(),
                policy.clone(),
                registry.clone(),
                clock.clone(),
                purchase,
                module_access,
                readiness,
                startup,
                admin_availability,
                products,
                holding_addresses,
            )?;
        Self::with_launcher(control, policy, registry, clock, holdings, launcher)
    }

    fn inspector(&self, slug: &str) -> Result<Arc<HoldingWorkContextInspector>, BusinessError> {
        self.holdings
            .get(slug)
            .cloned()
            .ok_or_else(holding_unavailable)
    }

    fn product_definition(
        &self,
        product_id: &str,
    ) -> Result<LauncherProductDefinition, BusinessError> {
        self.products
            .products()
            .into_iter()
            .find(|definition| definition.id == product_id)
            .ok_or_else(invalid_workspace)
    }
}

/// `for_composition` slug-set equality: inspectors and Holding pools
/// must name the same registered Holdings (lengths are checked by the
/// caller so duplicated slugs cannot pass as equal sets).
fn holding_slug_sets_match(a: &BTreeSet<String>, b: &BTreeSet<String>) -> bool {
    a == b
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

/// TS `productFrontBackofficeAllowed` page branch for `/holdings/` paths:
/// only the pos/pms Front hosts, and only their own destination subtree.
fn front_backoffice_page_allowed(host: &str, pathname: &str) -> bool {
    if host != "pos" && host != "pms" {
        return false;
    }
    let Some(rest) = pathname.strip_prefix("/holdings/") else {
        return false;
    };
    let mut parts = rest.split('/').filter(|part| !part.is_empty());
    if parts.next().is_none() {
        return false;
    }
    let mut destination: Vec<&str> = parts.collect();
    if destination.first() == Some(&"branches") {
        destination = destination.into_iter().skip(2).collect();
    }
    if destination.first() == Some(&"departments") {
        destination = destination.into_iter().skip(2).collect();
    }
    let destination = destination.join("/");
    destination == host || destination.starts_with(&format!("{host}/"))
}

/// Owner path below the Holding workspace base (TS `productPageAllowed`
/// destination), after branch/department prefix removal.
fn holding_destination(pathname: &str) -> Option<String> {
    let parts: Vec<&str> = pathname.split('/').filter(|part| !part.is_empty()).collect();
    if parts.first().copied() != Some("holdings") || parts.len() < 2 {
        return None;
    }
    let mut destination: Vec<&str> = parts[2..].to_vec();
    if destination.first() == Some(&"branches") {
        destination = destination.into_iter().skip(2).collect();
    }
    if destination.first() == Some(&"departments") {
        destination = destination.into_iter().skip(2).collect();
    }
    Some(destination.join("/"))
}

/// Identity `productWorkspaceTarget` policy from the owner products port:
/// `(shell_allows, page_allowed)`. An unknown product allows neither.
fn product_page_policy<'a>(
    products: &'a dyn SwitcherLauncherProductsPort,
) -> impl Fn(&str, &str) -> (bool, bool) + 'a {
    move |audience, pathname| {
        let definitions = products.products();
        let Some(definition) = definitions.iter().find(|entry| entry.id == audience) else {
            return (false, false);
        };
        let backoffice = front_backoffice_page_allowed(audience, pathname);
        let shell_allows = !definition.shell_front || backoffice;
        let page_allowed = if definition.shell_front {
            backoffice
        } else {
            holding_destination(pathname).is_some_and(|destination| {
                products.entry_capability(audience, &destination).is_some()
            })
        };
        (shell_allows, page_allowed)
    }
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

fn launcher_assignment_ref(
    assignment: &erpx_identity_access_server::public::work_context::WorkAssignmentFact,
) -> LauncherAssignmentRef {
    LauncherAssignmentRef {
        id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        version: assignment.version,
        modules: assignment.modules.clone(),
        scope_kind: match assignment.scope_kind {
            erpx_identity_access_server::public::work_context::WorkScopeKind::Holding => "holding",
            erpx_identity_access_server::public::work_context::WorkScopeKind::Branch => "branch",
            erpx_identity_access_server::public::work_context::WorkScopeKind::Department => {
                "department"
            }
        }
        .to_owned(),
    }
}

fn workspace_destination(target: &str) -> Option<String> {
    let pathname = target.split(['?', '#']).next()?;
    let raw = holding_destination(pathname)?;
    raw.split('/')
        .map(percent_decode_strict)
        .collect::<Option<Vec<_>>>()
        .map(|parts| parts.join("/"))
}

fn retained_segment(rest: &str) -> bool {
    !rest.is_empty()
        && rest.chars().count() <= 180
        && !rest.contains(['\\', '/', '?', '#', '%'])
        && !rest.chars().any(char::is_control)
        && ![".", "..", "new"].contains(&rest)
}

fn worker_destination(destination: &str, landing: &str) -> bool {
    destination == landing
        || destination
            .strip_prefix(&format!("{landing}/"))
            .is_some_and(retained_segment)
}

fn stock_destination(destination: &str, landing: &str) -> bool {
    if destination == landing {
        return true;
    }
    let Some(rest) = destination.strip_prefix(&format!("{landing}/")) else {
        return false;
    };
    if rest.contains(['\\', '/']) || rest.chars().any(char::is_control) {
        return false;
    }
    let Some(id) = rest.strip_prefix("count-") else {
        return false;
    };
    let count = id.chars().count();
    (1..=191).contains(&count)
        && id.chars().next().is_some_and(|ch| ch.is_ascii_alphanumeric())
        && id.chars()
            .skip(1)
            .all(|ch| ch.is_ascii_alphanumeric() || "._:-".contains(ch))
}

fn assets_destination(destination: &str, landing: &str) -> bool {
    destination == landing
        || destination
            .strip_prefix(&format!("{landing}/"))
            .is_some_and(|rest| {
                !rest.is_empty()
                    && !rest.contains(['\\', '/', '%', '?', '#'])
                    && !rest.chars().any(char::is_control)
                    && ![".", ".."].contains(&rest)
            })
}

fn financial_destination(destination: &str, expense: bool) -> bool {
    let (exact, prefix) = if expense {
        (
            "finance/documents/expenses",
            "finance/documents/expenses/",
        )
    } else {
        (
            "people-organization/people/payroll/dashboard",
            "people-organization/people/payroll/runs/",
        )
    };
    if destination == exact {
        return true;
    }
    let Some(rest) = destination.strip_prefix(prefix) else {
        return false;
    };
    let mut parts = rest.split('/');
    let Some(id) = parts.next() else {
        return false;
    };
    let tail_ok = match parts.next() {
        None => true,
        Some("overview") => parts.next().is_none(),
        Some(_) => false,
    };
    tail_ok && financial_segment(id)
}

fn financial_segment(id: &str) -> bool {
    !id.is_empty()
        && !id.contains(['\\', '/', '%', '?', '#'])
        && !id.chars().any(|ch| ch <= '\u{1f}' || ch == '\u{7f}')
        && ![".", "..", "new", "settings"].contains(&id)
}

fn retained_destination(
    definition_id: &str,
    destination: &str,
    purchase: &LauncherPurchaseFacts,
    products: &dyn SwitcherLauncherProductsPort,
) -> bool {
    let landing = |kind: StartupEntryKind| products.startup_landing(kind);
    match definition_id {
        "finance" => {
            destination
                .eq(landing(StartupEntryKind::ExpensePostingPrerequisites).as_deref().unwrap_or(""))
                && landing(StartupEntryKind::ExpensePostingPrerequisites).is_some()
                || (financial_destination(destination, true)
                    && purchase.purpose("people.expenses").is_some())
        }
        "people" => {
            (landing(StartupEntryKind::PayrollPostingPrerequisites).is_some()
                && destination
                    == landing(StartupEntryKind::PayrollPostingPrerequisites)
                        .as_deref()
                        .unwrap_or(""))
                || (financial_destination(destination, false)
                    && purchase.purpose("people.payroll").is_some())
        }
        "learn" => landing(StartupEntryKind::LearningWorkerStartup)
            .is_some_and(|path| worker_destination(destination, &path)),
        "projects" => landing(StartupEntryKind::ProjectWorkerStartup)
            .is_some_and(|path| worker_destination(destination, &path)),
        "assets" => landing(StartupEntryKind::AssetsFinancial)
            .is_some_and(|path| assets_destination(destination, &path)),
        "pos" => {
            destination == "pos/settings" || {
                landing(StartupEntryKind::PosStartup)
                    .is_some_and(|path| destination == path)
            }
        }
        "manufacturing" => {
            (landing(StartupEntryKind::ManufacturingPostingSetup).is_some_and(|path| {
                destination == path
            })) || landing(StartupEntryKind::ManufacturingInitialPhysicalStockCount)
                .is_some_and(|path| stock_destination(destination, &path))
        }
        "sales" => landing(StartupEntryKind::InitialPhysicalStockCount)
            .is_some_and(|path| stock_destination(destination, &path)),
        _ => false,
    }
}

fn retained_destination_for_kind(
    kind: StartupEntryKind,
    destination: &str,
    purchase: &LauncherPurchaseFacts,
    products: &dyn SwitcherLauncherProductsPort,
) -> bool {
    let landing = |expected: StartupEntryKind| products.startup_landing(expected);
    match kind {
        StartupEntryKind::ExpensePostingPrerequisites
        | StartupEntryKind::PayrollPostingPrerequisites
        | StartupEntryKind::ManufacturingPostingSetup => {
            landing(kind).is_some_and(|path| destination == path)
        }
        StartupEntryKind::PeopleFinancialExpense => {
            financial_destination(destination, true)
                && purchase.purpose("people.expenses").is_some()
        }
        StartupEntryKind::PeopleFinancialPayroll => {
            financial_destination(destination, false)
                && purchase.purpose("people.payroll").is_some()
        }
        StartupEntryKind::AssetsFinancial => {
            landing(kind).is_some_and(|path| assets_destination(destination, &path))
        }
        StartupEntryKind::LearningWorkerStartup | StartupEntryKind::ProjectWorkerStartup => {
            landing(kind).is_some_and(|path| worker_destination(destination, &path))
        }
        StartupEntryKind::PosStartup => {
            destination == "pos/settings"
                || landing(kind).is_some_and(|path| destination == path)
        }
        StartupEntryKind::ManufacturingInitialPhysicalStockCount
        | StartupEntryKind::InitialPhysicalStockCount => {
            landing(kind).is_some_and(|path| stock_destination(destination, &path))
        }
    }
}

fn retained_pattern(
    definition_id: &str,
    destination: &str,
    products: &dyn SwitcherLauncherProductsPort,
) -> bool {
    let landing = |kind: StartupEntryKind| products.startup_landing(kind);
    match definition_id {
        "finance" => {
            landing(StartupEntryKind::ExpensePostingPrerequisites)
                .is_some_and(|path| destination == path)
                || financial_destination(destination, true)
        }
        "people" => {
            landing(StartupEntryKind::PayrollPostingPrerequisites)
                .is_some_and(|path| destination == path)
                || financial_destination(destination, false)
        }
        "learn" => landing(StartupEntryKind::LearningWorkerStartup)
            .is_some_and(|path| worker_destination(destination, &path)),
        "projects" => landing(StartupEntryKind::ProjectWorkerStartup)
            .is_some_and(|path| worker_destination(destination, &path)),
        "assets" => landing(StartupEntryKind::AssetsFinancial)
            .is_some_and(|path| assets_destination(destination, &path)),
        "pos" => {
            destination == "pos/settings"
                || landing(StartupEntryKind::PosStartup)
                    .is_some_and(|path| destination == path)
        }
        "manufacturing" => {
            landing(StartupEntryKind::ManufacturingPostingSetup)
                .is_some_and(|path| destination == path)
                || landing(StartupEntryKind::ManufacturingInitialPhysicalStockCount)
                    .is_some_and(|path| stock_destination(destination, &path))
        }
        "sales" => landing(StartupEntryKind::InitialPhysicalStockCount)
            .is_some_and(|path| stock_destination(destination, &path)),
        _ => false,
    }
}

fn product_role_allowed_at(
    definition: &LauncherProductDefinition,
    assignment: &LauncherAssignmentFacts,
    access: &LauncherAccessFacts,
    purchase: &LauncherPurchaseFacts,
    products: &dyn SwitcherLauncherProductsPort,
    destination: Option<&str>,
) -> bool {
    if !assignment.version.is_some_and(|version| version >= 1) {
        return false;
    }
    let Some(decision) = choose_landing(definition, assignment, access, purchase, products)
    else {
        return false;
    };
    let Some(destination) = destination else {
        return false;
    };
    if decision.source_record {
        let Some(kind) = STARTUP_ENTRY_KINDS.iter().copied().find(|kind| {
            assignment.startup.contains_key(kind)
                && products.startup_landing(*kind).as_deref() == Some(decision.landing.as_str())
        }) else {
            return false;
        };
        let fallback_allowed = matches!(
            definition.id.as_str(),
            "learn" | "projects" | "assets" | "manufacturing" | "sales"
        );
        let at = if fallback_allowed && definition.landing.as_deref() == Some(destination) {
            decision.landing.as_str()
        } else {
            destination
        };
        return retained_destination_for_kind(kind, at, purchase, products);
    }
    if retained_pattern(&definition.id, destination, products) {
        return false;
    }
    if definition.landing.as_deref() == Some(destination) {
        return true;
    }
    let Some(capability) = products.entry_capability(&definition.id, destination) else {
        return false;
    };
    products.deferred(&definition.id) || purchase.purpose(&capability).is_some()
}

fn allowed_selection(
    selected: &Option<String>,
    version: Option<i64>,
    live: bool,
    allowed: &[(String, i64)],
) -> Option<String> {
    let id = selected.as_ref()?;
    let version = version?;
    let matched = live
        && allowed
            .iter()
            .any(|(candidate, candidate_version)| candidate == id && *candidate_version == version);
    matched.then(|| id.clone())
}

#[allow(clippy::too_many_arguments)]
async fn resolve_product_access(
    c: &mut PgConnection,
    scope: &HoldingAccountWorkScope,
    facts: &CurrentAccountWorkRoles,
    purchase_port: &dyn SwitcherPurchaseFactsPort,
    module_access_port: &dyn SwitcherModuleAccessPort,
    readiness_port: &dyn SwitcherReadinessPort,
    startup_port: &dyn SwitcherStartupEntriesPort,
    products: &dyn SwitcherLauncherProductsPort,
    now: i64,
) -> Result<(LauncherAccessFacts, LauncherPurchaseFacts), PgTransactionError<BusinessError>> {
    let holding_id = scope.request().holding_id.as_str().to_owned();
    let company_key = scope.request().company_id.as_str().to_owned();
    let purchase = purchase_port
        .purchase_facts(c, &holding_id, &company_key, now)
        .await?;
    let workspace = facts.workspace();
    let scope_kind = if workspace.department_id.is_some() {
        "department"
    } else if workspace.branch_id.is_some() {
        "branch"
    } else {
        "holding"
    }
    .to_owned();
    let catalogue_products = products.products();
    let probe_set = probe_permissions(&catalogue_products);
    let probe_refs: Vec<&str> = probe_set.iter().map(String::as_str).collect();
    let session_user = scope.request().user_id.as_str().to_owned();
    let session_id = scope.request().session_id.as_str().to_owned();
    let mut ready_cache: std::collections::HashMap<(String, String, String), bool> =
        std::collections::HashMap::new();
    let mut ready_modules: BTreeSet<String> = BTreeSet::new();
    let mut assignments = Vec::new();
    for choice in facts.eligible() {
        let assignment = choice.assignment();
        let reference = launcher_assignment_ref(assignment);
        let module_access = module_access_port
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
                    .eligible_role_permissions(c, &assignment.id, assignment.version, &probe_refs)
                    .await?;
                let Some(flags) = probed else {
                    continue;
                };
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
        modules_to_probe.extend(NAMED_READY_MODULES.iter().map(|module| module.to_string()));
        for module in &modules_to_probe {
            let key = (holding_id.clone(), company_key.clone(), module.clone());
            let is_ready = match ready_cache.get(&key) {
                Some(value) => *value,
                None => {
                    let value = readiness_port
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
            scope_kind: scope_kind.clone(),
            branch_id: workspace
                .branch_id
                .as_ref()
                .map(|id| id.as_str().to_owned()),
            department_id: workspace
                .department_id
                .as_ref()
                .map(|id| id.as_str().to_owned()),
            user_id: session_user.clone(),
            session_id: Some(session_id.clone()),
        };
        let mut startup = BTreeMap::new();
        for kind in STARTUP_ENTRY_KINDS {
            if let Some(fact) = startup_port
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
    Ok((
        LauncherAccessFacts {
            holding_id,
            scope_kind,
            assignments,
            ready_modules,
        },
        purchase,
    ))
}

fn resolve_work_target(
    products: &dyn SwitcherLauncherProductsPort,
    workspace: &SwitcherWorkspace,
) -> Result<ResolvedWorkTarget, BusinessError> {
    match workspace.kind {
        SwitcherWorkspaceKind::Front => Err(invalid_workspace()),
        SwitcherWorkspaceKind::Work => {
            let target = product_workspace_target(
                &workspace.product_id,
                Some(&workspace.company_id),
                Some(&workspace.target),
                &product_page_policy(products),
            )
            .ok_or_else(invalid_workspace)?;
            let (branch_slug, department_slug) = scope_slugs(&target.scope);
            Ok(ResolvedWorkTarget::Product {
                holding_slug: target.scope.holding_slug().to_owned(),
                request: HoldingWorkspaceRequest {
                    company_id: company_id(&target.company_id)?,
                    branch_slug,
                    department_slug,
                    expected: None,
                    mutation: false,
                },
            })
        }
        SwitcherWorkspaceKind::Admin => {
            let target =
                admin_workspace_target(Some(&workspace.company_id), Some(&workspace.target))
                    .ok_or_else(invalid_workspace)?;
            let (branch_slug, department_slug) = scope_slugs(&target.scope);
            Ok(ResolvedWorkTarget::Admin {
                holding_slug: target.scope.holding_slug().to_owned(),
                request: HoldingWorkspaceRequest {
                    company_id: company_id(&target.company_id)?,
                    branch_slug,
                    department_slug,
                    expected: None,
                    mutation: false,
                },
            })
        }
    }
}

impl SwitcherSessionPort for PgAccountSwitcherPorts {
    fn session_actor<'a>(
        &'a self,
        headers: &'a HeaderMap,
    ) -> AccountSwitcherFuture<'a, SessionActor> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, headers)?;
            let audience = inbound.audience().clone();
            let proof = inbound.into_proof();
            let environment = self.policy.environment.clone();
            let registry = self.registry.clone();
            let now = self.clock.now().get();
            let session = PgUnitOfWork::new(self.control.clone())
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |c| {
                    let proof = proof.clone();
                    let audience = audience.clone();
                    let environment = environment.clone();
                    let registry = registry.clone();
                    Box::pin(async move {
                        let session = verify_session_in_transaction(
                            c,
                            &proof,
                            &audience,
                            &environment,
                            now,
                            &registry,
                        )
                        .await?;
                        session.ok_or_else(|| PgTransactionError::Business(session_invalid()))
                    })
                })
                .await
                .map_err(transaction)?;
            Ok(SessionActor {
                id: session.user.id,
                name: session.user.name,
                email: session.user.email,
            })
        })
    }
}

impl SwitcherProviderPort for PgAccountSwitcherPorts {
    fn provider_seed<'a>(
        &'a self,
        headers: &'a HeaderMap,
    ) -> AccountSwitcherFuture<
        'a,
        erpx_identity_access_server::public::provider_context::ProviderContextSeed,
    > {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, headers)?;
            let audience = inbound.audience().clone();
            let proof = inbound.into_proof();
            let environment = self.policy.environment.clone();
            let registry = self.registry.clone();
            let now = self.clock.now().get();
            let actor_audience = provider_audience(&audience);
            let selected_cookie = cookie_value(headers, "erpx_assignment_platform");
            let remember = headers
                .get("x-erpx-provider-remember")
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value == "1");
            PgUnitOfWork::new(self.control.clone())
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |c| {
                    let proof = proof.clone();
                    let audience = audience.clone();
                    let environment = environment.clone();
                    let registry = registry.clone();
                    let actor_audience = actor_audience.clone();
                    let selected_cookie = selected_cookie.clone();
                    Box::pin(async move {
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
                        let actor = ProviderContextActor {
                            user_id: session.user.id.clone(),
                            session_id: session.id.clone(),
                            audience: actor_audience,
                            selected_cookie,
                            remember,
                        };
                        Ok(read_provider_context(c, &actor, now).await?)
                    })
                })
                .await
                .map_err(transaction)
        })
    }

    fn select_provider<'a>(
        &'a self,
        headers: &'a HeaderMap,
        selection: &'a ProviderContextSelection,
        key: &'a str,
    ) -> AccountSwitcherFuture<'a, ()> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, headers)?;
            let audience = inbound.audience().clone();
            let proof = inbound.into_proof();
            let environment = self.policy.environment.clone();
            let registry = self.registry.clone();
            let now = self.clock.now().get();
            let selection = selection.clone();
            let key = key.to_owned();
            let actor_audience = provider_audience(&audience);
            let selected_cookie = cookie_value(headers, "erpx_assignment_platform");
            let remember = headers
                .get("x-erpx-provider-remember")
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value == "1");
            PgUnitOfWork::new(self.control.clone())
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |c| {
                    let proof = proof.clone();
                    let audience = audience.clone();
                    let environment = environment.clone();
                    let registry = registry.clone();
                    let actor_audience = actor_audience.clone();
                    let selected_cookie = selected_cookie.clone();
                    let selection = selection.clone();
                    let key = key.clone();
                    Box::pin(async move {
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
                        let actor = ProviderContextActor {
                            user_id: session.user.id.clone(),
                            session_id: session.id.clone(),
                            audience: actor_audience,
                            selected_cookie,
                            remember,
                        };
                        select_provider_context(c, &actor, &selection, &key, now).await?;
                        Ok(())
                    })
                })
                .await
                .map_err(transaction)
        })
    }
}

impl SwitcherFrontRolePort for PgAccountSwitcherPorts {
    fn front_facts<'a>(
        &'a self,
        headers: &'a HeaderMap,
        scope: &'a FrontRoleScope,
    ) -> AccountSwitcherFuture<'a, FrontRoleFacts> {
        Box::pin(async move {
            let request = front_request(scope)?;
            let inspector = self.inspector(&scope.holding)?;
            let inbound = parse_inbound_account_request(&self.policy, headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(invalid_workspace());
            }
            let host = inbound.host().to_owned();
            let proof = inbound.into_proof();
            let clock = self.clock.clone();
            inspector
                .with_account_work(
                    &host,
                    proof,
                    request,
                    SwitcherRoleSources,
                    move |c, scope| {
                        let clock = clock.clone();
                        Box::pin(async move {
                            let now = clock.now().get();
                            let facts = read_account_work_roles(c, scope, now, true).await?;
                            facts.require_current(c, scope, now).await?;
                            let request = scope.request();
                            Ok(FrontRoleFacts {
                                selection: facts.selection().map(|row| FrontSelection {
                                    assignment_id: row.assignment_id.clone().unwrap_or_default(),
                                    assignment_version: row.assignment_version.unwrap_or(0),
                                    revision: row.revision,
                                    expires_at: row.expires_at,
                                }),
                                options: front_options(&facts),
                                now,
                                access_user_id: request.user_id.as_str().to_owned(),
                                access_session_id: request.session_id.as_str().to_owned(),
                                access_company_id: request.company_id.as_str().to_owned(),
                                access_expires_at: request.session_expires_at,
                            })
                        })
                    },
                )
                .await
                .map_err(transaction)
        })
    }

    fn select_front_role<'a>(
        &'a self,
        headers: &'a HeaderMap,
        selection: &'a FrontRoleSelection,
    ) -> AccountSwitcherFuture<'a, ()> {
        Box::pin(async move {
            let request = front_select_request(selection)?;
            let inbound = parse_inbound_account_request(&self.policy, headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(invalid_workspace());
            }
            let host = inbound.host().to_owned();
            // The selection command carries no Holding slug; resolve the
            // inspector from the inbound Holding audience registration.
            let slug = self
                .registry
                .expected_for_audience(inbound.audience())
                .map_err(|_| holding_unavailable())?
                .slug
                .clone();
            let proof = inbound.into_proof();
            let inspector = self.inspector(&slug)?;
            let clock = self.clock.clone();
            let user_id = selection.user_id.clone();
            let session_id = selection.session_id.clone();
            let company_id = selection.company_id.clone();
            let assignment_id = selection.assignment_id.clone();
            let version = selection.assignment_version;
            let revision = selection.revision;
            inspector
                .with_account_work(
                    &host,
                    proof,
                    request,
                    SwitcherRoleSources,
                    move |c, scope| {
                        let clock = clock.clone();
                        let user_id = user_id.clone();
                        let session_id = session_id.clone();
                        let company_id = company_id.clone();
                        let assignment_id = assignment_id.clone();
                        Box::pin(async move {
                            let request = scope.request();
                            if request.user_id.as_str() != user_id
                                || request.session_id.as_str() != session_id
                                || request.company_id.as_str() != company_id
                            {
                                return Err(changed().into());
                            }
                            select_work_role_unit(
                                c,
                                scope,
                                &assignment_id,
                                version,
                                revision,
                                clock.as_ref(),
                            )
                            .await
                        })
                    },
                )
                .await
                .map_err(transaction)
        })
    }
}

impl SwitcherWorkRolePort for PgAccountSwitcherPorts {
    fn work_roles<'a>(
        &'a self,
        headers: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
    ) -> AccountSwitcherFuture<'a, RawWorkRoles> {
        Box::pin(async move {
            let (slug, request, definition) =
                match resolve_work_target(self.products.as_ref(), workspace)? {
                    ResolvedWorkTarget::Admin {
                        holding_slug,
                        request,
                    } => (holding_slug, request, None),
                    ResolvedWorkTarget::Product {
                        holding_slug,
                        request,
                    } => (
                        holding_slug,
                        request,
                        Some(self.product_definition(&workspace.product_id)?),
                    ),
                };
            let inspector = self.inspector(&slug)?;
            let inbound = parse_inbound_account_request(&self.policy, headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(invalid_workspace());
            }
            let host = inbound.host().to_owned();
            let proof = inbound.into_proof();
            let clock = self.clock.clone();
            let purchase_port = self.purchase.clone();
            let module_access_port = self.module_access.clone();
            let readiness_port = self.readiness.clone();
            let startup_port = self.startup.clone();
            let products = self.products.clone();
            let destination = workspace_destination(&workspace.target);
            inspector
                .with_account_work(
                    &host,
                    proof,
                    request,
                    SwitcherRoleSources,
                    move |c, scope| {
                        let clock = clock.clone();
                        let definition = definition.clone();
                        let purchase_port = purchase_port.clone();
                        let module_access_port = module_access_port.clone();
                        let readiness_port = readiness_port.clone();
                        let startup_port = startup_port.clone();
                        let products = products.clone();
                        let destination = destination.clone();
                        Box::pin(async move {
                            let now = clock.now().get();
                            let facts = read_account_work_roles(c, scope, now, true).await?;
                            facts.require_current(c, scope, now).await?;
                            let revision = facts.selection().map_or(0, |row| row.revision);
                            let selected = facts
                                .selection()
                                .and_then(|row| row.assignment_id.clone());
                            let selected_version = facts
                                .selection()
                                .and_then(|row| row.assignment_version);
                            let selected_live = facts
                                .selection()
                                .is_some_and(|row| row.expires_at > now);
                            match &definition {
                                None => Ok(RawWorkRoles {
                                    options: work_options(&facts),
                                    selected_id: selected,
                                    revision,
                                }),
                                Some(definition) => {
                                    let (access, purchase) = resolve_product_access(
                                        c,
                                        scope,
                                        &facts,
                                        purchase_port.as_ref(),
                                        module_access_port.as_ref(),
                                        readiness_port.as_ref(),
                                        startup_port.as_ref(),
                                        products.as_ref(),
                                        now,
                                    )
                                    .await?;
                                    let visible = products.deferred(&definition.id)
                                        || purchase
                                            .visible_products
                                            .iter()
                                            .any(|id| id == &definition.id);
                                    let retained = retained_destination(
                                        &definition.id,
                                        destination.as_deref().unwrap_or_default(),
                                        &purchase,
                                        products.as_ref(),
                                    );
                                    let mut options = Vec::new();
                                    let mut allowed: Vec<(String, i64)> = Vec::new();
                                    for choice in facts.choices() {
                                        let assignment = choice.assignment();
                                        let gate = access
                                            .assignments
                                            .iter()
                                            .find(|candidate| {
                                                candidate.id == assignment.id.as_str()
                                            });
                                        if let Some(gate) = gate
                                            && product_role_allowed_at(
                                                definition,
                                                gate,
                                                &access,
                                                &purchase,
                                                products.as_ref(),
                                                destination.as_deref(),
                                            )
                                        {
                                            allowed.push((
                                                assignment.id.as_str().to_owned(),
                                                assignment.version,
                                            ));
                                            options.push(WorkRoleOption {
                                                assignment_id: assignment.id.as_str().to_owned(),
                                                label: choice.label().to_owned(),
                                                assignment_version: assignment.version,
                                            });
                                        }
                                    }
                                    if options.is_empty() {
                                        let (code, message) = if !visible && !retained {
                                            (
                                                "PRODUCT_PACKAGE_REQUIRED",
                                                "This Company has no available purchase or retained history for this product.",
                                            )
                                        } else {
                                            (
                                                "PRODUCT_ROLE_REQUIRED",
                                                "None of your current roles can open this product page in this workspace.",
                                            )
                                        };
                                        return Err(BusinessError::new(
                                            FailureKind::Forbidden,
                                            code,
                                            message,
                                        )
                                        .into());
                                    }
                                    Ok(RawWorkRoles {
                                        options,
                                        selected_id: allowed_selection(
                                            &selected,
                                            selected_version,
                                            selected_live,
                                            &allowed,
                                        ),
                                        revision,
                                    })
                                }
                            }
                        })
                    },
                )
                .await
                .map_err(transaction)
        })
    }

    fn select_admin_role<'a>(
        &'a self,
        headers: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
        assignment_id: &'a str,
        revision: i64,
        version: i64,
    ) -> AccountSwitcherFuture<'a, ()> {
        Box::pin(async move {
            let (slug, request) =
                match resolve_work_target(self.products.as_ref(), workspace)? {
                    ResolvedWorkTarget::Admin {
                        holding_slug,
                        request,
                    } => (holding_slug, request),
                    ResolvedWorkTarget::Product { .. } => return Err(invalid_workspace()),
                };
            let inspector = self.inspector(&slug)?;
            let inbound = parse_inbound_account_request(&self.policy, headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(invalid_workspace());
            }
            let host = inbound.host().to_owned();
            let proof = inbound.into_proof();
            let clock = self.clock.clone();
            let assignment_id = assignment_id.to_owned();
            inspector
                .with_account_work(
                    &host,
                    proof,
                    request,
                    SwitcherRoleSources,
                    move |c, scope| {
                        let clock = clock.clone();
                        let assignment_id = assignment_id.clone();
                        Box::pin(async move {
                            select_work_role_unit(
                                c,
                                scope,
                                &assignment_id,
                                version,
                                revision,
                                clock.as_ref(),
                            )
                            .await
                        })
                    },
                )
                .await
                .map_err(transaction)
        })
    }

    fn select_product_role<'a>(
        &'a self,
        headers: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
        assignment_id: &'a str,
        revision: i64,
        version: i64,
    ) -> AccountSwitcherFuture<'a, ()> {
        Box::pin(async move {
            let (slug, request) =
                match resolve_work_target(self.products.as_ref(), workspace)? {
                    ResolvedWorkTarget::Product {
                        holding_slug,
                        request,
                    } => (holding_slug, request),
                    ResolvedWorkTarget::Admin { .. } => return Err(invalid_workspace()),
                };
            let definition = self.product_definition(&workspace.product_id)?;
            let inspector = self.inspector(&slug)?;
            let inbound = parse_inbound_account_request(&self.policy, headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(invalid_workspace());
            }
            let host = inbound.host().to_owned();
            let proof = inbound.into_proof();
            let clock = self.clock.clone();
            let assignment_id = assignment_id.to_owned();
            let purchase_port = self.purchase.clone();
            let module_access_port = self.module_access.clone();
            let readiness_port = self.readiness.clone();
            let startup_port = self.startup.clone();
            let products = self.products.clone();
            let destination = workspace_destination(&workspace.target);
            inspector
                .with_account_work(
                    &host,
                    proof,
                    request,
                    SwitcherRoleSources,
                    move |c, scope| {
                        let clock = clock.clone();
                        let assignment_id = assignment_id.clone();
                        let definition = definition.clone();
                        let purchase_port = purchase_port.clone();
                        let module_access_port = module_access_port.clone();
                        let readiness_port = readiness_port.clone();
                        let startup_port = startup_port.clone();
                        let products = products.clone();
                        let destination = destination.clone();
                        Box::pin(async move {
                            let now = clock.now().get();
                            let facts = read_account_work_roles(c, scope, now, false).await?;
                            let (access, purchase) = resolve_product_access(
                                c,
                                scope,
                                &facts,
                                purchase_port.as_ref(),
                                module_access_port.as_ref(),
                                readiness_port.as_ref(),
                                startup_port.as_ref(),
                                products.as_ref(),
                                now,
                            )
                            .await?;
                            let allowed = access
                                .assignments
                                .iter()
                                .find(|candidate| candidate.id == assignment_id)
                                .is_some_and(|candidate| {
                                    product_role_allowed_at(
                                        &definition,
                                        candidate,
                                        &access,
                                        &purchase,
                                        products.as_ref(),
                                        destination.as_deref(),
                                    )
                                });
                            if !allowed {
                                return Err(BusinessError::new(
                                    FailureKind::Forbidden,
                                    "ASSIGNMENT_UNAVAILABLE",
                                    "Choose one of your active assignments.",
                                )
                                .into());
                            }
                            select_work_role_unit(
                                c,
                                scope,
                                &assignment_id,
                                version,
                                revision,
                                clock.as_ref(),
                            )
                            .await
                        })
                    },
                )
                .await
                .map_err(transaction)
        })
    }
}

fn policy_product_origin(policy: &AccountPolicy, product_id: &str) -> Option<String> {
    // Admin origins are per-Holding; this port carries no Holding slug.
    if product_id == "admin" {
        return None;
    }
    policy
        .products
        .iter()
        .find(|product| product.audience == product_id)
        .map(|product| product.origin.clone())
}

impl SwitcherOriginPort for PgAccountSwitcherPorts {
    fn product_origin(&self, product_id: &str) -> Option<String> {
        policy_product_origin(&self.policy, product_id)
    }
}

/// Configured product origins without a database.
pub struct PolicySwitcherOrigins {
    pub policy: Arc<AccountPolicy>,
}

impl PolicySwitcherOrigins {
    pub fn new(policy: Arc<AccountPolicy>) -> Self {
        Self { policy }
    }
}

impl SwitcherOriginPort for PolicySwitcherOrigins {
    fn product_origin(&self, product_id: &str) -> Option<String> {
        policy_product_origin(&self.policy, product_id)
    }
}

impl SwitcherLauncherPort for PgAccountSwitcherPorts {
    fn launch_choices<'a>(
        &'a self,
        headers: &'a HeaderMap,
    ) -> AccountSwitcherFuture<'a, (Vec<ProductLaunchChoice>, Vec<AdminLaunchChoice>)> {
        self.launcher.launch_choices(headers)
    }
}

/// Legacy fail-closed launcher port kept for composition that has not yet
/// bound the nested launcher ports. New composition uses
/// `PgAccountSwitcherPorts::for_composition` (real choices over the
/// Holding pools); `new` keeps the fail-closed bundle whose choices port
/// fails closed with `ACCOUNT_SWITCHER_WORKSPACE_CHOICES_UNAVAILABLE`.
pub struct UnavailableSwitcherLauncherPort;

impl SwitcherLauncherPort for UnavailableSwitcherLauncherPort {
    fn launch_choices<'a>(
        &'a self,
        _headers: &'a HeaderMap,
    ) -> AccountSwitcherFuture<'a, (Vec<ProductLaunchChoice>, Vec<AdminLaunchChoice>)> {
        Box::pin(async move { Err(launcher_unavailable()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_identity_access_server::public::ProductOrigin;
    use erpx_platform_shared_server::public::HoldingId;

    fn workspace(
        kind: SwitcherWorkspaceKind,
        product_id: &str,
        company_id: &str,
        target: &str,
    ) -> SwitcherWorkspace {
        SwitcherWorkspace {
            key: format!("https://example.test{target}"),
            label: "Holding · Company".into(),
            kind,
            holding: "Holding".into(),
            company: "Company".into(),
            workspace: "Company".into(),
            branch: None,
            scope: crate::domain::account_switcher::HoldingWorkspaceScope::Holding {
                holding_slug: "acme".into(),
            },
            purchase_purpose: None,
            source_record: false,
            management: false,
            product_id: product_id.into(),
            company_id: company_id.into(),
            target: target.into(),
        }
    }

    #[test]
    fn front_request_maps_location_and_company() {
        let scope = FrontRoleScope {
            holding: "acme".into(),
            app: "pos".into(),
            location: "holding".into(),
            company_id: "c1".into(),
        };
        let request = front_request(&scope).unwrap();
        assert_eq!(request.company_id.as_str(), "c1");
        assert_eq!(request.branch_slug, None);
        assert_eq!(request.department_slug, None);
        assert!(!request.mutation);

        let mut scoped = scope.clone();
        scoped.location = "branches/main/departments/ops".into();
        let request = front_request(&scoped).unwrap();
        assert_eq!(request.branch_slug.as_deref(), Some("main"));
        assert_eq!(request.department_slug.as_deref(), Some("ops"));

        let mut bad = scope;
        bad.company_id = String::new();
        assert_eq!(front_request(&bad).unwrap_err().code, "INVALID_WORKSPACE");
    }

    struct FakeProducts;

    fn fake_definition(
        id: &str,
        shell_front: bool,
        modules: &[&str],
    ) -> LauncherProductDefinition {
        LauncherProductDefinition {
            id: id.into(),
            label: id.into(),
            shell_front,
            landing: None,
            modules: modules.iter().map(|module| (*module).to_owned()).collect(),
        }
    }

    impl SwitcherLauncherProductsPort for FakeProducts {
        fn products(&self) -> Vec<LauncherProductDefinition> {
            vec![
                fake_definition("sales", false, &["sales", "crm"]),
                fake_definition("finance", false, &["finance"]),
                fake_definition("pos", true, &["pos"]),
            ]
        }

        fn entry_capability(&self, product_id: &str, landing: &str) -> Option<String> {
            let owned =
                |prefix: &str| landing == prefix || landing.starts_with(&format!("{prefix}/"));
            match product_id {
                "sales" if owned("customers-sales/sales") => Some("sales.orders".into()),
                "finance" if owned("finance/reports") => Some("finance.advanced".into()),
                "finance" if owned("finance") => Some("finance.accounting".into()),
                _ => None,
            }
        }

        fn office_landing(
            &self,
            definition: &LauncherProductDefinition,
            context: &LauncherLandingContext,
        ) -> Option<String> {
            if definition.id == "sales" && context.ready_modules.iter().any(|m| m == "sales") {
                return Some("customers-sales/sales/orders".into());
            }
            if definition.id == "finance"
                && context.ready_modules.iter().any(|m| m == "finance")
            {
                return Some("finance/documents".into());
            }
            None
        }

        fn startup_landing(&self, kind: StartupEntryKind) -> Option<String> {
            match kind {
                StartupEntryKind::PeopleFinancialExpense => {
                    Some("finance/people-expenses".into())
                }
                StartupEntryKind::ExpensePostingPrerequisites => {
                    Some("finance/setup/expenses".into())
                }
                StartupEntryKind::ManufacturingPostingSetup => {
                    Some("production/manufacturing/settings/posting".into())
                }
                StartupEntryKind::ManufacturingInitialPhysicalStockCount => {
                    Some("production/manufacturing/settings/initial-stock".into())
                }
                StartupEntryKind::InitialPhysicalStockCount => {
                    Some("customers-sales/sales/settings/initial-stock".into())
                }
                _ => None,
            }
        }
    }

    fn resolve(
        products: &dyn SwitcherLauncherProductsPort,
        target: &SwitcherWorkspace,
    ) -> Result<ResolvedWorkTarget, BusinessError> {
        resolve_work_target(products, target)
    }

    fn work_target(product_id: &str, target: &str) -> SwitcherWorkspace {
        workspace(SwitcherWorkspaceKind::Work, product_id, "c1", target)
    }

    #[test]
    fn admin_target_resolution_rules() {
        let empty =
            crate::adapters::account_switcher_launcher::EmptySwitcherLauncherProductsPort;
        let admin = workspace(
            SwitcherWorkspaceKind::Admin,
            "admin",
            "c1",
            "/holdings/acme/administration",
        );
        match resolve(&empty, &admin).unwrap() {
            ResolvedWorkTarget::Admin {
                holding_slug,
                request,
            } => {
                assert_eq!(holding_slug, "acme");
                assert_eq!(request.company_id.as_str(), "c1");
            }
            ResolvedWorkTarget::Product { .. } => panic!("admin target must resolve"),
        }

        let management = workspace(
            SwitcherWorkspaceKind::Admin,
            "admin",
            "c1",
            "/holdings/erpx/erpx-management/tenants",
        );
        assert!(matches!(
            resolve(&empty, &management).unwrap(),
            ResolvedWorkTarget::Admin { .. }
        ));

        for bad in [
            workspace(
                SwitcherWorkspaceKind::Admin,
                "admin",
                "c1",
                "/holdings/acme/erpx-management",
            ),
            workspace(
                SwitcherWorkspaceKind::Admin,
                "admin",
                "c1",
                "/holdings/acme/sales/orders",
            ),
            workspace(
                SwitcherWorkspaceKind::Admin,
                "admin",
                "",
                "/holdings/acme/administration",
            ),
        ] {
            assert_eq!(resolve(&empty, &bad).unwrap_err().code, "INVALID_WORKSPACE");
        }
    }

    #[test]
    fn product_target_allowed_and_denied_by_owner_policy() {
        let allowed = work_target("sales", "/holdings/acme/customers-sales/sales/orders");
        match resolve(&FakeProducts, &allowed).unwrap() {
            ResolvedWorkTarget::Product {
                holding_slug,
                request,
            } => {
                assert_eq!(holding_slug, "acme");
                assert_eq!(request.company_id.as_str(), "c1");
                assert_eq!(request.branch_slug, None);
            }
            ResolvedWorkTarget::Admin { .. } => panic!("work target must resolve as product"),
        }

        let branched =
            work_target("sales", "/holdings/acme/branches/main/customers-sales/sales/orders");
        match resolve(&FakeProducts, &branched).unwrap() {
            ResolvedWorkTarget::Product { request, .. } => {
                assert_eq!(request.branch_slug.as_deref(), Some("main"));
            }
            ResolvedWorkTarget::Admin { .. } => panic!("work target must resolve as product"),
        }

        let front_allowed = work_target("pos", "/holdings/acme/pos/sale");
        assert!(matches!(
            resolve(&FakeProducts, &front_allowed).unwrap(),
            ResolvedWorkTarget::Product { .. }
        ));

        for denied in [
            work_target("sales", "/holdings/acme/finance/documents"),
            work_target("sales", "/holdings/acme/production/orders"),
            work_target("ghost", "/holdings/acme/customers-sales/sales/orders"),
            work_target("pos", "/holdings/acme/customers-sales/sales/orders"),
            work_target("pos", "/holdings/acme/finance/documents"),
        ] {
            assert_eq!(
                resolve(&FakeProducts, &denied).unwrap_err().code,
                "INVALID_WORKSPACE"
            );
        }

        let empty =
            crate::adapters::account_switcher_launcher::EmptySwitcherLauncherProductsPort;
        assert_eq!(
            resolve(&empty, &allowed).unwrap_err().code,
            "INVALID_WORKSPACE"
        );

        let unsafe_target = work_target("sales", "/holdings/acme/customers-sales/sales/%2fetc");
        assert_eq!(
            resolve(&FakeProducts, &unsafe_target).unwrap_err().code,
            "INVALID_WORKSPACE"
        );

        let front = workspace(
            SwitcherWorkspaceKind::Front,
            "pos",
            "c1",
            "/acme/acme-co/holding/",
        );
        assert_eq!(
            resolve(&FakeProducts, &front).unwrap_err().code,
            "INVALID_WORKSPACE"
        );

        let blocked = product_policy_unavailable();
        assert_eq!(blocked.code, "ACCOUNT_SWITCHER_PRODUCT_POLICY_UNAVAILABLE");
    }

    fn gate_assignment(
        version: i64,
        modules: &[&str],
        presentation: &[&str],
    ) -> LauncherAssignmentFacts {
        LauncherAssignmentFacts {
            id: "a1".into(),
            role: "seller".into(),
            version: Some(version),
            modules: modules.iter().map(|module| (*module).to_owned()).collect(),
            presentation_modules: presentation
                .iter()
                .map(|module| (*module).to_owned())
                .collect(),
            permissions: vec!["sales.read".into(), "finance.read".into()],
            beta: false,
            startup: BTreeMap::new(),
        }
    }

    fn gate_access(
        assignment: LauncherAssignmentFacts,
        ready: &[&str],
    ) -> LauncherAccessFacts {
        LauncherAccessFacts {
            holding_id: "h1".into(),
            scope_kind: "holding".into(),
            assignments: vec![assignment],
            ready_modules: ready.iter().map(|module| (*module).to_owned()).collect(),
        }
    }

    #[test]
    fn product_role_gate_requires_purchase_readiness_and_live_version() {
        let sales = fake_definition("sales", false, &["sales", "crm"]);
        let visible = LauncherPurchaseFacts {
            visible_products: vec!["sales".into()],
            capability_purposes: BTreeMap::from([("sales.orders".to_owned(), "new-work".to_owned())]),
        };
        let admitted = gate_assignment(1, &["sales"], &["sales"]);
        let access = gate_access(admitted.clone(), &["sales"]);
        assert!(product_role_allowed_at(
            &sales,
            &admitted,
            &access,
            &visible,
            &FakeProducts,
            Some("customers-sales/sales/orders")
        ));

        let unpurchased = LauncherPurchaseFacts::default();
        assert!(!product_role_allowed_at(
            &sales,
            &admitted,
            &access,
            &unpurchased,
            &FakeProducts,
            Some("customers-sales/sales/orders")
        ));

        let not_ready_access = gate_access(admitted.clone(), &[]);
        assert!(!product_role_allowed_at(
            &sales,
            &admitted,
            &not_ready_access,
            &visible,
            &FakeProducts,
            Some("customers-sales/sales/orders")
        ));

        let stale = gate_assignment(0, &["sales"], &["sales"]);
        let stale_access = gate_access(stale.clone(), &["sales"]);
        assert!(!product_role_allowed_at(
            &sales,
            &stale,
            &stale_access,
            &visible,
            &FakeProducts,
            Some("customers-sales/sales/orders")
        ));

        let finance = fake_definition("finance", false, &["finance"]);
        let mut retained = gate_assignment(1, &["finance"], &["finance"]);
        retained.startup.insert(
            StartupEntryKind::PeopleFinancialExpense,
            crate::adapters::account_switcher_launcher::LauncherStartupFact {
                purchase_purpose: "history".into(),
            },
        );
        let retained_access = gate_access(retained.clone(), &["people_payroll", "finance"]);
        let retained_purchase = LauncherPurchaseFacts {
            visible_products: Vec::new(),
            capability_purposes: BTreeMap::from([(
                "people.expenses".to_owned(),
                "history".to_owned(),
            )]),
        };
        assert!(product_role_allowed_at(
            &finance,
            &retained,
            &retained_access,
            &retained_purchase,
            &FakeProducts,
            Some("finance/documents/expenses")
        ));
        assert!(!product_role_allowed_at(
            &finance,
            &retained,
            &retained_access,
            &retained_purchase,
            &FakeProducts,
            Some("finance/documents")
        ));
        assert!(!product_role_allowed_at(
            &finance,
            &retained,
            &retained_access,
            &retained_purchase,
            &FakeProducts,
            Some("finance/reports/group")
        ));
        assert!(!product_role_allowed_at(
            &finance,
            &retained,
            &retained_access,
            &retained_purchase,
            &FakeProducts,
            None
        ));
        assert!(retained_destination(
            "finance",
            "finance/documents/expenses/e1/overview",
            &retained_purchase,
            &FakeProducts
        ));
        assert!(!retained_destination(
            "sales",
            "finance/documents/expenses",
            &retained_purchase,
            &FakeProducts
        ));
        assert!(!retained_destination(
            "finance",
            "finance/documents/expenses",
            &LauncherPurchaseFacts::default(),
            &FakeProducts
        ));

        let bought = gate_assignment(1, &["finance"], &["finance"]);
        let bought_access = gate_access(bought.clone(), &["finance"]);
        let accounting_only = LauncherPurchaseFacts {
            visible_products: vec!["finance".into()],
            capability_purposes: BTreeMap::from([(
                "finance.accounting".to_owned(),
                "new-work".to_owned(),
            )]),
        };
        assert!(product_role_allowed_at(
            &finance,
            &bought,
            &bought_access,
            &accounting_only,
            &FakeProducts,
            Some("finance/documents")
        ));
        assert!(!product_role_allowed_at(
            &finance,
            &bought,
            &bought_access,
            &accounting_only,
            &FakeProducts,
            Some("finance/reports/group")
        ));

        let allowed = vec![("a1".to_owned(), 2)];
        assert_eq!(
            allowed_selection(&Some("a1".into()), Some(2), true, &allowed).as_deref(),
            Some("a1")
        );
        assert_eq!(allowed_selection(&Some("a1".into()), Some(1), true, &allowed), None);
        assert_eq!(allowed_selection(&Some("a1".into()), Some(2), false, &allowed), None);
        assert_eq!(allowed_selection(&Some("a1".into()), None, true, &allowed), None);
    }

    #[test]
    fn product_role_gate_binds_source_kind_and_denies_purchased_retained() {
        let mut finance = fake_definition("finance", false, &["finance"]);
        finance.landing = Some("finance/documents".into());
        let mut retained = gate_assignment(1, &["finance"], &["finance"]);
        retained.startup.insert(
            StartupEntryKind::PeopleFinancialExpense,
            crate::adapters::account_switcher_launcher::LauncherStartupFact {
                purchase_purpose: "history".into(),
            },
        );
        let retained_access = gate_access(retained.clone(), &["people_payroll", "finance"]);
        let retained_purchase = LauncherPurchaseFacts {
            visible_products: Vec::new(),
            capability_purposes: BTreeMap::from([(
                "people.expenses".to_owned(),
                "history".to_owned(),
            )]),
        };
        assert!(product_role_allowed_at(
            &finance,
            &retained,
            &retained_access,
            &retained_purchase,
            &FakeProducts,
            Some("finance/documents/expenses")
        ));
        assert!(!product_role_allowed_at(
            &finance,
            &retained,
            &retained_access,
            &retained_purchase,
            &FakeProducts,
            Some("finance/documents")
        ));
        assert!(!product_role_allowed_at(
            &finance,
            &retained,
            &retained_access,
            &retained_purchase,
            &FakeProducts,
            Some("finance/setup/expenses")
        ));

        let manufacturing = fake_definition("manufacturing", false, &["manufacturing"]);
        let mut stock = gate_assignment(1, &["manufacturing"], &["manufacturing"]);
        stock.permissions.push("inventory.read".into());
        stock.permissions.push("inventory.prepare".into());
        stock.startup.insert(
            StartupEntryKind::ManufacturingInitialPhysicalStockCount,
            crate::adapters::account_switcher_launcher::LauncherStartupFact {
                purchase_purpose: "history".into(),
            },
        );
        let stock_access =
            gate_access(stock.clone(), &["manufacturing", "inventory", "finance"]);
        let empty = LauncherPurchaseFacts::default();
        assert!(product_role_allowed_at(
            &manufacturing,
            &stock,
            &stock_access,
            &empty,
            &FakeProducts,
            Some("production/manufacturing/settings/initial-stock/count-abc1")
        ));
        assert!(!product_role_allowed_at(
            &manufacturing,
            &stock,
            &stock_access,
            &empty,
            &FakeProducts,
            Some("production/manufacturing/settings/posting")
        ));
        assert!(!product_role_allowed_at(
            &manufacturing,
            &stock,
            &stock_access,
            &empty,
            &FakeProducts,
            Some("production/manufacturing/settings/initial-stock/count-")
        ));
        assert!(!product_role_allowed_at(
            &manufacturing,
            &stock,
            &stock_access,
            &empty,
            &FakeProducts,
            Some("production/manufacturing/settings/initial-stock/count-.x")
        ));
        assert!(!product_role_allowed_at(
            &manufacturing,
            &stock,
            &stock_access,
            &empty,
            &FakeProducts,
            Some("production/manufacturing/settings/initial-stock/count--x")
        ));
        let max_stock = format!(
            "production/manufacturing/settings/initial-stock/count-{}",
            "a".repeat(191)
        );
        assert!(product_role_allowed_at(
            &manufacturing,
            &stock,
            &stock_access,
            &empty,
            &FakeProducts,
            Some(max_stock.as_str())
        ));
        let over_stock = format!(
            "production/manufacturing/settings/initial-stock/count-{}",
            "a".repeat(192)
        );
        assert!(!product_role_allowed_at(
            &manufacturing,
            &stock,
            &stock_access,
            &empty,
            &FakeProducts,
            Some(over_stock.as_str())
        ));

        let long_expense = format!("finance/documents/expenses/{}", "e".repeat(200));
        assert!(retained_destination(
            "finance",
            &long_expense,
            &retained_purchase,
            &FakeProducts
        ));

        let bought = gate_assignment(1, &["finance"], &["finance"]);
        let bought_access = gate_access(bought.clone(), &["finance"]);
        let accounting_only = LauncherPurchaseFacts {
            visible_products: vec!["finance".into()],
            capability_purposes: BTreeMap::from([(
                "finance.accounting".to_owned(),
                "new-work".to_owned(),
            )]),
        };
        assert!(!product_role_allowed_at(
            &finance,
            &bought,
            &bought_access,
            &accounting_only,
            &FakeProducts,
            Some("finance/documents/expenses/e1")
        ));

        let sales = fake_definition("sales", false, &["sales", "crm"]);
        let seller = gate_assignment(1, &["sales"], &["sales"]);
        let seller_access = gate_access(seller.clone(), &["sales"]);
        let sales_purchase = LauncherPurchaseFacts {
            visible_products: vec!["sales".into()],
            capability_purposes: BTreeMap::from([(
                "sales.orders".to_owned(),
                "new-work".to_owned(),
            )]),
        };
        assert!(!product_role_allowed_at(
            &sales,
            &seller,
            &seller_access,
            &sales_purchase,
            &FakeProducts,
            Some("customers-sales/sales/settings/initial-stock/count-abc1")
        ));
        assert!(product_role_allowed_at(
            &sales,
            &seller,
            &seller_access,
            &sales_purchase,
            &FakeProducts,
            Some("customers-sales/sales/orders")
        ));
    }

    #[test]
    fn persistence_mapping_hides_sql_details() {
        let error = transaction(PgTransactionError::Persistence(
            erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                "pool_unavailable",
            ),
        ));
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "ACCOUNT_SWITCHER_UNAVAILABLE");

        let business = transaction(PgTransactionError::Business(changed()));
        assert_eq!(business.code, "WORK_CONTEXT_CHANGED");
    }

    #[test]
    fn origins_come_from_configured_products_only() {
        let policy = Arc::new(AccountPolicy {
            account_origin: "https://account.test".into(),
            account_host: "account.test".into(),
            environment: "test".into(),
            require_email_verification: false,
            holdings: Vec::new(),
            products: vec![ProductOrigin {
                origin: "https://sales.test".into(),
                host: "sales.test".into(),
                audience: "sales".into(),
                holding_id: HoldingId::new("h1").unwrap(),
            }],
        });
        let origins = PolicySwitcherOrigins::new(policy);
        assert_eq!(
            origins.product_origin("sales").as_deref(),
            Some("https://sales.test")
        );
        assert_eq!(origins.product_origin("admin"), None);
        assert_eq!(origins.product_origin("pos"), None);
    }

    #[tokio::test]
    async fn launcher_port_fails_closed_with_exact_blocker() {
        let headers = HeaderMap::new();
        let error = UnavailableSwitcherLauncherPort
            .launch_choices(&headers)
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "ACCOUNT_SWITCHER_LAUNCHER_UNAVAILABLE");
    }

    #[test]
    fn cookie_and_audience_helpers_are_bounded() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "cookie",
            "other=1; erpx_assignment_platform=pa1; theme=x"
                .parse()
                .unwrap(),
        );
        assert_eq!(
            cookie_value(&headers, "erpx_assignment_platform").as_deref(),
            Some("pa1")
        );
        assert_eq!(cookie_value(&headers, "missing"), None);
        assert_eq!(
            provider_audience(&RequestAudience::Account).as_deref(),
            Some("account")
        );
        assert_eq!(
            provider_audience(&RequestAudience::Holding {
                audience: "holding:development:h1:acme.test".into(),
            })
            .as_deref(),
            Some("holding:development:h1:acme.test")
        );
    }

    #[test]
    fn composition_slug_sets_must_match_exactly() {
        let inspectors: BTreeSet<String> = ["acme".to_owned(), "north".to_owned()]
            .into_iter()
            .collect();
        let same: BTreeSet<String> = ["north".to_owned(), "acme".to_owned()]
            .into_iter()
            .collect();
        let missing: BTreeSet<String> = ["acme".to_owned()].into_iter().collect();
        let extra: BTreeSet<String> = ["acme".to_owned(), "north".to_owned(), "ghost".to_owned()]
            .into_iter()
            .collect();
        assert!(holding_slug_sets_match(&inspectors, &same));
        assert!(!holding_slug_sets_match(&inspectors, &missing));
        assert!(!holding_slug_sets_match(&inspectors, &extra));
        assert!(holding_slug_sets_match(&BTreeSet::new(), &BTreeSet::new()));
    }
}
