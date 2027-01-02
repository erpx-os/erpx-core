//! Owner read port for lane 12. No SQL and no transport here: the port only
//! names a bounded read and returns its already-projected response envelope.

use crate::adapters::native_lane_12::domain::{ApprovalRead, AttributePage, AttributeRead};
use erpx_platform_shared_server::public::BusinessError;
use std::{future::Future, pin::Pin};

pub type AttributeReadFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Composition injects the owner reader behind this port. The owner owns the
/// statement, bind order, company scope and projection; the router transports.
/// The same per-Holding reader also owns the owner-local workflow approval
/// assignment reads, so one pool serves both read families.
pub trait PeopleTemplateRead: Send + Sync {
    fn read<'a>(&'a self, read: &'a AttributeRead) -> AttributeReadFuture<'a, AttributePage>;
    fn approval<'a>(&'a self, read: &'a ApprovalRead) -> AttributeReadFuture<'a, AttributePage>;
    fn actor_active<'a>(
        &'a self,
        company: &'a str,
        actor: &'a str,
    ) -> AttributeReadFuture<'a, bool>;
}
