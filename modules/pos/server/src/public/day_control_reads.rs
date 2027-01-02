//! Native POS day-control read kinds mounted in the owner statement registry.
//! The TypeScript day-control bridge sends these typed kinds with positional
//! values; the authoritative SQL is selected here. These re-exports let the
//! integration oracle assert byte equality with the runtime registry.
pub use crate::adapters::day_control_reads::{
    day_control_facts_mode_from, legacy_sql, missing_room_charges, sql_for_mode, supported, sql,
    DayControlFactsMode, PosRoomChargeCandidateFact, PmsPostedRoomChargeFact, FAILED_JOBS, KINDS,
    MISSING_ROOM_CHARGES, MISSING_ROOM_CHARGES_CANDIDATES_SQL, OPEN_BILLS, OPEN_SHIFTS,
    PENDING_PAYMENTS, PENDING_REVERSALS, STOCK_MOVES, TOTALS, UNREVIEWED_VARIANCES,
    UNRESOLVED_REFUNDS,
};
