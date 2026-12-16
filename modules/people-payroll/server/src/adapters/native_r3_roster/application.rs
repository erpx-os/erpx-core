//! Ports for the native R3 roster reads and commands. No SQL and no HTTP
//! here: the People-owned roster tables are read in `postgres`; the roster
//! command engine (capacity/overlap checks, notifications, purchase-cast
//! transaction and command replay) stays a composition port.

use super::domain::RosterActor;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::{future::Future, pin::Pin};

pub type RosterFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Roster data read: scoped departments, the selected week's shifts/
/// assignments, templates, requests, history, plus the manager-only
/// staff/coverage enrichment and the selected-week conflicts. The
/// `department_id` argument is the explicit query department only; the
/// reader applies the retained selection (explicit must be scoped in,
/// else staff department, else first scoped department). A missing
/// `week_start` defaults to the current Bangkok Monday.
pub trait RosterRead: Send + Sync {
    fn data<'a>(
        &'a self,
        actor: &'a RosterActor,
        department_id: Option<&'a str>,
        week_start: Option<&'a str>,
        self_person_id: Option<&'a str>,
    ) -> RosterFuture<'a, Value>;
}

/// Retained `rosterPurchasedAccess` gate for the GET (`people-roster.ts`
/// adapter wraps `rosterData`): composition checks the `people.workforce`
/// capability for `history` purpose and the current roster assignment
/// authority, then returns `{newWork, settleExisting, history, revision}`.
/// `None` is the enforcement-disabled result (no `purchase` field). An
/// error fails the GET before any roster row is read, exactly as the
/// retained adapter did. When `settleExisting` is false the router clears
/// every request `permittedActions`, as the retained adapter did.
pub trait RosterPurchasePort: Send + Sync {
    fn purchased_access<'a>(&'a self, actor: &'a RosterActor) -> RosterFuture<'a, Option<Value>>;
}

/// The retained `rosterCommand` entry: composition supplies it through
/// this port. The owner-local engine (`command::apply_roster_command_on`)
/// runs the retained `applyCommand` body on the caller's serializable
/// connection; the composition wrapper owns the purchase-cast
/// transaction, receipt replay and receipt commit around it. This
/// slice supplies no production `RosterCommandPort` implementation:
/// mounting the router without the wrapper would skip replay/commit.
pub trait RosterCommandPort: Send + Sync {
    fn command<'a>(
        &'a self,
        actor: &'a RosterActor,
        body: &'a Value,
        key: &'a str,
    ) -> RosterFuture<'a, Value>;
}
