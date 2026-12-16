//! Ports for the native R3 leave-administration family. No SQL and no HTTP
//! here: the six administration reads and the `administerLeave` command
//! execute in `postgres` ([`super::postgres::PgLeaveAdminCommand`]);
//! composition binds the port (the sealed purchase/authority boundary
//! stays with that wiring).

use super::domain::LeaveAdminActor;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::{future::Future, pin::Pin};

pub type LeaveAdminFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// People-owned administration reads (`rd_leave_report_10..15` plans):
/// types, policies, calendars, engagements, assignments, eligibilities.
pub trait LeaveAdminRead: Send + Sync {
    fn administration<'a>(&'a self, company_id: &'a str) -> LeaveAdminFuture<'a, Value>;
}

/// The retained `administerLeave` command behind `POST .../leave/admin`.
pub trait LeaveAdminCommandPort: Send + Sync {
    fn administer<'a>(
        &'a self,
        actor: &'a LeaveAdminActor,
        body: &'a Value,
        key: &'a str,
    ) -> LeaveAdminFuture<'a, Value>;
}
