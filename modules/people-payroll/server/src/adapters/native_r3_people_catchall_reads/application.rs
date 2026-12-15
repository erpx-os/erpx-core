//! Reader ports for the catch-all queue/templates reads. No SQL here:
//! `postgres` owns the statements, `domain` owns gates and DTOs, `http`
//! owns transport. Gates run in the port implementations' callers
//! (`http`) in retained TS order.

use super::domain::{CatchallActor, QueueRow, TemplatesData};
use erpx_platform_shared_server::public::BusinessError;
use std::{future::Future, pin::Pin};

pub type CatchallFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// `hireHandoffQueue(actor)`: gateway actor already gated by `http`.
pub trait HireQueueRead: Send + Sync {
    fn queue<'a>(&'a self, actor: &'a CatchallActor) -> CatchallFuture<'a, Vec<QueueRow>>;
}

/// `peopleTemplatesData(actor)`: holding scope already resolved by `http`;
/// `canPublish`/`canAdopt` derive from the same permission list.
pub trait TemplatesRead: Send + Sync {
    fn templates<'a>(
        &'a self,
        actor: &'a CatchallActor,
        holding_id: &'a str,
    ) -> CatchallFuture<'a, TemplatesData>;
}
