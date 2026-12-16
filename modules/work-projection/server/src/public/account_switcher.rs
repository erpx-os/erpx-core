//! Native Work Projection Account switcher HTTP contract for composition.
//!
//! The lead mounts [`account_switcher_router`] with one exact
//! `(Host, audience, origin)` target per registered product Host plus an
//! [`AccountSwitcherBackend`] that resolves the current Account session,
//! launcher choices, role choices/selections and product handoffs. Only
//! `GET /api/v1/account/switcher-context` and
//! `POST /api/v1/account/role-selection` are shipped; the TS
//! `accountContinueRequest` redirect layer stays blocked (see the adapter
//! module docs) and its entry files remain until a successor slice lands.
pub const CONTRACT_VERSION: &str = "work-projection.account-switcher.v1";

pub use crate::adapters::account_switcher_backend::{
    FrontRoleFacts, LocalAccountSwitcherBackend, RawWorkRoles, SwitcherFrontRolePort,
    SwitcherLauncherPort, SwitcherOriginPort, SwitcherProviderPort, SwitcherSessionPort,
    SwitcherWorkRolePort,
};
pub use crate::adapters::account_switcher_http::{
    AccountSwitcherBackend, AccountSwitcherFuture, AccountSwitcherHttpState, AccountSwitcherTarget,
    FrontRoleScope, MAX_ROLE_SELECTION_BYTES, ProviderChoice, ProviderContext, RoleSelectionInput,
    SwitcherRole, SwitcherRoleVersion, SwitcherRoles, SwitcherUser, SwitcherWorkspace,
    SwitcherWorkspaceKind, account_switcher_router, front_parts, parse_role_selection, query_param,
};
pub use crate::adapters::account_switcher_launcher::{
    EmptySwitcherLauncherProductsPort, LauncherAccessFacts, LauncherAdminContext,
    LauncherAssignmentFacts, LauncherAssignmentRef, LauncherLandingContext,
    LauncherLandingDecision, LauncherModuleAccess, LauncherProductDefinition,
    LauncherPurchaseFacts, LauncherStartupFact, LauncherStartupScope, LauncherWorkspaceCandidate,
    NeverReadySwitcherReadinessPort, NoSwitcherAdminAvailabilityPort, NoSwitcherAdminOriginPort,
    NoSwitcherModuleAccessPort, NoSwitcherPurchaseFactsPort, NoSwitcherStartupEntriesPort,
    PgSwitcherLauncher, PgSwitcherLauncherPorts, STARTUP_ENTRY_KINDS, StartupEntryKind,
    SwitcherAdminAvailabilityPort, SwitcherAdminOriginPort, SwitcherLauncherProductsPort,
    SwitcherModuleAccessPort, SwitcherPurchaseFactsPort, SwitcherReadinessPort,
    SwitcherStartupEntriesPort, SwitcherWorkspaceChoicesPort,
    UnavailableSwitcherWorkspaceChoicesPort, admin_choices_for_candidate, choose_landing,
    product_choices_for_candidate, workspace_choices_unavailable,
};
pub use crate::adapters::account_switcher_launcher_ports::{
    CatalogueSwitcherLauncherProductsPort, PgSwitcherAdminAvailabilityPort,
    PgSwitcherModuleAccessPort, PgSwitcherPurchaseFactsPort, PgSwitcherReadinessPort,
    PgSwitcherStartupEntriesPort, holding_routing_enabled,
};
pub use crate::adapters::account_switcher_postgres::{
    PgAccountSwitcherHolding, PgAccountSwitcherPorts, PolicySwitcherOrigins,
    UnavailableSwitcherLauncherPort, launcher_unavailable, product_policy_unavailable,
};
pub use crate::application::account_switcher::{
    FrontRoleSelection, FrontSelection, front_role_selection, front_role_state, launch_handoff,
    product_handoff, provider_context, provider_selection, session_user,
};
pub use crate::domain::account_switcher::{
    AdminLaunchChoice, AdminWorkspaceKind, AdminWorkspaceTarget, FrontRoleOption,
    HoldingWorkspaceScope, ProductLaunchChoice, ProductWorkspaceTarget, SessionActor,
    WorkRoleOption, admin_target_allowed, admin_workspace_target, component_encode, form_encode,
    front_roles, invalid_workspace, launch_target, parse_holding_workspace, percent_decode_lossy,
    percent_decode_strict, product_workspace_target, query_pairs, query_param_first,
    safe_product_return_path, safe_return_path, session_revoked, split_path_query,
    switcher_workspaces, unwrap_launch_next, work_roles, workspace_base,
};
