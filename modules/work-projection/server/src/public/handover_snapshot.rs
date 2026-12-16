//! Work-projection handover facts port (`GET .../handover` snapshot +
//! daily-plan planned ids). Composition resolves the authorized work
//! context and binds the domain probe; see
//! `adapters::handover_snapshot`.
pub use crate::adapters::handover_snapshot::{
    HandoverPlannedIdsSource, HandoverSnapshotSource, PgHandoverPlannedIds, PgHandoverSnapshot,
    handover_snapshot_items, planned_ids_from_plan,
};
