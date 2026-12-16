//! Finance-owned PMS entry money port (carry/reversal entry phase).
//!
//! Composition binds [`PgFinancePmsEntryMoney`] on the PMS command unit's
//! connection and adapts it to the PMS consumer port: the PMS caller
//! supplies each new entry's facts with its record-graph resolutions
//! (transfer counter original, night candidate) already applied, and the
//! adapter executes the retained ordered legs — reversal, provider carry,
//! transfer carry, night carry, funding carry, else one plain quote —
//! on that unit. The plain leg reuses the generic producer plans
//! (`prepare_money_snapshot` + `persist`); carry/reversal legs reuse the
//! canonical owner-write insert statements and the database triggers'
//! cumulative allocations. The coordinator takes
//! `lock_money_snapshot_sources` on the same serializable unit before the
//! first leg, as for every other consumer of the producer.
pub use crate::adapters::pms_entry_money_postgres::PgFinancePmsEntryMoney;
pub use crate::application::pms_entry_money::{
    FinancePmsEntryMoneyFuture, FinancePmsEntryMoneyRepository, MoneyCarryInput, MoneyCarryPlan,
    MoneyCarrySource, MoneyReversalInput, MoneyReversalPlan, MoneyReversalSource,
    MoneySourceIdentity, PmsEntryFunding, PmsEntryMoneyInput, PmsEntryMoneyOperation,
    plan_money_carry, plan_money_reversal, plan_pms_entry_money, validate_pms_entry_money,
};
