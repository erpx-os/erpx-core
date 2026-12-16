//! Stable owner ports for the PMS record-diff money-capture plan.
//!
//! Composition binds the Finance producers on the PMS command unit's
//! connection and converts these PMS-local shapes field for field:
//! [`PmsMoneyQuote`] to Finance `MoneySnapshotInput` for the
//! `PgFinancePmsMoneyCapture` batch, and [`PmsEntryMoneyInput`] to
//! Finance `PmsEntryMoneyInput` for `PgFinancePmsEntryMoney`. This
//! module mints no authority, issues no SQL and takes no locks.
pub use crate::application::money_capture::plan_simulated_money_capture;
pub use crate::domain::money_capture::{
    MoneyCaptureFacts, MoneyCapturePlan, NightMoneyCandidates, PmsEntryFunding, PmsEntryMoneyInput,
    PmsMoneyQuote, changed_record_quotes, new_entry_money_inputs, night_candidate_source_pattern,
    night_source_date, plan_money_capture, top_night_candidate, transfer_original_source_id,
};
