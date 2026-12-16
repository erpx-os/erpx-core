//! Owner-side Pg ports for the Records self-service summary (r16w38):
//! `PgSelfServiceLeaveSummary` (records `LeavePort`) and
//! `PgSelfServiceOvertime` (records `OvertimePort`). Composition
//! passes `Arc::new(PgSelfServiceLeaveSummary::new(pool))` /
//! `Arc::new(PgSelfServiceOvertime::new(pool))` to the Records app.

pub use crate::adapters::self_service_ports::{
    PgSelfServiceLeaveSummary, PgSelfServiceOvertime, leave_facts_from,
};
