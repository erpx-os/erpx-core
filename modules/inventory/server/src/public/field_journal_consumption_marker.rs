//! Global Field journal routing marker; does not establish authorization.
pub use crate::adapters::field_journal_consumption_marker::{
    CurrentFieldJournalConsumptionBatch, CurrentFieldJournalConsumptionMarker, FieldJournalTargets,
    inspect_field_journal_consumption_batch, inspect_field_journal_consumption_marker,
    lock_field_journal_consumption_batch_sources, lock_field_journal_consumption_marker,
};
pub use crate::adapters::field_journal_consumption_marker::{
    CurrentFieldJournalRouting, FieldJournalRoutingSource, FieldJournalRoutingVector,
    inspect_field_journal_routing, lock_field_journal_routing_sources,
};
