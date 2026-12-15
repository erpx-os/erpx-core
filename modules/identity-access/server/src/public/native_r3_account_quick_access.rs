//! Public owner ports for the native Account quick-access backend
//! (`GET|POST /api/v1/account/quick-access/{area}`).
//!
//! Stable re-exports for composition. The backend executes the retired
//! request order over composition-bound ports; [`PgAccountQuickAccessPorts`]
//! supplies the owner Pg halves (verified session, workspace-choice
//! existence, holding access/selection) and delegates the preference
//! transaction to the composition-bound session-preference command.
//! Composition binds one backend per registered Account host target and
//! mounts [`native_r3_account_quick_access_router`] — exactly one ingress
//! for this path, never the façade name plus the ingress name together.

pub use crate::adapters::native_r3_account_quick_access::{
    AccountQuickAccessPorts, AccountQuickAccessPortsFuture, NativeR3AccountQuickAccessBackend,
    QuickAccessSessionFacts, QuickAccessWorkRoleFacts, native_r3_account_quick_access_router,
};
pub use crate::adapters::native_r3_account_quick_access_postgres::{
    PgAccountQuickAccessPorts, PgQuickAccessAccess, PgQuickAccessChoices, PgQuickAccessSelection,
    PgQuickAccessSession, QUICK_ACCESS_CHOICE_EXISTS_SQL, QUICK_ACCESS_COMPANY_IDS_SQL,
    QuickAccessAccessFacts, QuickAccessHoldingEntry, QuickAccessVerifiedSession,
    QuickAccessWorkSources, explicit_company_hint, preference_audience, work_role_selection_from,
};
pub use crate::domain::native_r3_account_quick_access::{
    DerivedScope, QuickAccessChange, QuickAccessPreference, WorkRoleScopeFacts,
};
