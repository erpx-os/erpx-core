//! Owner-side Pg `StaffPort` for the Records self-service summary (r16w90):
//! `PgActiveStaffRead` implements records `StaffPort` over the retained
//! Operations `activeStaff` gate. Composition passes
//! `Arc::new(PgActiveStaffRead::new(pool))` to the Records app.

pub use crate::adapters::self_service_staff::PgActiveStaffRead;
