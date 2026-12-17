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
//! Exact blockers (fail-closed, never fabricated):
//! - Product (Work-kind) role choices/selection: identity product
//!   shell/page-allow policy has no Rust port, and the domain
//!   `product_workspace_target` requires that policy callback. Admin-kind
//!   targets validate through the pure domain `admin_workspace_target`;
//!   Work-kind reads/selections return
//!   `ACCOUNT_SWITCHER_PRODUCT_POLICY_UNAVAILABLE` after the basic target
//!   shape checks, until the identity product-access port lands.
use crate::adapters::account_switcher_backend::{
    FrontRoleFacts, RawWorkRoles, SwitcherFrontRolePort, SwitcherLauncherPort, SwitcherOriginPort,
    SwitcherProviderPort, SwitcherSessionPort, SwitcherWorkRolePort,
};
use crate::adapters::account_switcher_http::{
    AccountSwitcherFuture, FrontRoleScope, SwitcherWorkspace, SwitcherWorkspaceKind,
};
use crate::adapters::account_switcher_launcher::{
    SwitcherAdminAvailabilityPort, SwitcherLauncherProductsPort, SwitcherModuleAccessPort,
    SwitcherPurchaseFactsPort, SwitcherReadinessPort, SwitcherStartupEntriesPort,
};
use crate::adapters::identity_selection_preferences::{
    lock_work_role_preferences, read_work_role_preference,
};
use crate::application::account_switcher::{FrontRoleSelection, FrontSelection};
use crate::domain::account_switcher::{
    AdminLaunchChoice, FrontRoleOption, HoldingWorkspaceScope, ProductLaunchChoice, SessionActor,
    WorkRoleOption, admin_workspace_target, invalid_workspace, parse_holding_workspace,
    safe_return_path,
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

/// Exact blocker for the missing identity product page-allow port.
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
    ProductBlocked,
}

/// Validate a Work/Admin workspace target before any database is touched.
/// Admin targets go through the pure domain rule; Work targets fail closed
/// on the missing identity product page-allow port (module docs).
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
}

/// `for_composition` slug-set equality: inspectors and Holding pools
/// must name the same registered Holdings (lengths are checked by the
/// caller so duplicated slugs cannot pass as equal sets).
fn holding_slug_sets_match(a: &BTreeSet<String>, b: &BTreeSet<String>) -> bool {
    a == b
}

fn resolve_work_target(workspace: &SwitcherWorkspace) -> Result<ResolvedWorkTarget, BusinessError> {
    match workspace.kind {
        SwitcherWorkspaceKind::Front => Err(invalid_workspace()),
        SwitcherWorkspaceKind::Work => {
            if company_id(&workspace.company_id).is_err()
                || safe_return_path(Some(&workspace.target)).is_none()
            {
                return Err(invalid_workspace());
            }
            Ok(ResolvedWorkTarget::ProductBlocked)
        }
        SwitcherWorkspaceKind::Admin => {
            let target =
                admin_workspace_target(Some(&workspace.company_id), Some(&workspace.target))
                    .ok_or_else(invalid_workspace)?;
            let (branch_slug, department_slug) = match &target.scope {
                HoldingWorkspaceScope::Holding { .. } => (None, None),
                HoldingWorkspaceScope::Branch { branch_slug, .. } => {
                    (Some(branch_slug.clone()), None)
                }
                HoldingWorkspaceScope::Department {
                    branch_slug,
                    department_slug,
                    ..
                } => (branch_slug.clone(), Some(department_slug.clone())),
            };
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
            let (slug, request) = match resolve_work_target(workspace)? {
                ResolvedWorkTarget::Admin {
                    holding_slug,
                    request,
                } => (holding_slug, request),
                ResolvedWorkTarget::ProductBlocked => return Err(product_policy_unavailable()),
            };
            let inspector = self.inspector(&slug)?;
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
                            Ok(RawWorkRoles {
                                options: work_options(&facts),
                                selected_id: facts
                                    .selection()
                                    .and_then(|row| row.assignment_id.clone()),
                                revision: facts.selection().map_or(0, |row| row.revision),
                            })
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
            let (slug, request) = match resolve_work_target(workspace)? {
                ResolvedWorkTarget::Admin {
                    holding_slug,
                    request,
                } => (holding_slug, request),
                ResolvedWorkTarget::ProductBlocked => return Err(product_policy_unavailable()),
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
        _headers: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
        _assignment_id: &'a str,
        _revision: i64,
        _version: i64,
    ) -> AccountSwitcherFuture<'a, ()> {
        Box::pin(async move {
            // Validate target shape first; the product page-allow port is
            // the exact blocker for the selection itself (module docs).
            match resolve_work_target(workspace)? {
                ResolvedWorkTarget::Admin { .. } => Err(invalid_workspace()),
                ResolvedWorkTarget::ProductBlocked => Err(product_policy_unavailable()),
            }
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

    #[test]
    fn admin_target_resolution_rules() {
        let admin = workspace(
            SwitcherWorkspaceKind::Admin,
            "admin",
            "c1",
            "/holdings/acme/administration",
        );
        match resolve_work_target(&admin).unwrap() {
            ResolvedWorkTarget::Admin {
                holding_slug,
                request,
            } => {
                assert_eq!(holding_slug, "acme");
                assert_eq!(request.company_id.as_str(), "c1");
            }
            ResolvedWorkTarget::ProductBlocked => panic!("admin target must resolve"),
        }

        let management = workspace(
            SwitcherWorkspaceKind::Admin,
            "admin",
            "c1",
            "/holdings/erpx/erpx-management/tenants",
        );
        assert!(matches!(
            resolve_work_target(&management).unwrap(),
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
            assert_eq!(
                resolve_work_target(&bad).unwrap_err().code,
                "INVALID_WORKSPACE"
            );
        }
    }

    #[test]
    fn product_target_fails_closed_after_shape_checks() {
        let work = workspace(
            SwitcherWorkspaceKind::Work,
            "sales",
            "c1",
            "/holdings/acme/sales/orders",
        );
        assert!(matches!(
            resolve_work_target(&work).unwrap(),
            ResolvedWorkTarget::ProductBlocked
        ));
        let blocked = product_policy_unavailable();
        assert_eq!(blocked.kind, FailureKind::Unavailable);
        assert_eq!(blocked.code, "ACCOUNT_SWITCHER_PRODUCT_POLICY_UNAVAILABLE");

        let unsafe_target = workspace(
            SwitcherWorkspaceKind::Work,
            "sales",
            "c1",
            "/holdings/acme/sales/%2fetc",
        );
        assert_eq!(
            resolve_work_target(&unsafe_target).unwrap_err().code,
            "INVALID_WORKSPACE"
        );

        let front = workspace(
            SwitcherWorkspaceKind::Front,
            "pos",
            "c1",
            "/acme/acme-co/holding/",
        );
        assert_eq!(
            resolve_work_target(&front).unwrap_err().code,
            "INVALID_WORKSPACE"
        );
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
