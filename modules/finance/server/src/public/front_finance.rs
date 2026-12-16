//! Front catch-all finance legs (G2/G6/P16): money context, money
//! preference save and front tax-document view executors for the
//! lead S0 composition bind.
pub use crate::adapters::front_finance::{PgFrontMoneyStore, pg_front_tax_document};
pub use crate::application::front_finance::{
    FrontMoneyFuture, FrontMoneyReads, FrontMoneyStore, front_money_context,
    front_save_money_preference, front_tax_document,
};
pub use crate::domain::front_finance::{
    FrontMoneyActor, assemble_money_context, can_confirm_rate, idempotency_conflict,
    replay_matches, validate_preference_currency,
};
