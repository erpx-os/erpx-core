//! Ports for the native R3 hire-handoff pay-group creation. No SQL and
//! no HTTP here: the production engine (`engine::PgHirePayGroupEngine`)
//! carries Company-HR and `payroll.prepare` authority, queued-command
//! authority, Talent module/purchase admission for `recruit.offers`,
//! accepted-hire source eligibility, envelope-bound command
//! replay/commit and the pay-group image witness on one serializable
//! unit; composition mounts it. The five People-owned statements are
//! executed by `postgres` (`PgHirePayGroupStore`) for owner-local
//! single-statement paths.

use super::domain::{HirePayGroupActor, HireWorkspaceActor};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::{future::Future, pin::Pin};

pub type HirePayGroupFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Retained `createHireHandoffPayGroup` operation behind the mounted
/// POST: envelope `{hireHandoffId, ...input}` replay/commit on
/// `people.pay-group.create`, result `{id, handoffId,
/// status: "active", currency}` verbatim.
pub trait HirePayGroupEnginePort: Send + Sync {
    fn create_pay_group<'a>(
        &'a self,
        actor: &'a HirePayGroupActor,
        handoff_id: &'a str,
        body: &'a Value,
        key: &'a str,
    ) -> HirePayGroupFuture<'a, Value>;

    /// Retained `canCreateHireHandoffPayGroup` display decision: the
    /// pre-transaction gate and any 401/403/404 inside answer `false`;
    /// anything else (409 source change, 503) propagates. Never throws
    /// for a merely ineligible, consumed, or already-grouped source.
    fn can_create_pay_group<'a>(
        &'a self,
        actor: &'a HirePayGroupActor,
        handoff_id: &'a str,
    ) -> HirePayGroupFuture<'a, bool>;
}

/// Consumer port the people-core GET workspace
/// (`hire_pay_group_workspace`) calls for its two deferred blocks.
/// The lead wires `engine::PgHireWorkspaceGate` into people-core
/// `PeopleCorePorts` (composition slice; not this owner dir):
/// `hire_purchase` after source/receipt/groups/people are read,
/// `hire_can_create` only when no receipt, eligible, and no groups.
/// A missing port must answer `unavailable` in people-core — except
/// the gate itself reads the enforcement env per call, so disabled
/// mode still requires the port to be supplied to answer `None`.
pub trait HireWorkspaceGatePort: Send + Sync {
    /// Retained workspace `purchase` block: `Some({newWork,
    /// settleExisting, history, revision})` (codes dropped) or `None`
    /// when access is undefined (non-strict disabled mode). Strict
    /// verifies twice, mirroring begin + access in TS.
    fn hire_purchase<'a>(
        &'a self,
        actor: &'a HireWorkspaceActor,
        handoff_id: &'a str,
        strict: bool,
    ) -> HirePayGroupFuture<'a, Option<Value>>;

    /// Retained can-create decision over the workspace actor. An
    /// absent assignment answers `false` without any DB work; the
    /// caller still short-circuits receipt/eligible/groups first.
    fn hire_can_create<'a>(
        &'a self,
        actor: &'a HireWorkspaceActor,
        handoff_id: &'a str,
    ) -> HirePayGroupFuture<'a, bool>;
}

/// One People-owned hire pay-group statement (`SQL_HIRE_*` /
/// `SQL_PAY_GROUP_INSERT` in `postgres`). Composition's engine port
/// stages these inside its owner transaction (consumed check,
/// same-currency groups, command-receipt history read, pay-group
/// insert, created-image witness); the Pg store executes each
/// statement verbatim on its own unit of work for owner-local paths.
#[cfg(test)]
pub trait HirePayGroupStorePort: Send + Sync {
    fn execute<'a>(&'a self, statement: &'a str, binds: &'a [Value])
    -> HirePayGroupFuture<'a, u64>;
}
