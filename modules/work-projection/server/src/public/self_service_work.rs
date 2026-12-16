//! Owner-side work facts for the Records self-service summary (r16w38):
//! `PgSelfServiceWorkSnapshot` runs the native snapshot on the
//! caller's authorizer transaction; composition adapts it to the
//! Records `WorkPort` (see lane REPORT for the exact bridge).

pub use crate::adapters::self_service_work::{
    PgSelfServiceWorkSnapshot, work_facts_from_snapshot, work_item_wire,
};
