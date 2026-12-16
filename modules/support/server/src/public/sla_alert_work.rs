//! Native Support SLA breach-alert work read contract.
//!
//! Composition supplies the caller's `PgConnection`, the already-authorized
//! selected Support scope and the `support.sla` purchase settle-existing fact
//! (`Some(bool)` under a purchase requirement, `None` when disabled or no
//! purchase is required). The read executes the registered `RD_SLA_ALERTS`
//! owner statement and returns typed rows with raw `can_ack` counts; it opens
//! no transaction and keeps no TypeScript fallback.
pub const CONTRACT_VERSION: &str = "support.sla-alert-work.v1";

pub use crate::adapters::sla_alert_work::{load_sla_alert_work, PgSlaAlertWork};
pub use crate::application::sla_alert_work::{
    read_sla_alert_work, SlaAlertWorkFuture, SlaAlertWorkPorts,
};
pub use crate::domain::sla_alert_work::{SlaAlertWorkRow, SlaAlertWorkRows, SlaAlertWorkScope};
