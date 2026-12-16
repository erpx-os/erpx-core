//! Finance-owned PMS money-snapshot capture port for the cutover import.
//!
//! Composition binds [`PgFinancePmsMoneyCapture`] on the PMS import
//! unit's connection and adapts it to the PMS consumer port; the adapter
//! reuses only the existing generic producer plans
//! (`prepare_money_snapshot` + `persist`) and mints no authority beyond
//! the caller's Company selection. The coordinator takes
//! `lock_money_snapshot_sources` on the same serializable unit before
//! the first capture, as for every other consumer of the producer.
pub use crate::adapters::pms_money_capture_postgres::PgFinancePmsMoneyCapture;
pub use crate::application::pms_money_capture::{
    FinancePmsMoneyCaptureFuture, FinancePmsMoneyCaptureRepository, validate_pms_money_capture,
};
