//! Ports for the native R3 hire-handoff pay-group creation. No SQL and
//! no HTTP here: the production engine (`engine::PgHirePayGroupEngine`)
//! carries Company-HR and `payroll.prepare` authority, queued-command
//! authority, Talent module/purchase admission for `recruit.offers`,
//! accepted-hire source eligibility, envelope-bound command
//! replay/commit and the pay-group image witness on one serializable
//! unit; composition mounts it. The five People-owned statements are
//! executed by `postgres` (`PgHirePayGroupStore`) for owner-local
//! single-statement paths.

use super::domain::HirePayGroupActor;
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
}

/// One People-owned hire pay-group statement (`SQL_HIRE_*` /
/// `SQL_PAY_GROUP_INSERT` in `postgres`). Composition's engine port
/// stages these inside its owner transaction (consumed check,
/// same-currency groups, command-receipt history read, pay-group
/// insert, created-image witness); the Pg store executes each
/// statement verbatim on its own unit of work for owner-local paths.
pub trait HirePayGroupStorePort: Send + Sync {
    fn execute<'a>(&'a self, statement: &'a str, binds: &'a [Value])
    -> HirePayGroupFuture<'a, u64>;
}
