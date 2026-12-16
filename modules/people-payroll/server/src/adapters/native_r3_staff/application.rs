//! Ports for the native R3 staff-settings levels read. No SQL and no HTTP
//! here: the levels rows execute in `postgres`; the organization default
//! catalog (`defaults.leave`) is cross-owner and stays a composition port.

use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::{future::Future, pin::Pin};

pub type StaffFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// People/Organization-owned staff levels list behind
/// `staffSettings(actor).levels` (`readListLevelsEffect` projection).
pub trait StaffLevelsRead: Send + Sync {
    fn levels<'a>(&'a self, company_id: &'a str) -> StaffFuture<'a, Vec<Value>>;
}

/// Organization `defaultCatalog(...).leave` for the levels topic branch.
pub trait StaffDefaultsPort: Send + Sync {
    fn leave_defaults<'a>(&'a self, company_id: &'a str) -> StaffFuture<'a, Value>;
}
